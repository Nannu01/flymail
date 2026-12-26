//! Minimal IMAP client: tagged commands, literals and a tolerant response parser.
//!
//! It works on any stream: modern TLS, legacy TLS, or none for tests. It serves the accounts
//! that use IMAP (`sync`) and downloads the history of the Gmail ones (`gmail::bulk`).

pub mod content;
mod devices;
pub mod folders;
mod outbox;
pub mod sync;
pub mod value;

use std::fmt;
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use flymail_core::server::{AuthMethod, Protocol, Security, ServerConfig, TlsReport};
use flymail_net::{BoxStream, ConnectError};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::sync::Notify;
use tokio::time::Instant;

pub use value::{Value, decode_utf7, encode_utf7};

/// Longest wait for the complete answer to one command.
const COMMAND_TIMEOUT: Duration = Duration::from_secs(180);
/// Largest single response accepted (Gmail caps messages at 50 MB).
const MAX_RESPONSE: usize = 80 * 1024 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum ImapError {
    #[error("IMAP: {0}")]
    Connect(#[from] ConnectError),
    #[error("IMAP connection: {0}")]
    Network(String),
    /// User name or password not accepted.
    #[error("IMAP sign-in refused: {0}")]
    Auth(String),
    /// The provider does not let this mailbox be read over IMAP: not from this network, or
    /// not at all until it is turned on in its web site. The password is not the problem.
    #[error("IMAP not allowed by the provider: {0}")]
    NotAllowed(String),
    /// The server answered `NO` or `BAD`.
    #[error("IMAP server refused {command}: {text}")]
    Refused { command: String, text: String },
}

impl ImapError {
    /// Worth trying again later as it is.
    #[must_use]
    pub fn is_transient(&self) -> bool {
        match self {
            Self::Connect(e) => e.is_transient(),
            // Going back to the provider's network is enough.
            Self::Network(_) | Self::NotAllowed(_) => true,
            Self::Auth(_) => false,
            Self::Refused { text, .. } => is_temporary(text),
        }
    }
}

/// Response codes (RFC 5530) of a server that has a problem of its own.
fn is_temporary(text: &str) -> bool {
    let text = text.to_ascii_uppercase();
    ["UNAVAILABLE", "INUSE", "SERVERBUG", "LIMIT"]
        .iter()
        .any(|code| text.contains(&format!("[{code}]")))
}

/// The answers of providers that know the account but do not offer it IMAP. Alice and TIM say
/// "IMAP4 access not allowed" to whoever connects from another operator's network.
fn is_not_allowed(text: &str) -> bool {
    let text = text.to_ascii_lowercase();
    text.contains("imap")
        && [
            "not allowed",
            "not enabled",
            "disabled",
            "not permitted",
            "not available for",
        ]
        .iter()
        .any(|w| text.contains(w))
}

impl From<std::io::Error> for ImapError {
    fn from(e: std::io::Error) -> Self {
        Self::Network(e.to_string())
    }
}

/// Where to connect.
#[derive(Debug, Clone)]
pub struct Target {
    pub server: ServerConfig,
    /// The key remembered for this server (legacy mode with trust on first use).
    pub pin: Option<String>,
}

impl Target {
    #[must_use]
    pub fn tls(host: &str, port: u16) -> Self {
        Self::new(host, port, Security::Implicit)
    }

    /// Unencrypted, loopback only: **for tests** against a local server.
    #[must_use]
    pub fn local_test_server(port: u16) -> Self {
        Self::new("127.0.0.1", port, Security::Plain)
    }

    fn new(host: &str, port: u16, security: Security) -> Self {
        Self {
            server: ServerConfig {
                host: host.to_owned(),
                port,
                security,
                username: String::new(),
                auth: AuthMethod::Auto,
                legacy: None,
            },
            pin: None,
        }
    }
}

/// An open mailbox.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Mailbox {
    pub exists: u32,
    pub uid_validity: u32,
    pub uid_next: u32,
    /// Zero without CONDSTORE.
    pub highest_modseq: u64,
}

/// Numbers of a mailbox that is not open.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Status {
    pub messages: u32,
    pub unseen: u32,
    pub uid_next: u32,
    pub uid_validity: u32,
    pub highest_modseq: u64,
}

