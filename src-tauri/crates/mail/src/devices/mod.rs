//! The user's devices tell each other settings, signatures, templates and reminders through a
//! folder of one of the user's own accounts (`docs/ARCHITECTURE.md` §4.9). No other server is
//! involved, and the provider only sees sealed data.
//!
//! Each device keeps one message there with all it knows, and reads those of the others:
//! nobody writes what belongs to somebody else, so there is nothing to lock. The files of the
//! templates have messages of their own.

mod seal;

use std::collections::{BTreeMap, HashMap};
use std::future::Future;
use std::time::{Duration, Instant};

use flymail_core::mail::Address;
use flymail_store::devices::{self as repo, Applied, Record};
use flymail_store::{Store, StoreError};
use mail_builder::MessageBuilder;
use mail_builder::headers::raw::Raw;
use mail_parser::{MessageParser, MimeHeaders as _};
use serde::{Deserialize, Serialize};

pub use seal::Key;

use crate::sync::SyncError;

/// The folder, or the hidden label of Gmail.
pub const FOLDER: &str = "Flymail Sync";
pub const SUBJECT: &str = "Flymail: dati dei tuoi dispositivi";
/// Says what a message is, without opening it.
pub const HEADER: &str = "X-Flymail";
const NOTE: &str = "Qui Flymail conserva, cifrati, preferenze, firme, modelli e promemoria per \
    tenerli uguali su tutti i tuoi dispositivi. Non contiene email né password.\n\nSe elimini \
    questo messaggio non perdi nulla: Flymail lo crea di nuovo.\n";
const FORMAT: u32 = 1;
/// A file nobody mentions may have just arrived, before the template it belongs to.
const UNUSED: Duration = Duration::from_secs(3600);

/// Numbers in `device_state`: changes made here so far, and those already told.
const CHANGES: &str = "changes";
/// `-1` makes this device say everything again.
pub const TOLD: &str = "told";
/// Set until what is here has met what the others have.
pub const JOINING: &str = "joining";

/// Whether a message is one of these and not mail.
#[must_use]
pub fn is_ours(subject: &str, from: Option<&Address>, account_email: &str) -> bool {
    subject == SUBJECT && from.is_some_and(|f| f.email.eq_ignore_ascii_case(account_email))
}

/// Where the messages are. An id always means the same message, which never changes.
pub trait Shelf: Sync {
    fn list(&self) -> impl Future<Output = Result<Vec<String>, SyncError>> + Send;
    /// What [`HEADER`] says, for the messages that have it.
    fn names(
        &self,
        ids: &[String],
    ) -> impl Future<Output = Result<HashMap<String, String>, SyncError>> + Send;
    /// The whole message, or `None` if it is no longer there.
    fn read(&self, id: &str) -> impl Future<Output = Result<Option<Vec<u8>>, SyncError>> + Send;
    fn add(&self, mime: &[u8]) -> impl Future<Output = Result<(), SyncError>> + Send;
    /// Deletes for good.
    fn remove(&self, ids: &[String]) -> impl Future<Output = Result<(), SyncError>> + Send;
}

#[derive(Debug, thiserror::Error)]
pub enum DeviceError {
    /// Another device made a new code.
    #[error("the code has changed")]
    CodeChanged,
    #[error(transparent)]
    Sync(#[from] SyncError),
}

impl From<StoreError> for DeviceError {
    fn from(e: StoreError) -> Self {
        Self::Sync(e.into())
    }
}

/// One of the user's devices.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Peer {
    pub id: String,
    pub name: String,
    /// `macos`, `windows` or `android`.
    pub platform: String,
    /// When it last told something (milliseconds).
    pub at: i64,
}

#[derive(Debug, Serialize, Deserialize)]
struct State {
    flymail: u32,
    #[serde(flatten)]
    who: Peer,
    records: Vec<Record>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    State,
    File,
}

/// `kind.epoch.key.id`
#[derive(Debug, Clone, PartialEq, Eq)]
struct Name {
    kind: Kind,
    epoch: i64,
    key: String,
    id: String,
}

impl Name {
    fn parse(text: &str) -> Option<Self> {
        let mut parts = text.trim().splitn(4, '.');
        Some(Self {
            kind: match parts.next()? {
                "state" => Kind::State,
                "file" => Kind::File,
                _ => return None,
            },
            epoch: parts.next()?.parse().ok()?,
            key: parts.next()?.to_owned(),
            id: parts.next()?.to_owned(),
        })
    }
}

impl std::fmt::Display for Name {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let kind = match self.kind {
            Kind::State => "state",
            Kind::File => "file",
        };
        write!(f, "{kind}.{}.{}.{}", self.epoch, self.key, self.id)
    }
}

