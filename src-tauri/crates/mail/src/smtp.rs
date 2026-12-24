//! Minimal SMTP client: sign-in and delivery of one message at a time.

use std::fmt;
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use flymail_core::server::{AuthMethod, Protocol, TlsReport};
use flymail_net::{BoxStream, ConnectError};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};

use crate::imap::Target;
use crate::sasl;

const REPLY_TIMEOUT: Duration = Duration::from_secs(120);
/// The server may check the whole message before answering.
const DATA_TIMEOUT: Duration = Duration::from_secs(600);
const MAX_LINE: u64 = 8 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum SmtpError {
    #[error("SMTP: {0}")]
    Connect(#[from] ConnectError),
    #[error("SMTP connection: {0}")]
    Network(String),
    #[error("SMTP sign-in refused: {0}")]
    Auth(String),
    #[error("{text}")]
    Refused { code: u16, text: String },
    /// The connection dropped after the whole message left: it may have been delivered.
    #[error("the server did not confirm the delivery")]
    Uncertain,
}

impl SmtpError {
    #[must_use]
    pub fn is_transient(&self) -> bool {
        match self {
            Self::Connect(e) => e.is_transient(),
            Self::Network(_) => true,
            // 4xx: "try again later".
            Self::Refused { code, .. } => (400..500).contains(code),
            Self::Auth(_) | Self::Uncertain => false,
        }
    }
}

impl From<std::io::Error> for SmtpError {
    fn from(e: std::io::Error) -> Self {
        Self::Network(e.to_string())
    }
}

struct Reply {
    code: u16,
    lines: Vec<String>,
}

impl Reply {
    fn refused(self) -> SmtpError {
        SmtpError::Refused {
            code: self.code,
            text: format!("{} {}", self.code, self.lines.join(" ")),
        }
    }
}

pub struct Client {
    stream: BufReader<BoxStream>,
    report: Option<TlsReport>,
    extensions: Vec<String>,
}

impl fmt::Debug for Client {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Client").finish_non_exhaustive()
    }
}

impl Client {
    pub async fn connect(target: &Target) -> Result<Self, SmtpError> {
        let connection =
            flymail_net::connect(&target.server, Protocol::Smtp, target.pin.as_deref()).await?;
        let mut client = Self {
            stream: BufReader::new(connection.stream),
            report: connection.report,
            extensions: Vec::new(),
        };
        if !connection.greeted {
            client.expect(220, REPLY_TIMEOUT).await?;
        }
        // The name of this computer is nobody's business: an address literal is always valid.
        client.send("EHLO [127.0.0.1]").await?;
        client.extensions = client.expect(250, REPLY_TIMEOUT).await?.lines;
        Ok(client)
    }

    #[must_use]
    pub fn report(&self) -> Option<&TlsReport> {
        self.report.as_ref()
    }

    fn extension(&self, name: &str) -> Option<&str> {
        self.extensions.iter().find_map(|l| {
            let (word, rest) = l.split_once([' ', '=']).unwrap_or((l, ""));
            word.eq_ignore_ascii_case(name).then_some(rest)
        })
    }

    async fn send(&mut self, line: &str) -> Result<(), SmtpError> {
        let stream = self.stream.get_mut();
        stream.write_all(line.as_bytes()).await?;
        stream.write_all(b"\r\n").await?;
        stream.flush().await?;
        Ok(())
    }

    async fn reply(&mut self, wait: Duration) -> Result<Reply, SmtpError> {
        let read = async {
            let mut lines = Vec::new();
            loop {
                let mut raw = Vec::new();
                let n = (&mut self.stream)
                    .take(MAX_LINE)
                    .read_until(b'\n', &mut raw)
                    .await?;
                if n == 0 || lines.len() > 200 {
                    return Err(SmtpError::Network("connection closed".into()));
                }
                let line = String::from_utf8_lossy(&raw).trim_end().to_owned();
                let code = line
                    .get(..3)
                    .and_then(|c| c.parse().ok())
                    .ok_or_else(|| SmtpError::Network("unexpected answer".into()))?;
                lines.push(line.get(4..).unwrap_or_default().to_owned());
                if line.as_bytes().get(3) != Some(&b'-') {
                    return Ok(Reply { code, lines });
                }
            }
        };
        tokio::time::timeout(wait, read)
            .await
            .map_err(|_| SmtpError::Network("no answer in time".into()))?
    }

