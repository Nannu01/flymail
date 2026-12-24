//! Minimal IMAP client: tagged commands, literals and a tolerant response parser.
//!
//! It works on any stream, so the same code will run over modern and legacy TLS (phase 4).
//! For now it downloads the history of Gmail accounts (`gmail::bulk`).

pub mod value;

use std::fmt;
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;

pub use value::{Value, decode_utf7};

/// Longest wait for the complete answer to one command.
const COMMAND_TIMEOUT: Duration = Duration::from_secs(180);
/// Largest single response accepted (Gmail caps messages at 50 MB).
const MAX_RESPONSE: usize = 80 * 1024 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum ImapError {
    #[error("IMAP connection: {0}")]
    Network(String),
    /// The server answered `NO` or `BAD`.
    #[error("IMAP server refused {command}: {text}")]
    Refused { command: String, text: String },
}

impl From<std::io::Error> for ImapError {
    fn from(e: std::io::Error) -> Self {
        Self::Network(e.to_string())
    }
}

trait Stream: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> Stream for T {}

/// Where to connect.
#[derive(Debug, Clone)]
pub struct Target {
    host: String,
    port: u16,
    tls: bool,
}

impl Target {
    #[must_use]
    pub fn tls(host: &str, port: u16) -> Self {
        Self {
            host: host.to_owned(),
            port,
            tls: true,
        }
    }

    /// Unencrypted, loopback only: **for tests** against a local server.
    #[must_use]
    pub fn local_test_server(port: u16) -> Self {
        Self {
            host: "127.0.0.1".into(),
            port,
            tls: false,
        }
    }
}

/// A mailbox opened read-only.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Mailbox {
    pub exists: u32,
    pub uid_validity: u32,
}

/// A mailbox as listed by the server, with its attributes (`\All`, `\Trash`…).
#[derive(Debug, Clone)]
pub struct Listed {
    /// Name as sent by the server, to be used in commands.
    pub raw_name: String,
    pub attributes: Vec<String>,
}

pub struct Client {
    stream: BufReader<Box<dyn Stream>>,
    tag: u32,
}

impl fmt::Debug for Client {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Client")
            .field("tag", &self.tag)
            .finish_non_exhaustive()
    }
}

/// A quoted string for a command. Names with control characters cannot be sent this way.
fn quote(s: &str) -> String {
    let clean: String = s.chars().filter(|c| !c.is_control()).collect();
    format!("\"{}\"", clean.replace('\\', "\\\\").replace('"', "\\\""))
}

impl Client {
    pub async fn connect(target: &Target) -> Result<Self, ImapError> {
        let stream: Box<dyn Stream> = if target.tls {
            Box::new(flymail_net::connect_tls(&target.host, target.port).await?)
        } else {
            Box::new(TcpStream::connect((target.host.as_str(), target.port)).await?)
        };
        let mut client = Self {
            stream: BufReader::with_capacity(64 * 1024, stream),
            tag: 0,
        };
        let greeting = tokio::time::timeout(Duration::from_secs(20), client.response())
            .await
            .map_err(|_| ImapError::Network("no greeting".into()))??;
        if greeting
            .get(1)
            .is_some_and(|v| v.is("OK") || v.is("PREAUTH"))
        {
            Ok(client)
        } else {
            Err(ImapError::Network("unexpected greeting".into()))
        }
    }

    /// One complete response: a line plus the literals it announces.
    async fn response(&mut self) -> Result<Vec<Value>, ImapError> {
        let mut raw = Vec::new();
        loop {
            let start = raw.len();
            let limit = (MAX_RESPONSE - start) as u64;
            let n = (&mut self.stream)
                .take(limit)
                .read_until(b'\n', &mut raw)
                .await?;
            if n == 0 || !raw.ends_with(b"\n") {
                return Err(ImapError::Network("connection closed".into()));
            }
            let Some(len) = value::trailing_literal(&raw[start..]) else {
                return Ok(value::parse(&raw));
            };
            if raw.len().saturating_add(len) >= MAX_RESPONSE {
                return Err(ImapError::Network("response too large".into()));
            }
            let at = raw.len();
            raw.resize(at + len, 0);
            self.stream.read_exact(&mut raw[at..]).await?;
        }
    }