/// A mailbox as listed by the server, with its attributes (`\All`, `\Trash`…).
#[derive(Debug, Clone)]
pub struct Listed {
    /// Name as sent by the server, to be used in commands.
    pub raw_name: String,
    pub delimiter: Option<String>,
    pub attributes: Vec<String>,
}

impl Listed {
    #[must_use]
    pub fn has(&self, attribute: &str) -> bool {
        self.attributes
            .iter()
            .any(|a| a.eq_ignore_ascii_case(attribute))
    }
}

pub struct Client {
    stream: BufReader<BoxStream>,
    tag: u32,
    report: Option<TlsReport>,
    capabilities: Vec<String>,
    /// The open mailbox, and whether it can be changed.
    selected: Option<(String, bool)>,
    /// Tag of the `IDLE` still open.
    idling: Option<String>,
    /// The connection failed: this client cannot be used any more.
    broken: bool,
}

impl fmt::Debug for Client {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Client")
            .field("tag", &self.tag)
            .finish_non_exhaustive()
    }
}

/// A quoted string for a command. Names with control characters cannot be sent this way.
pub(crate) fn quote(s: &str) -> String {
    let clean: String = s.chars().filter(|c| !c.is_control()).collect();
    format!("\"{}\"", clean.replace('\\', "\\\\").replace('"', "\\\""))
}

/// The answer to one command.
#[derive(Debug, Default)]
struct Answer {
    untagged: Vec<Vec<Value>>,
    done: Vec<Value>,
}

impl Answer {
    /// The arguments of a response code such as `[APPENDUID 1 42]`, wherever it is.
    fn code(&self, name: &str) -> Option<Vec<String>> {
        self.untagged
            .iter()
            .chain(std::iter::once(&self.done))
            .find_map(|r| {
                let text = r.get(2)?.text()?;
                let inner = text.strip_prefix('[')?.strip_suffix(']')?;
                let mut words = inner.split(' ');
                words
                    .next()?
                    .eq_ignore_ascii_case(name)
                    .then(|| words.map(str::to_owned).collect())
            })
    }
}

/// UIDs of `3,5:7` in order (`COPYUID`).
fn expand_set(set: &str) -> Vec<u32> {
    let mut out = Vec::new();
    for part in set.split(',') {
        let (a, b) = part.split_once(':').unwrap_or((part, part));
        if let (Ok(a), Ok(b)) = (a.parse::<u32>(), b.parse::<u32>()) {
            let (low, high) = (a.min(b), a.max(b));
            // A hostile server must not make us fill the memory.
            if high - low > 100_000 {
                return Vec::new();
            }
            out.extend(low..=high);
        }
    }
    out
}