fn wrap(email: &str, name: &Name, sealed: &[u8]) -> Result<Vec<u8>, SyncError> {
    MessageBuilder::new()
        .from(("Flymail", email))
        .to(email)
        .subject(SUBJECT)
        .message_id(format!("{}@flymail.invalid", crate::compose::random_id()))
        .header(HEADER, Raw::new(name.to_string()))
        .text_body(NOTE)
        .attachment("application/octet-stream", "flymail.bin", sealed)
        .write_to_vec()
        .map_err(|e| SyncError::Other(e.to_string()))
}

/// The sealed data, and the name it was sealed under.
fn unwrap(mime: &[u8]) -> Option<(String, Vec<u8>)> {
    let message = MessageParser::default().parse(mime)?;
    let name = message.header_raw(HEADER)?.trim().to_owned();
    let part = message
        .attachments()
        .find(|p| p.attachment_name() == Some("flymail.bin"))?;
    Some((name, part.contents().to_vec()))
}

/// Looks for the folder of `key`. Returns the key with its age, or `None` if it is not here.
pub async fn find(folder: &impl Shelf, key: &Key) -> Result<Option<Key>, SyncError> {
    let ids = folder.list().await?;
    let mine = key_id(key);
    Ok(folder
        .names(&ids)
        .await?
        .values()
        .filter_map(|n| Name::parse(n))
        .filter(|n| n.key == mine && n.kind == Kind::State)
        .map(|n| n.epoch)
        .max()
        .map(|epoch| key.clone().with_epoch(epoch)))
}

/// Whether other devices already use this account.
pub async fn in_use(folder: &impl Shelf) -> Result<bool, SyncError> {
    let ids = folder.list().await?;
    Ok(folder
        .names(&ids)
        .await?
        .values()
        .filter_map(|n| Name::parse(n))
        .any(|n| n.kind == Kind::State))
}

fn key_id(key: &Key) -> String {
    key.tag("key", 4)
}

/// What a round did.
#[derive(Debug, Clone, Default)]
pub struct Round {
    pub applied: Applied,
    /// The other devices, the most recent first.
    pub peers: Vec<Peer>,
}

/// This device's side.
#[derive(Debug)]
pub struct Devices {
    pub store: Store,
    pub key: Key,
    pub me: Peer,
    pub account_email: String,
    /// Makes safe the HTML that comes from the others.
    pub clean: fn(&str) -> String,
    /// What is in the folder, by id. `None`: nothing of ours.
    known: HashMap<String, Option<Name>>,
    /// States already read, by id.
    read: HashMap<String, Peer>,
    /// Since when a file is not mentioned.
    unused: HashMap<String, Instant>,
}

impl Devices {
    #[must_use]
    pub fn new(
        store: Store,
        key: Key,
        me: Peer,
        account_email: String,
        clean: fn(&str) -> String,
    ) -> Self {
        Self {
            store,
            key,
            me,
            account_email,
            clean,
            known: HashMap::new(),
            read: HashMap::new(),
            unused: HashMap::new(),
        }
    }

    /// Notes what changed here. Returns whether there is something the others do not know.
    pub async fn note(&self) -> Result<bool, StoreError> {
        let me = self.me.id.clone();
        self.store
            .write(move |tx| {
                take_note(tx, &me)?;
                Ok(number(tx, CHANGES)? != number(tx, TOLD)?)
            })
            .await
    }

    /// Reads what the others say and tells them what changed here.
    pub async fn round(&mut self, folder: &impl Shelf) -> Result<Round, DeviceError> {
        self.look(folder).await?;
        let mine = key_id(&self.key);
        let current = |n: &Name| n.key == mine;
        let entries: Vec<(String, Name)> = self
            .known
            .iter()
            .filter_map(|(id, n)| Some((id.clone(), n.clone()?)))
            .collect();
        if entries
            .iter()
            .any(|(_, n)| !current(n) && n.kind == Kind::State && n.epoch > self.key.epoch())
        {
            return Err(DeviceError::CodeChanged);
        }

        let mut records = Vec::new();
        let mut readable = true;
        for (id, name) in entries
            .iter()
            .filter(|(_, n)| current(n) && n.kind == Kind::State)
        {
            if self.read.contains_key(id) {
                continue;
            }
            let Some(message) = folder.read(id).await? else {
                continue;
            };
            if let Some(state) = self.open_state(name, &message) {
                records.extend(state.records);
                self.read.insert(id.clone(), state.who);
            } else {
                readable = false;
                tracing::warn!("a message of another device cannot be read");
            }
        }

        let files = self.take(records).await?;
        for sha in files.iter().filter(|(_, here)| !**here).map(|(sha, _)| sha) {
            let tag = self.key.tag(sha, 12);
            let found = entries
                .iter()
                .find(|(_, n)| current(n) && n.kind == Kind::File && n.id == tag);
            if let Some((id, name)) = found {
                self.fetch_file(folder, id, name, sha).await?;
            }
        }
        let applied = self.apply().await?;
        self.tell(folder, &entries).await?;
        if readable {
            self.sweep(folder, &entries, &files).await?;
        }

        let mut peers: BTreeMap<&str, &Peer> = BTreeMap::new();
        for p in self.read.values().filter(|p| p.id != self.me.id) {
            let best = peers.entry(&p.id).or_insert(p);
            if p.at > best.at {
                *best = p;
            }
        }
        let mut peers: Vec<Peer> = peers.into_values().cloned().collect();
        peers.sort_by_key(|p| std::cmp::Reverse(p.at));
        Ok(Round { applied, peers })
    }