    async fn send(&mut self, line: &str) -> Result<(), ImapError> {
        let stream = self.stream.get_mut();
        stream.write_all(line.as_bytes()).await?;
        stream.write_all(b"\r\n").await?;
        stream.flush().await?;
        Ok(())
    }

    /// Sends a command and returns the untagged responses that came before its completion.
    pub async fn command(&mut self, command: &str) -> Result<Vec<Vec<Value>>, ImapError> {
        // Arguments never reach errors or logs: AUTHENTICATE carries a token.
        let verb: String = command.split(' ').take(2).collect::<Vec<_>>().join(" ");
        tokio::time::timeout(COMMAND_TIMEOUT, self.run(command, &verb))
            .await
            .map_err(|_| ImapError::Network(format!("{verb}: timeout")))?
    }

    async fn run(&mut self, command: &str, verb: &str) -> Result<Vec<Vec<Value>>, ImapError> {
        self.tag += 1;
        let tag = format!("F{}", self.tag);
        self.send(&format!("{tag} {command}")).await?;
        let mut untagged = Vec::new();
        loop {
            let response = self.response().await?;
            let Some(first) = response.first() else {
                continue;
            };
            if first.is("+") {
                // XOAUTH2 sends the reason of a failure as a challenge and wants an empty line.
                self.send("").await?;
            } else if first.is(&tag) {
                if response.get(1).is_some_and(|v| v.is("OK")) {
                    return Ok(untagged);
                }
                let text: Vec<String> = response[1..].iter().filter_map(Value::text).collect();
                return Err(ImapError::Refused {
                    command: verb.to_owned(),
                    text: text.join(" "),
                });
            } else {
                untagged.push(response);
            }
        }
    }

    /// Signs in with an OAuth access token (Gmail, `XOAUTH2`).
    pub async fn login_oauth(&mut self, user: &str, token: &str) -> Result<(), ImapError> {
        let raw = format!("user={user}\x01auth=Bearer {token}\x01\x01");
        self.command(&format!("AUTHENTICATE XOAUTH2 {}", STANDARD.encode(raw)))
            .await
            .map(|_| ())
    }

    pub async fn list(&mut self) -> Result<Vec<Listed>, ImapError> {
        let responses = self.command("LIST \"\" \"*\"").await?;
        Ok(responses
            .iter()
            .filter(|r| r.get(1).is_some_and(|v| v.is("LIST")))
            .filter_map(|r| {
                Some(Listed {
                    attributes: r.get(2)?.list()?.iter().filter_map(Value::text).collect(),
                    raw_name: r.get(4)?.text()?,
                })
            })
            .collect())
    }

    /// Opens a mailbox read-only: nothing done afterwards marks messages as read.
    pub async fn examine(&mut self, raw_name: &str) -> Result<Mailbox, ImapError> {
        let responses = self
            .command(&format!("EXAMINE {}", quote(raw_name)))
            .await?;
        let mut mailbox = Mailbox::default();
        for r in &responses {
            if r.get(2).is_some_and(|v| v.is("EXISTS")) {
                mailbox.exists = r[1]
                    .number()
                    .and_then(|n| u32::try_from(n).ok())
                    .unwrap_or(0);
            }
            if let Some(code) = r.get(2).and_then(Value::text)
                && let Some(value) = code
                    .strip_prefix("[UIDVALIDITY ")
                    .and_then(|c| c.strip_suffix(']'))
            {
                mailbox.uid_validity = value.parse().unwrap_or(0);
            }
        }
        Ok(mailbox)
    }

    /// UIDs matching a search, in no particular order.
    pub async fn uid_search(&mut self, criteria: &str) -> Result<Vec<u32>, ImapError> {
        let responses = self.command(&format!("UID SEARCH {criteria}")).await?;
        Ok(responses
            .iter()
            .filter(|r| r.get(1).is_some_and(|v| v.is("SEARCH")))
            .flat_map(|r| r[2..].iter())
            .filter_map(|v| v.number().and_then(|n| u32::try_from(n).ok()))
            .collect())
    }