    async fn expect(&mut self, code: u16, wait: Duration) -> Result<Reply, SmtpError> {
        let reply = self.reply(wait).await?;
        // 251 "will forward" is as good as 250.
        if reply.code / 10 == code / 10 {
            Ok(reply)
        } else {
            Err(reply.refused())
        }
    }

    pub async fn login(
        &mut self,
        user: &str,
        password: &str,
        method: AuthMethod,
    ) -> Result<(), SmtpError> {
        let offered = self.extension("AUTH").unwrap_or_default().to_uppercase();
        let has = |m: &str| offered.split_whitespace().any(|x| x == m);
        let method = match method {
            AuthMethod::Auto if has("PLAIN") => AuthMethod::Plain,
            AuthMethod::Auto if has("LOGIN") => AuthMethod::Login,
            AuthMethod::Auto if has("CRAM-MD5") => AuthMethod::CramMd5,
            AuthMethod::Auto => AuthMethod::Plain,
            chosen => chosen,
        };
        let result = match method {
            AuthMethod::Login => {
                self.send("AUTH LOGIN").await?;
                self.expect(334, REPLY_TIMEOUT).await?;
                self.send(&STANDARD.encode(user)).await?;
                self.expect(334, REPLY_TIMEOUT).await?;
                self.send(&STANDARD.encode(password)).await?;
                self.expect(235, REPLY_TIMEOUT).await
            }
            AuthMethod::CramMd5 => {
                self.send("AUTH CRAM-MD5").await?;
                let challenge = self.expect(334, REPLY_TIMEOUT).await?;
                let challenge = challenge.lines.concat();
                self.send(&sasl::cram_md5(user, password, &challenge))
                    .await?;
                self.expect(235, REPLY_TIMEOUT).await
            }
            AuthMethod::Auto | AuthMethod::Plain => {
                let secret = sasl::plain(user, password);
                self.send(&format!("AUTH PLAIN {}", secret.as_str()))
                    .await?;
                self.expect(235, REPLY_TIMEOUT).await
            }
        };
        match result {
            Ok(_) => Ok(()),
            Err(SmtpError::Refused { code, text }) if code >= 500 => Err(SmtpError::Auth(text)),
            Err(e) => Err(e),
        }
    }

    /// Delivers one message. `before_end` runs when only the final dot is missing: from there on
    /// a lost connection leaves the outcome unknown.
    pub async fn deliver<F: Future<Output = ()>>(
        &mut self,
        from: &str,
        to: &[String],
        message: &[u8],
        before_end: F,
    ) -> Result<(), SmtpError> {
        let size = if self.extension("SIZE").is_some() {
            format!(" SIZE={}", message.len())
        } else {
            String::new()
        };
        self.send(&format!("MAIL FROM:<{}>{size}", clean(from)))
            .await?;
        self.expect(250, REPLY_TIMEOUT).await?;
        for address in to {
            self.send(&format!("RCPT TO:<{}>", clean(address))).await?;
            self.expect(250, REPLY_TIMEOUT).await?;
        }
        self.send("DATA").await?;
        self.expect(354, REPLY_TIMEOUT).await?;
        let stream = self.stream.get_mut();
        stream.write_all(&stuff(message)).await?;
        stream.flush().await?;
        before_end.await;
        let end = async {
            self.send(".").await?;
            self.expect(250, DATA_TIMEOUT).await
        };
        match end.await {
            Ok(_) => Ok(()),
            Err(SmtpError::Network(_)) => Err(SmtpError::Uncertain),
            Err(e) => Err(e),
        }
    }

    pub async fn quit(mut self) {
        let _ = self.send("QUIT").await;
        let _ = self.reply(Duration::from_secs(3)).await;
    }
}

fn clean(address: &str) -> String {
    address
        .chars()
        .filter(|c| !c.is_control() && !matches!(c, '<' | '>' | ' '))
        .collect()
}

/// Lines ended by CRLF, with the dots at their start doubled.
fn stuff(message: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(message.len() + message.len() / 50 + 2);
    for line in message.split_inclusive(|&b| b == b'\n') {
        let body = line.strip_suffix(b"\n").unwrap_or(line);
        let body = body.strip_suffix(b"\r").unwrap_or(body);
        if body.starts_with(b".") {
            out.push(b'.');
        }
        out.extend_from_slice(body);
        out.extend_from_slice(b"\r\n");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dots_and_line_ends() {
        assert_eq!(stuff(b"a\n.b\r\n..c"), b"a\r\n..b\r\n...c\r\n");
    }

    #[test]
    fn addresses_cannot_add_commands() {
        assert_eq!(clean("a@b.it>\r\nDATA"), "a@b.itDATA");
    }
}