impl Client {
    pub async fn connect(target: &Target) -> Result<Self, ImapError> {
        let connection =
            flymail_net::connect(&target.server, Protocol::Imap, target.pin.as_deref()).await?;
        let mut client = Self {
            stream: BufReader::with_capacity(64 * 1024, connection.stream),
            tag: 0,
            report: connection.report,
            capabilities: Vec::new(),
            selected: None,
            idling: None,
            broken: false,
        };
        if connection.greeted {
            return Ok(client);
        }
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

    #[must_use]
    pub fn report(&self) -> Option<&TlsReport> {
        self.report.as_ref()
    }

    #[must_use]
    pub fn is_broken(&self) -> bool {
        self.broken
    }

    #[must_use]
    pub fn can(&self, capability: &str) -> bool {
        self.capabilities
            .iter()
            .any(|c| c.eq_ignore_ascii_case(capability))
    }

    async fn read_capabilities(&mut self) -> Result<(), ImapError> {
        let responses = self.command("CAPABILITY").await?;
        self.capabilities = responses
            .iter()
            .filter(|r| r.get(1).is_some_and(|v| v.is("CAPABILITY")))
            .flat_map(|r| r[2..].iter().filter_map(Value::text))
            .collect();
        Ok(())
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

    async fn send(&mut self, line: &[u8]) -> Result<(), ImapError> {
        let stream = self.stream.get_mut();
        stream.write_all(line).await?;
        stream.write_all(b"\r\n").await?;
        stream.flush().await?;
        Ok(())
    }

    /// Sends a command and returns the untagged responses that came before its completion.
    pub async fn command(&mut self, command: &str) -> Result<Vec<Vec<Value>>, ImapError> {
        // Arguments never reach errors or logs.
        let verb: String = command.split(' ').take(2).collect::<Vec<_>>().join(" ");
        Ok(self
            .ask(command, &verb, &mut |_| Vec::new())
            .await?
            .untagged)
    }

    /// Sends a command; `reply` answers the server's requests to go on (`+ …`).
    async fn ask(
        &mut self,
        command: &str,
        verb: &str,
        reply: &mut (dyn FnMut(&str) -> Vec<u8> + Send),
    ) -> Result<Answer, ImapError> {
        if self.broken {
            return Err(ImapError::Network("connection closed".into()));
        }
        // If this future is dropped halfway, the rest of the answer would be taken for the
        // next one's: the connection is good again only once the command is over.
        self.broken = true;
        let result = tokio::time::timeout(COMMAND_TIMEOUT, async {
            self.end_idle().await?;
            self.run(command, verb, reply).await
        })
        .await
        .unwrap_or_else(|_| Err(ImapError::Network(format!("{verb}: timeout"))));
        self.broken = matches!(result, Err(ImapError::Network(_)));
        result
    }

    async fn run(
        &mut self,
        command: &str,
        verb: &str,
        reply: &mut (dyn FnMut(&str) -> Vec<u8> + Send),
    ) -> Result<Answer, ImapError> {
        self.tag += 1;
        let tag = format!("F{}", self.tag);
        self.send(format!("{tag} {command}").as_bytes()).await?;
        self.until(&tag, verb, reply).await
    }

    async fn until(
        &mut self,
        tag: &str,
        verb: &str,
        reply: &mut (dyn FnMut(&str) -> Vec<u8> + Send),
    ) -> Result<Answer, ImapError> {
        let mut answer = Answer::default();
        loop {
            let response = self.response().await?;
            let Some(first) = response.first() else {
                continue;
            };
            if first.is("+") {
                let text = response.get(1).and_then(Value::text).unwrap_or_default();
                let line = reply(&text);
                self.send(&line).await?;
            } else if first.is(tag) {
                if response.get(1).is_some_and(|v| v.is("OK")) {
                    answer.done = response;
                    return Ok(answer);
                }
                let text: Vec<String> = response[1..].iter().filter_map(Value::text).collect();
                return Err(ImapError::Refused {
                    command: verb.to_owned(),
                    text: text.join(" "),
                });
            } else {
                if first.is("*") && response.get(1).is_some_and(|v| v.is("BYE")) && verb != "LOGOUT"
                {
                    let text: Vec<String> = response[2..].iter().filter_map(Value::text).collect();
                    return Err(ImapError::Network(text.join(" ")));
                }
                answer.untagged.push(response);
            }
        }
    }

    /// Signs in with an OAuth access token (Gmail, `XOAUTH2`).
    pub async fn login_oauth(&mut self, user: &str, token: &str) -> Result<(), ImapError> {
        let raw = format!("user={user}\x01auth=Bearer {token}\x01\x01");
        // It sends the reason of a failure as a challenge and wants an empty line.
        self.command(&format!("AUTHENTICATE XOAUTH2 {}", STANDARD.encode(raw)))
            .await
            .map(|_| ())
    }

    /// Signs in with a password, with the method of the configuration or the best on offer.
    pub async fn login(
        &mut self,
        user: &str,
        password: &str,
        method: AuthMethod,
    ) -> Result<(), ImapError> {
        self.read_capabilities().await?;
        let method = match method {
            AuthMethod::Auto if self.can("AUTH=PLAIN") => AuthMethod::Plain,
            AuthMethod::Auto if !self.can("LOGINDISABLED") => AuthMethod::Login,
            AuthMethod::Auto if self.can("AUTH=CRAM-MD5") => AuthMethod::CramMd5,
            AuthMethod::Auto => AuthMethod::Plain,
            chosen => chosen,
        };
        let result = match method {
            AuthMethod::CramMd5 => {
                self.ask("AUTHENTICATE CRAM-MD5", "sign-in", &mut |challenge| {
                    crate::sasl::cram_md5(user, password, challenge).into_bytes()
                })
                .await
            }
            AuthMethod::Login if user.is_ascii() && password.is_ascii() => {
                let command = format!("LOGIN {} {}", quote(user), quote(password));
                self.ask(&command, "sign-in", &mut |_| Vec::new()).await
            }
            _ => {
                let secret = crate::sasl::plain(user, password);
                if self.can("SASL-IR") {
                    let command = format!("AUTHENTICATE PLAIN {}", secret.as_str());
                    self.ask(&command, "sign-in", &mut |_| Vec::new()).await
                } else {
                    self.ask("AUTHENTICATE PLAIN", "sign-in", &mut |_| {
                        secret.as_bytes().to_vec()
                    })
                    .await
                }
            }
        };
        match result {
            Ok(_) => {}
            Err(ImapError::Refused { text, .. }) if is_temporary(&text) => {
                return Err(ImapError::Network(text));
            }
            Err(ImapError::Refused { text, .. }) if is_not_allowed(&text) => {
                return Err(ImapError::NotAllowed(text));
            }
            Err(ImapError::Refused { text, .. }) => return Err(ImapError::Auth(text)),
            Err(e) => return Err(e),
        }
        // They often change once signed in.
        self.read_capabilities().await
    }

    pub async fn list(&mut self) -> Result<Vec<Listed>, ImapError> {
        let responses = self.command("LIST \"\" \"*\"").await?;
        Ok(responses
            .iter()
            .filter(|r| r.get(1).is_some_and(|v| v.is("LIST")))
            .filter_map(|r| {
                Some(Listed {
                    attributes: r.get(2)?.list()?.iter().filter_map(Value::text).collect(),
                    delimiter: r.get(3)?.text().filter(|d| !d.is_empty()),
                    raw_name: r.get(4)?.text()?,
                })
            })
            .collect())
    }

    /// Opens a mailbox read-only: nothing done afterwards marks messages as read.
    pub async fn examine(&mut self, raw_name: &str) -> Result<Mailbox, ImapError> {
        self.open(raw_name, false).await
    }

    /// Opens a mailbox to change it, unless it is open already.
    pub async fn select(&mut self, raw_name: &str) -> Result<(), ImapError> {
        if self
            .selected
            .as_ref()
            .is_some_and(|(name, writable)| name == raw_name && *writable)
        {
            return Ok(());
        }
        self.open(raw_name, true).await.map(|_| ())
    }

    /// Opens a mailbox to read from it, unless it is open already.
    pub async fn view(&mut self, raw_name: &str) -> Result<(), ImapError> {
        if self
            .selected
            .as_ref()
            .is_some_and(|(name, _)| name == raw_name)
        {
            return Ok(());
        }
        self.open(raw_name, false).await.map(|_| ())
    }

    async fn open(&mut self, raw_name: &str, writable: bool) -> Result<Mailbox, ImapError> {
        self.selected = None;
        let verb = if writable { "SELECT" } else { "EXAMINE" };
        let condstore = if self.can("CONDSTORE") {
            " (CONDSTORE)"
        } else {
            ""
        };
        let command = format!("{verb} {}{condstore}", quote(raw_name));
        let answer = self.ask(&command, verb, &mut |_| Vec::new()).await?;
        let mut mailbox = Mailbox::default();
        for r in &answer.untagged {
            if r.get(2).is_some_and(|v| v.is("EXISTS")) {
                mailbox.exists = small(&r[1]);
            }
        }
        let code = |name: &str| {
            answer
                .code(name)
                .and_then(|a| a.first()?.parse::<u64>().ok())
                .unwrap_or(0)
        };
        mailbox.uid_validity = u32::try_from(code("UIDVALIDITY")).unwrap_or(0);
        mailbox.uid_next = u32::try_from(code("UIDNEXT")).unwrap_or(0);
        mailbox.highest_modseq = code("HIGHESTMODSEQ");
        self.selected = Some((raw_name.to_owned(), writable));
        Ok(mailbox)
    }

    /// Numbers of a mailbox, without opening it.
    pub async fn status(&mut self, raw_name: &str) -> Result<Status, ImapError> {
        let modseq = if self.can("CONDSTORE") {
            " HIGHESTMODSEQ"
        } else {
            ""
        };
        let command = format!(
            "STATUS {} (MESSAGES UNSEEN UIDNEXT UIDVALIDITY{modseq})",
            quote(raw_name)
        );
        let answer = self.ask(&command, "STATUS", &mut |_| Vec::new()).await?;
        let items = answer
            .untagged
            .iter()
            .find(|r| r.get(1).is_some_and(|v| v.is("STATUS")))
            .and_then(|r| r.last()?.list())
            .unwrap_or_default();
        let get = |name: &str| {
            items
                .chunks_exact(2)
                .find(|p| p[0].is(name))
                .and_then(|p| p[1].number())
                .unwrap_or(0)
        };
        let short = |name: &str| u32::try_from(get(name)).unwrap_or(0);
        Ok(Status {
            messages: short("MESSAGES"),
            unseen: short("UNSEEN"),
            uid_next: short("UIDNEXT"),
            uid_validity: short("UIDVALIDITY"),
            highest_modseq: get("HIGHESTMODSEQ"),
        })
    }

    /// Flags of the messages from `low` up; with `since`, only those changed after that
    /// `MODSEQ`.
    pub async fn fetch_flags(
        &mut self,
        low: u32,
        since: Option<u64>,
    ) -> Result<Vec<Fetched>, ImapError> {
        let since = since.map_or_else(String::new, |m| format!(" (CHANGEDSINCE {m})"));
        let responses = self
            .command(&format!("UID FETCH {}:* (UID FLAGS){since}", low.max(1)))
            .await?;
        Ok(responses
            .into_iter()
            .filter_map(Fetched::new)
            // `n:*` always includes the last message, even below `n`.
            .filter(|f| f.uid >= low)
            .collect())
    }

    /// Adds or removes flags in the open mailbox.
    pub async fn store_flags(
        &mut self,
        uids: &[u32],
        add: bool,
        flags: &str,
    ) -> Result<(), ImapError> {
        if uids.is_empty() {
            return Ok(());
        }
        let sign = if add { '+' } else { '-' };
        self.command(&format!(
            "UID STORE {} {sign}FLAGS.SILENT ({flags})",
            uid_set(uids)
        ))
        .await
        .map(|_| ())
    }

    /// Moves messages of the open mailbox. Returns their new UIDs, when the server tells them.
    pub async fn move_to(
        &mut self,
        uids: &[u32],
        raw_name: &str,
    ) -> Result<Vec<(u32, u32)>, ImapError> {
        if uids.is_empty() {
            return Ok(Vec::new());
        }
        let set = uid_set(uids);
        let atomic = self.can("MOVE");
        let verb = if atomic { "UID MOVE" } else { "UID COPY" };
        let command = format!("{verb} {set} {}", quote(raw_name));
        let answer = self.ask(&command, verb, &mut |_| Vec::new()).await?;
        let moved = answer.code("COPYUID").map_or_else(Vec::new, |args| {
            let from = args.get(1).map(|s| expand_set(s)).unwrap_or_default();
            let to = args.get(2).map(|s| expand_set(s)).unwrap_or_default();
            if from.len() == to.len() {
                from.into_iter().zip(to).collect()
            } else {
                Vec::new()
            }
        });
        if !atomic {
            self.erase(uids).await?;
        }
        Ok(moved)
    }

    /// Deletes messages of the open mailbox for good, and only those.
    pub async fn erase(&mut self, uids: &[u32]) -> Result<(), ImapError> {
        if uids.is_empty() {
            return Ok(());
        }
        if self.can("UIDPLUS") {
            self.store_flags(uids, true, "\\Deleted").await?;
            self.command(&format!("UID EXPUNGE {}", uid_set(uids)))
                .await?;
            return Ok(());
        }
        // A plain EXPUNGE takes away whatever is marked: spare what others marked.
        let marked: Vec<u32> = self
            .uid_search("DELETED")
            .await?
            .into_iter()
            .filter(|u| !uids.contains(u))
            .collect();
        self.store_flags(&marked, false, "\\Deleted").await?;
        self.store_flags(uids, true, "\\Deleted").await?;
        self.command("EXPUNGE").await?;
        self.store_flags(&marked, true, "\\Deleted").await
    }

    /// Adds a message to a mailbox. Returns its UID, when the server tells it.
    pub async fn append(
        &mut self,
        raw_name: &str,
        flags: &str,
        message: &[u8],
    ) -> Result<Option<u32>, ImapError> {
        let command = format!("APPEND {} ({flags}) {{{}}}", quote(raw_name), message.len());
        let answer = self
            .ask(&command, "APPEND", &mut |_| message.to_vec())
            .await?;
        Ok(answer
            .code("APPENDUID")
            .and_then(|a| a.get(1)?.parse().ok()))
    }

    pub async fn create(&mut self, raw_name: &str) -> Result<(), ImapError> {
        self.command(&format!("CREATE {}", quote(raw_name))).await?;
        // Some servers hide the folders nobody subscribed to.
        let _ = self
            .command(&format!("SUBSCRIBE {}", quote(raw_name)))
            .await;
        Ok(())
    }

    /// Waits for news in the open mailbox until `end` or `wake`. Returns whether the server had
    /// any. Without `IDLE` it just waits.
    pub async fn wait_for_news(&mut self, end: Instant, wake: &Notify) -> Result<bool, ImapError> {
        if !self.can("IDLE") {
            tokio::select! {
                () = wake.notified() => {}
                () = tokio::time::sleep_until(end) => {}
            }
            return Ok(false);
        }
        self.tag += 1;
        let tag = format!("F{}", self.tag);
        self.send(format!("{tag} IDLE").as_bytes()).await?;
        self.idling = Some(tag);
        let mut news = false;
        while !news {
            // Looking at the buffer can be interrupted without losing anything.
            tokio::select! {
                () = wake.notified() => break,
                () = tokio::time::sleep_until(end) => break,
                filled = self.stream.fill_buf() => {
                    if filled.map_or(true, <[u8]>::is_empty) {
                        self.broken = true;
                        return Err(ImapError::Network("connection closed".into()));
                    }
                }
            }
            let response = tokio::time::timeout(COMMAND_TIMEOUT, self.response())
                .await
                .map_err(|_| ImapError::Network("IDLE: timeout".into()))
                .flatten()
                .inspect_err(|_| self.broken = true)?;
            news = response
                .get(2)
                .is_some_and(|v| v.is("EXISTS") || v.is("EXPUNGE") || v.is("FETCH"));
        }
        let ended = tokio::time::timeout(Duration::from_secs(20), self.end_idle())
            .await
            .unwrap_or_else(|_| Err(ImapError::Network("IDLE: timeout".into())));
        if ended.is_err() {
            self.broken = true;
        }
        ended.map(|()| news)
    }

    async fn end_idle(&mut self) -> Result<(), ImapError> {
        let Some(tag) = self.idling.take() else {
            return Ok(());
        };
        self.send(b"DONE").await?;
        match self.until(&tag, "IDLE", &mut |_| Vec::new()).await {
            Ok(_) | Err(ImapError::Refused { .. }) => Ok(()),
            Err(e) => Err(e),
        }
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

fn small(v: &Value) -> u32 {
    v.number().and_then(|n| u32::try_from(n).ok()).unwrap_or(0)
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
    fn a_closed_door_is_not_a_wrong_password() {
        // Alice and TIM, from another operator's network.
        assert!(is_not_allowed("IMAP4 access not allowed"));
        assert!(is_not_allowed("Your account is not enabled for IMAP use"));
        assert!(is_not_allowed("IMAP access is disabled for this mailbox"));
        assert!(!is_not_allowed("LOGIN failed"));
        assert!(!is_not_allowed(
            "[AUTHENTICATIONFAILED] Invalid credentials"
        ));
        assert!(ImapError::NotAllowed(String::new()).is_transient());
    }

    #[test]
    fn reads_uid_sets() {
        assert_eq!(expand_set("3,7:5,9"), [3, 5, 6, 7, 9]);
        assert!(expand_set("1:4000000000").is_empty());
    }

    #[test]
    fn finds_response_codes() {
        let answer = Answer {
            untagged: vec![value::parse(b"* OK [COPYUID 7 3,5 10:11] Moved\r\n")],
            done: value::parse(b"F1 OK [APPENDUID 7 42] Done\r\n"),
        };
        assert_eq!(answer.code("APPENDUID").unwrap(), ["7", "42"]);
        assert_eq!(answer.code("copyuid").unwrap(), ["7", "3,5", "10:11"]);
        assert!(answer.code("UIDNEXT").is_none());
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