    /// What is in the folder now.
    async fn look(&mut self, folder: &impl Shelf) -> Result<(), SyncError> {
        let ids = folder.list().await?;
        self.known.retain(|id, _| ids.contains(id));
        self.read.retain(|id, _| ids.contains(id));
        let new: Vec<String> = ids
            .into_iter()
            .filter(|id| !self.known.contains_key(id))
            .collect();
        if !new.is_empty() {
            let names = folder.names(&new).await?;
            for id in new {
                let name = names.get(&id).and_then(|n| Name::parse(n));
                self.known.insert(id, name);
            }
        }
        Ok(())
    }

    fn open_state(&self, name: &Name, mime: &[u8]) -> Option<State> {
        let (written, sealed) = unwrap(mime)?;
        // The name is part of what is sealed: a message cannot pass itself off as another.
        let name = name.to_string();
        if written != name {
            return None;
        }
        let state: State = serde_json::from_slice(&self.key.open(&name, &sealed)?).ok()?;
        (state.flymail == FORMAT).then_some(state)
    }

    async fn take(&self, records: Vec<Record>) -> Result<BTreeMap<String, bool>, StoreError> {
        let me = self.me.id.clone();
        self.store
            .write(move |tx| {
                take_note(tx, &me)?;
                repo::merge(tx, &records)?;
                repo::files(tx)
            })
            .await
    }

    async fn fetch_file(
        &self,
        folder: &impl Shelf,
        id: &str,
        name: &Name,
        sha: &str,
    ) -> Result<(), SyncError> {
        let Some(mime) = folder.read(id).await? else {
            return Ok(());
        };
        let name = name.to_string();
        let data = unwrap(&mime)
            .filter(|(written, _)| *written == name)
            .and_then(|(_, sealed)| self.key.open(&name, &sealed));
        let kept = match data {
            Some(data) => {
                let sha = sha.to_owned();
                self.store
                    .write(move |tx| repo::put_file(tx, &sha, &data))
                    .await?
            }
            None => false,
        };
        if !kept {
            tracing::warn!("a file of a template cannot be read");
        }
        Ok(())
    }

    async fn apply(&self) -> Result<Applied, StoreError> {
        let (me, clean) = (self.me.id.clone(), self.clean);
        self.store
            .write(move |tx| {
                take_note(tx, &me)?;
                repo::apply(tx, &clean)
            })
            .await
    }

    /// Replaces the message of this device, if there is something new to tell.
    async fn tell(
        &mut self,
        folder: &impl Shelf,
        entries: &[(String, Name)],
    ) -> Result<(), SyncError> {
        let mine = key_id(&self.key);
        let mut old: Vec<&String> = entries
            .iter()
            .filter(|(_, n)| n.key == mine && n.kind == Kind::State && n.id == self.me.id)
            .map(|(id, _)| id)
            .collect();
        let (changes, told) = self
            .store
            .read(|c| Ok((number(c, CHANGES)?, number(c, TOLD)?)))
            .await?;
        if changes == told && !old.is_empty() {
            // One is enough: the others are left from a round that was interrupted.
            let latest = old
                .iter()
                .max_by_key(|id| self.read.get(**id).map_or(0, |p| p.at))
                .copied();
            old.retain(|id| Some(*id) != latest);
        } else {
            let (records, files, changes) = self
                .store
                .write(|tx| Ok((repo::export(tx)?, repo::files(tx)?, number(tx, CHANGES)?)))
                .await?;
            for sha in files.iter().filter(|(_, here)| **here).map(|(sha, _)| sha) {
                let tag = self.key.tag(sha, 12);
                if entries.iter().any(|(_, n)| n.key == mine && n.id == tag) {
                    continue;
                }
                let wanted = sha.clone();
                let Some(data) = self.store.read(move |c| repo::file(c, &wanted)).await? else {
                    continue;
                };
                self.put(folder, Kind::File, tag, &data).await?;
            }
            self.me.at = flymail_store::mail::now_ms();
            let state = State {
                flymail: FORMAT,
                who: self.me.clone(),
                records,
            };
            let json = serde_json::to_vec(&state).map_err(|e| SyncError::Other(e.to_string()))?;
            self.put(folder, Kind::State, self.me.id.clone(), &json)
                .await?;
            self.store
                .write(move |tx| repo::set_state(tx, TOLD, Some(&changes.to_string())))
                .await?;
        }
        let old: Vec<String> = old.into_iter().cloned().collect();
        if !old.is_empty() {
            folder.remove(&old).await?;
        }
        Ok(())
    }