    /// Fetches `items` for the given UIDs.
    pub async fn uid_fetch(
        &mut self,
        uids: &[u32],
        items: &str,
    ) -> Result<Vec<Fetched>, ImapError> {
        if uids.is_empty() {
            return Ok(Vec::new());
        }
        let responses = self
            .command(&format!("UID FETCH {} ({items})", uid_set(uids)))
            .await?;
        Ok(responses.into_iter().filter_map(Fetched::new).collect())
    }

    pub async fn logout(mut self) {
        let _ = tokio::time::timeout(Duration::from_secs(3), self.command("LOGOUT")).await;
    }
}

/// Attributes of one message in a `FETCH` response.
#[derive(Debug)]
pub struct Fetched {
    pub uid: u32,
    items: Vec<Value>,
}

impl Fetched {
    fn new(response: Vec<Value>) -> Option<Self> {
        if !response.get(2)?.is("FETCH") {
            return None;
        }
        let Value::List(items) = response.into_iter().nth(3)? else {
            return None;
        };
        let mut fetched = Self { uid: 0, items };
        fetched.uid = u32::try_from(fetched.get("UID")?.number()?).ok()?;
        Some(fetched)
    }

    /// The value after the attribute `name`.
    #[must_use]
    pub fn get(&self, name: &str) -> Option<&Value> {
        self.items
            .chunks_exact(2)
            .find(|pair| pair[0].is(name))
            .map(|pair| &pair[1])
    }

    /// The content of `BODY[section]`, partial or not.
    #[must_use]
    pub fn section(&self, section: &str) -> Option<&[u8]> {
        self.items.chunks_exact(2).find_map(|pair| {
            let name = pair[0].text()?.to_ascii_uppercase();
            let inner = name.strip_prefix("BODY[")?;
            let inner = &inner[..inner.rfind(']')?];
            (inner == section).then(|| pair[1].bytes())?
        })
    }

    /// The header block of `BODY[HEADER.FIELDS (…)]`.
    #[must_use]
    pub fn header_fields(&self) -> Option<&[u8]> {
        self.items.chunks_exact(2).find_map(|pair| {
            pair[0]
                .text()?
                .to_ascii_uppercase()
                .starts_with("BODY[HEADER")
                .then(|| pair[1].bytes())?
        })
    }
}

/// `1:3,7` from a list of UIDs in any order.
#[must_use]
pub fn uid_set(uids: &[u32]) -> String {
    let mut sorted = uids.to_vec();
    sorted.sort_unstable();
    sorted.dedup();
    let mut ranges: Vec<(u32, u32)> = Vec::new();
    for uid in sorted {
        match ranges.last_mut() {
            Some((_, end)) if *end + 1 == uid => *end = uid,
            _ => ranges.push((uid, uid)),
        }
    }
    ranges
        .iter()
        .map(|(a, b)| {
            if a == b {
                a.to_string()
            } else {
                format!("{a}:{b}")
            }
        })
        .collect::<Vec<_>>()
        .join(",")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compresses_uid_sets() {
        assert_eq!(uid_set(&[9, 3, 1, 2, 5, 9]), "1:3,5,9");
    }

    #[test]
    fn quotes_names() {
        assert_eq!(
            quote("[Gmail]/Tutti i \"msg\""),
            "\"[Gmail]/Tutti i \\\"msg\\\"\""
        );
        assert_eq!(quote("a\r\nb"), "\"ab\"");
    }

    #[test]
    fn reads_fetch_attributes() {
        let raw = b"* 1 FETCH (UID 5 BODY[1.1]<0> \"ciao\" BODY[HEADER.FIELDS (TO)] \"To: a\")\r\n";
        let f = Fetched::new(value::parse(raw)).unwrap();
        assert_eq!(f.uid, 5);
        assert_eq!(f.section("1.1").unwrap(), b"ciao");
        assert!(f.section("1").is_none());
        assert_eq!(f.header_fields().unwrap(), b"To: a");
    }
}