    async fn put(
        &self,
        folder: &impl Shelf,
        kind: Kind,
        id: String,
        data: &[u8],
    ) -> Result<(), SyncError> {
        let name = Name {
            kind,
            epoch: self.key.epoch(),
            key: key_id(&self.key),
            id,
        };
        let sealed = self.key.seal(&name.to_string(), data);
        folder
            .add(&wrap(&self.account_email, &name, &sealed)?)
            .await
    }

    /// Deletes what is sealed with an older code, and the files no template uses any more.
    async fn sweep(
        &mut self,
        folder: &impl Shelf,
        entries: &[(String, Name)],
        files: &BTreeMap<String, bool>,
    ) -> Result<(), SyncError> {
        let mine = key_id(&self.key);
        let used: Vec<String> = files.keys().map(|sha| self.key.tag(sha, 12)).collect();
        let mut gone = Vec::new();
        let mut unused = HashMap::new();
        for (id, name) in entries {
            if name.key != mine {
                if name.epoch < self.key.epoch() {
                    gone.push(id.clone());
                }
            } else if name.kind == Kind::File && !used.contains(&name.id) {
                let since = self.unused.get(id).copied().unwrap_or_else(Instant::now);
                if since.elapsed() > UNUSED {
                    gone.push(id.clone());
                } else {
                    unused.insert(id.clone(), since);
                }
            }
        }
        self.unused = unused;
        if !gone.is_empty() {
            folder.remove(&gone).await?;
        }
        Ok(())
    }

    /// Takes away what this device keeps in the folder. With `everything`, all the devices
    /// lose what is there (not what they have).
    pub async fn leave(&mut self, folder: &impl Shelf, everything: bool) -> Result<(), SyncError> {
        self.look(folder).await?;
        let mine = key_id(&self.key);
        let gone: Vec<String> = self
            .known
            .iter()
            .filter(|(_, n)| {
                n.as_ref().is_some_and(|n| {
                    everything || (n.key == mine && n.kind == Kind::State && n.id == self.me.id)
                })
            })
            .map(|(id, _)| id.clone())
            .collect();
        if !gone.is_empty() {
            folder.remove(&gone).await?;
        }
        Ok(())
    }

    /// Takes away the message of a device no longer in use. What it said stays with the others.
    pub async fn dismiss(&mut self, folder: &impl Shelf, device: &str) -> Result<(), DeviceError> {
        self.round(folder).await?;
        let gone: Vec<String> = self
            .known
            .iter()
            .filter(|(_, n)| {
                n.as_ref()
                    .is_some_and(|n| n.kind == Kind::State && n.id == device)
            })
            .map(|(id, _)| id.clone())
            .collect();
        // This device may be the only one left to remember it.
        self.store
            .write(|tx| repo::set_state(tx, TOLD, Some("-1")))
            .await?;
        self.round(folder).await?;
        if !gone.is_empty() {
            folder.remove(&gone).await?;
        }
        Ok(())
    }
}

fn number(c: &flymail_store::rusqlite::Connection, key: &str) -> Result<i64, StoreError> {
    Ok(repo::state(c, key)?
        .and_then(|v| v.parse().ok())
        .unwrap_or(0))
}

/// Notes the changes made here. The first time, what is here gives way to what the others have.
fn take_note(tx: &flymail_store::rusqlite::Transaction<'_>, me: &str) -> Result<(), StoreError> {
    let joining = repo::state(tx, JOINING)?.is_some();
    if repo::collect(tx, me, joining)? {
        let changes = number(tx, CHANGES)? + 1;
        repo::set_state(tx, CHANGES, Some(&changes.to_string()))?;
    }
    if joining {
        repo::set_state(tx, JOINING, None)?;
    }
    Ok(())
}
