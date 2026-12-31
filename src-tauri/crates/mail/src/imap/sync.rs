//! Sync of IMAP accounts (`docs/ARCHITECTURE.md` §4.5): new mail and changes folder by folder,
//! the history from the newest message back, texts and attachments on demand.
//!
//! A message has one identity, computed from its headers, whatever folder it is in: moving it
//! from another device, or a server that renumbers a folder (`UIDVALIDITY`), never makes a
//! second one.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::{Deref, DerefMut};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use flymail_core::server::{CertCheck, Protocol, ServerConfig, TlsReport};
use flymail_store::imap::{self as cache, Flags, MailFolder};
use flymail_store::{Store, compose as drafts, lessons, mail as repo, ops, servers};
use sha2::{Digest, Sha256};
use tokio::sync::{Mutex, MutexGuard, Notify};
use tokio::time::Instant;
use zeroize::Zeroizing;

use super::content::{self, message, previews};
use super::{Client, Fetched, ImapError, Status, Target, Value, folders};
use crate::gmail::convert::{Prepared, prepare};
use crate::headers;
use crate::smtp;
use crate::sync::{EventSink, Stage, SyncError, SyncEvent};

const FIRST_CHUNK: usize = 60;
const CHUNK: usize = 250;
const BODY_CHUNK: usize = 40;
/// Messages whose flags are compared at every look, on servers that do not tell what changed.
const WINDOW: usize = 500;
/// How often all the flags of a folder are compared, on those servers.
const FULL_CHECK: i64 = 15 * 60 * 1000;
/// How often the folders other than the main ones are looked at.
const OTHERS_EVERY: Duration = Duration::from_secs(60);
const LIST_EVERY: Duration = Duration::from_secs(300);
/// A connection unused for longer is checked before relying on it.
const STALE: Duration = Duration::from_secs(20);

/// The settings of an account, from the database and the keychain.
pub struct Setup {
    pub store: Store,
    pub account: i64,
    pub account_email: String,
    pub imap: ServerConfig,
    pub smtp: ServerConfig,
    pub imap_password: Zeroizing<String>,
    pub smtp_password: Zeroizing<String>,
    pub events: EventSink,
}

impl std::fmt::Debug for Setup {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Setup")
            .field("account", &self.account)
            .finish_non_exhaustive()
    }
}

type Slot = Mutex<Option<(Client, Instant)>>;

#[derive(Default)]
struct Shared {
    /// Held by whoever is comparing the cache with the server, or changing both: a sync step
    /// must not write what it read before a change that happened meanwhile.
    busy: Mutex<()>,
    /// Sync and `IDLE`.
    main: Slot,
    /// What the user is waiting for, and the queue.
    side: Slot,
    /// When the folders were last listed, and all of them looked at.
    listed: Mutex<Option<Instant>>,
    scanned: Mutex<Option<Instant>>,
    pushes: AtomicBool,
}

#[derive(Clone)]
pub struct ImapSync {
    setup: Arc<Setup>,
    shared: Arc<Shared>,
}

impl std::fmt::Debug for ImapSync {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ImapSync")
            .field("account", &self.setup.account)
            .finish_non_exhaustive()
    }
}

/// A connection borrowed from its slot.
pub(super) struct Lease<'a>(MutexGuard<'a, Option<(Client, Instant)>>);

impl Deref for Lease<'_> {
    type Target = Client;
    fn deref(&self) -> &Client {
        &self.0.as_ref().expect("a lease always has a client").0
    }
}

impl DerefMut for Lease<'_> {
    fn deref_mut(&mut self) -> &mut Client {
        &mut self.0.as_mut().expect("a lease always has a client").0
    }
}

/// Identity of a message: the same for all its copies, on any server that keeps its headers.
/// `fallback` tells apart the messages without a `Message-ID`.
#[must_use]
pub fn message_key(headers: &[(String, String)], fallback: &str) -> String {
    let get = |name: &str| {
        headers
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.split_whitespace().collect::<Vec<_>>().join(" "))
            .unwrap_or_default()
    };
    let id = get("Message-ID");
    let mut hash = Sha256::new();
    // The id alone would let a message pass itself off as another one.
    for part in [&id, &get("Date"), &get("From"), &get("Subject")] {
        hash.update(part.as_bytes());
        hash.update([0]);
    }
    if id.is_empty() {
        hash.update(fallback.as_bytes());
    }
    hash.finalize()[..16]
        .iter()
        .fold(String::with_capacity(32), |mut out, b| {
            use std::fmt::Write as _;
            let _ = write!(out, "{b:02x}");
            out
        })
}

fn flags_of(f: &Fetched) -> (Flags, bool) {
    let list = f.get("FLAGS").and_then(Value::list).unwrap_or_default();
    let has = |name: &str| list.iter().any(|v| v.is(name));
    (
        Flags {
            seen: has("\\Seen"),
            flagged: has("\\Flagged"),
            draft: has("\\Draft"),
        },
        has("\\Deleted"),
    )
}

/// What is different in a folder since the last look.
#[derive(Default)]
struct Changes {
    /// No longer on the server.
    gone: BTreeSet<u32>,
    /// Marked to be deleted by a client that never empties: gone for the user.
    hidden: BTreeSet<u32>,
    reflagged: Vec<(u32, i64, Flags)>,
    /// To download.
    missing: BTreeSet<u32>,
}

impl Changes {
    /// Compares the flags on the server with the cached ones. What arrived from `next` on is
    /// looked for separately.
    fn compare(&mut self, known: &BTreeMap<u32, (i64, Flags)>, found: &[Fetched], next: u32) {
        for x in found {
            let (flags, deleted) = flags_of(x);
            match known.get(&x.uid) {
                Some(_) if deleted => {
                    self.hidden.insert(x.uid);
                }
                Some((message, old)) if *old != flags => {
                    self.reflagged.push((x.uid, *message, flags));
                }
                None if !deleted && x.uid < next => {
                    self.missing.insert(x.uid);
                }
                _ => {}
            }
        }
    }
}

impl ImapSync {
    #[must_use]
    pub fn new(setup: Setup) -> Self {
        Self {
            setup: Arc::new(setup),
            shared: Arc::default(),
        }
    }

    #[must_use]
    pub fn account(&self) -> i64 {
        self.setup.account
    }

    #[must_use]
    pub fn store(&self) -> &Store {
        &self.setup.store
    }

    pub(super) fn setup(&self) -> &Setup {
        &self.setup
    }

    pub(super) fn emit(&self, event: SyncEvent) {
        (self.setup.events)(event);
    }

    // -----------------------------------------------------------------------------------------
    // Connections

    /// Where to connect, with the key remembered for the server if it matters.
    async fn target(&self, server: &ServerConfig) -> Result<Target, SyncError> {
        let account = self.account();
        let pin = if server.legacy.is_some() {
            let (host, port) = (server.host.clone(), server.port);
            self.store()
                .read(move |c| servers::pin(c, account, &host, port))
                .await?
        } else {
            None
        };
        Ok(Target {
            server: server.clone(),
            pin,
        })
    }

    /// Saves what the connection negotiated, for the diagnostics, and the key to remember.
    async fn note(&self, protocol: Protocol, server: &ServerConfig, report: Option<TlsReport>) {
        let Some(report) = report else { return };
        let account = self.account();
        let (host, port) = (server.host.clone(), server.port);
        let remember = server
            .legacy
            .as_ref()
            .is_some_and(|l| l.verify == CertCheck::Tofu);
        let saved = self
            .store()
            .write(move |tx| {
                servers::save_report(tx, account, protocol, &report)?;
                if remember {
                    servers::remember(tx, account, &host, port, &report)?;
                }
                Ok(())
            })
            .await;
        if let Err(e) = saved {
            tracing::warn!(account, error = %e, "cannot save the TLS report");
        }
    }

    async fn sign_in(&self) -> Result<Client, SyncError> {
        let server = &self.setup.imap;
        let mut client = Client::connect(&self.target(server).await?).await?;
        self.note(Protocol::Imap, server, client.report().cloned())
            .await;
        client
            .login(&server.username, &self.setup.imap_password, server.auth)
            .await?;
        self.shared
            .pushes
            .store(client.can("IDLE"), Ordering::Relaxed);
        Ok(client)
    }

    pub(super) async fn open_smtp(&self) -> Result<smtp::Client, SyncError> {
        let server = &self.setup.smtp;
        let mut client = smtp::Client::connect(&self.target(server).await?).await?;
        self.note(Protocol::Smtp, server, client.report().cloned())
            .await;
        client
            .login(&server.username, &self.setup.smtp_password, server.auth)
            .await?;
        Ok(client)
    }

    async fn lease<'a>(&self, slot: &'a Slot) -> Result<Lease<'a>, SyncError> {
        let mut held = slot.lock().await;
        let usable = match held.as_mut() {
            Some((client, _)) if client.is_broken() => false,
            Some((client, used)) if used.elapsed() > STALE => {
                *used = Instant::now();
                tokio::time::timeout(Duration::from_secs(10), client.command("NOOP"))
                    .await
                    .is_ok_and(|r| r.is_ok())
            }
            Some((_, used)) => {
                *used = Instant::now();
                true
            }
            None => false,
        };
        if !usable {
            *held = None;
            *held = Some((self.sign_in().await?, Instant::now()));
        }
        Ok(Lease(held))
    }

    /// The connection for what the user is waiting for.
    pub(super) async fn side(&self) -> Result<Lease<'_>, SyncError> {
        self.lease(&self.shared.side).await
    }

    /// Keeps the sync away while the server and the cache change together.
    pub(super) async fn hold(&self) -> MutexGuard<'_, ()> {
        self.shared.busy.lock().await
    }

    /// How long to wait before looking again.
    #[must_use]
    pub fn poll_every(&self, active: bool) -> Duration {
        if self.shared.pushes.load(Ordering::Relaxed) || !active {
            Duration::from_secs(60)
        } else {
            Duration::from_secs(20)
        }
    }

    /// Waits for the next look: until the server says something new about the inbox (`IDLE`),
    /// `wake`, or the end of `delay`.
    pub async fn wait(&self, delay: Duration, wake: &Notify) {
        let end = Instant::now() + delay;
        if self.shared.pushes.load(Ordering::Relaxed) {
            let started = Instant::now();
            match self.idle(end, wake).await {
                Ok(true) if started.elapsed() < Duration::from_secs(1) => {
                    // A server that always has something to say must not keep us running.
                    tokio::time::sleep(Duration::from_secs(1)).await;
                    return;
                }
                Ok(_) => return,
                Err(e) => tracing::debug!(account = self.account(), error = %e, "IDLE ended"),
            }
        }
        tokio::select! {
            () = wake.notified() => {}
            () = tokio::time::sleep_until(end) => {}
        }
    }

    async fn idle(&self, end: Instant, wake: &Notify) -> Result<bool, SyncError> {
        let account = self.account();
        let inbox = self
            .store()
            .read(move |c| cache::mail_folders(c, account))
            .await?
            .into_iter()
            .find(|f| f.role == "inbox");
        let Some(inbox) = inbox else { return Ok(false) };
        let mut imap = self.lease(&self.shared.main).await?;
        let now = imap.examine(&inbox.path).await?;
        // Something may have come since the last look.
        if now.exists != inbox.exists || now.uid_next > inbox.uid_next {
            return Ok(true);
        }
        Ok(imap.wait_for_news(end, wake).await?)
    }

    // -----------------------------------------------------------------------------------------
    // Sync

    /// One look at the server. Returns whether anything changed.
    pub async fn run_once(&self) -> Result<bool, SyncError> {
        let account = self.account();
        let _busy = self.hold().await;
        let mut imap = self.lease(&self.shared.main).await?;
        {
            let mut listed = self.shared.listed.lock().await;
            if listed.is_none_or(|at| at.elapsed() > LIST_EVERY) {
                self.refresh_folders(&mut imap).await?;
                *listed = Some(Instant::now());
            }
        }
        let mut scanned = self.shared.scanned.lock().await;
        let all = scanned.is_none_or(|at| at.elapsed() >= OTHERS_EVERY);
        let folders = self
            .store()
            .read(move |c| cache::mail_folders(c, account))
            .await?;
        let mut changed = false;
        for f in folders {
            if !all && !matches!(f.role.as_str(), "inbox" | "drafts" | "sent") {
                continue;
            }
            let path = f.path.clone();
            match self.sync_folder(&mut imap, f).await {
                Ok(c) => changed |= c,
                // One folder nobody can open must not stop the others.
                Err(SyncError::Imap(ImapError::Refused { command, text })) => {
                    tracing::warn!(account, folder = %path, %command, %text, "folder skipped");
                }
                Err(e) => return Err(e),
            }
        }
        if all {
            *scanned = Some(Instant::now());
            let gone = self
                .store()
                .write(move |tx| cache::purge_orphans(tx, account))
                .await?;
            changed |= !gone.is_empty();
            self.forget_drafts(gone).await?;
        }
        self.store()
            .write(move |tx| repo::set_account_status(tx, account, "ok", None))
            .await?;
        if changed {
            self.emit(SyncEvent::Changed { account });
        }
        Ok(changed)
    }

    async fn refresh_folders(&self, imap: &mut Client) -> Result<(), SyncError> {
        let account = self.account();
        let listed = imap.list().await?;
        let plan = folders::plan(&listed);
        self.store()
            .write(move |tx| cache::sync_folders(tx, account, &plan))
            .await?;
        Ok(())
    }

    /// Drafts deleted, or sent, from another device.
    async fn forget_drafts(&self, gone: Vec<String>) -> Result<(), SyncError> {
        if gone.is_empty() {
            return Ok(());
        }
        let account = self.account();
        let removed = self
            .store()
            .write(move |tx| {
                let mut removed = 0;
                for d in drafts::drafts_of_messages(tx, account, &gone)? {
                    // Unsaved text here wins: it is about to be uploaded.
                    if !ops::draft_upload_pending(tx, d.id)? {
                        drafts::delete_draft(tx, d.id)?;
                        removed += 1;
                    }
                }
                Ok(removed)
            })
            .await?;
        if removed > 0 {
            self.emit(SyncEvent::Drafts { account });
        }
        Ok(())
    }

    /// The numbers of a folder now. The inbox gets opened, as `IDLE` needs it anyway.
    async fn numbers(&self, imap: &mut Client, f: &MailFolder) -> Result<Status, SyncError> {
        if f.role == "inbox" {
            let m = imap.examine(&f.path).await?;
            if m.uid_next > 0 {
                return Ok(Status {
                    messages: m.exists,
                    unseen: 0,
                    uid_next: m.uid_next,
                    uid_validity: m.uid_validity,
                    highest_modseq: m.highest_modseq,
                });
            }
        }
        Ok(imap.status(&f.path).await?)
    }

    /// Brings one folder up to date. The caller [`hold`](Self::hold)s the cache.
    pub(super) async fn sync_folder(
        &self,
        imap: &mut Client,
        mut f: MailFolder,
    ) -> Result<bool, SyncError> {
        let now = self.numbers(imap, &f).await?;
        if f.uid_validity != Some(now.uid_validity) {
            // Never seen, or renumbered: from here on by looking, all the rest by the history.
            f.uid_validity = Some(now.uid_validity);
            f.uid_next = now.uid_next;
            f.modseq = now.highest_modseq;
            f.exists = now.messages;
            f.checked_at = repo::now_ms();
            let below = if now.messages == 0 { 0 } else { now.uid_next };
            self.store()
                .write(move |tx| {
                    cache::forget_folder(tx, f.id)?;
                    cache::save_folder(tx, &f)?;
                    cache::save_history(tx, f.id, Some(below), Some(below))
                })
                .await?;
            return Ok(true);
        }
        let inbox = f.role == "inbox";
        let new = now.uid_next > f.uid_next;
        let counted = now.messages != f.exists;
        let due = repo::now_ms() - f.checked_at > FULL_CHECK;
        let follows = now.highest_modseq > 0 && f.modseq > 0;
        let flags = if follows {
            now.highest_modseq != f.modseq
        } else {
            inbox || new || counted || due
        };
        if !new && !counted && !flags {
            return Ok(false);
        }
        imap.view(&f.path).await?;
        let id = f.id;
        let known = self.store().read(move |c| cache::copies_in(c, id)).await?;
        // Below this, nothing is known yet: it is up to the history.
        let bottom = f.headers_below.unwrap_or(u32::MAX).max(1);
        let mut diff = Changes::default();
        if flags && bottom < f.uid_next {
            let low = if follows || due {
                bottom
            } else {
                known.keys().rev().nth(WINDOW).copied().unwrap_or(bottom)
            };
            if due {
                f.checked_at = repo::now_ms();
            }
            let since = follows.then_some(f.modseq);
            let found = imap.fetch_flags(low, since).await?;
            diff.compare(&known, &found, f.uid_next);
            if !follows {
                let seen: BTreeSet<u32> = found.iter().map(|x| x.uid).collect();
                diff.gone.extend(
                    known
                        .range(low..)
                        .map(|(u, _)| *u)
                        .filter(|u| !seen.contains(u)),
                );
            }
        }
        if new {
            let from = f.uid_next;
            let found = imap.uid_search(&format!("UID {from}:*")).await?;
            // `n:*` always includes the last message, even below `n`.
            diff.missing
                .extend(found.into_iter().filter(|u| *u >= from));
        }
        let arrived = diff.missing.range(f.uid_next..).count();
        let expected = i64::from(f.exists) + i64::try_from(arrived).unwrap_or(0)
            - i64::try_from(diff.gone.len()).unwrap_or(0);
        if i64::from(now.messages) != expected && !known.is_empty() {
            let left: BTreeSet<u32> = imap
                .uid_search(&format!("UID {bottom}:*"))
                .await?
                .into_iter()
                .collect();
            diff.gone.extend(known.keys().filter(|u| !left.contains(u)));
        }
        let changed = self.take(imap, &f, diff).await?;
        f.uid_next = now.uid_next;
        f.modseq = now.highest_modseq;
        f.exists = now.messages;
        self.store()
            .write(move |tx| cache::save_folder(tx, &f))
            .await?;
        Ok(changed)
    }

    /// Brings the changes of the open folder into the cache.
    async fn take(
        &self,
        imap: &mut Client,
        f: &MailFolder,
        changes: Changes,
    ) -> Result<bool, SyncError> {
        let (account, id) = (self.account(), f.id);
        let Changes {
            gone,
            hidden,
            reflagged,
            missing,
        } = changes;
        let gone: Vec<u32> = gone.union(&hidden).copied().collect();
        if gone.is_empty() && reflagged.is_empty() && missing.is_empty() {
            return Ok(false);
        }
        if !gone.is_empty() || !reflagged.is_empty() {
            self.store()
                .write(move |tx| {
                    let mut messages = cache::remove_copies(tx, id, &gone)?;
                    for (uid, message, flags) in reflagged {
                        cache::put_copy(tx, id, uid, message, flags)?;
                        messages.insert(message);
                    }
                    cache::relabel(tx, account, &messages)
                })
                .await?;
        }
        let missing: Vec<u32> = missing.into_iter().rev().collect();
        for chunk in missing.chunks(CHUNK) {
            self.download(imap, f, chunk).await?;
        }
        Ok(true)
    }

    /// Downloads headers and previews of some messages of the open folder.
    async fn download(
        &self,
        imap: &mut Client,
        folder: &MailFolder,
        uids: &[u32],
    ) -> Result<(), SyncError> {
        let account = self.account();
        let items = format!(
            "UID FLAGS INTERNALDATE RFC822.SIZE BODYSTRUCTURE BODY.PEEK[HEADER.FIELDS ({})]",
            headers::WANTED.join(" ")
        );
        let mut found: BTreeMap<u32, (Flags, crate::gmail::api::Message)> = BTreeMap::new();
        for f in imap.uid_fetch(uids, &items).await? {
            let (flags, deleted) = flags_of(&f);
            if deleted {
                continue;
            }
            let block = headers::split(f.header_fields().unwrap_or_default());
            let fallback = format!(
                "{:?} {:?}",
                f.get("INTERNALDATE").and_then(Value::text),
                f.get("RFC822.SIZE").and_then(Value::number)
            );
            let key = message_key(&block, &fallback);
            let mut labels = vec![folder.remote_id.clone()];
            if !flags.seen && !matches!(folder.role.as_str(), "sent" | "drafts") {
                labels.push("UNREAD".into());
            }
            if flags.flagged {
                labels.push("STARRED".into());
            }
            if let Some(m) = message(&f, key, None, labels) {
                found.insert(f.uid, (flags, m));
            }
        }
        let ids: Vec<String> = found.values().map(|(_, m)| m.id.clone()).collect();
        let cached = self
            .store()
            .read(move |c| repo::cached_ids(c, account, &ids))
            .await?;
        let fresh: Vec<_> = found
            .iter()
            .filter(|(_, (_, m))| !cached.contains(&m.id))
            .map(|(uid, (_, m))| (*uid, m.clone()))
            .collect();
        let mut previews = previews(imap, &fresh).await?;
        let prepared: Vec<(u32, Flags, Prepared)> = found
            .into_iter()
            .filter_map(|(uid, (flags, m))| {
                let mut p = prepare(&m)?;
                p.record.snippet = previews.remove(&uid).unwrap_or_default();
                Some((uid, flags, p))
            })
            .collect();
        let folder_id = folder.id;
        let sent = folder.role == "sent";
        let email = self.setup.account_email.clone();
        self.store()
            .write(move |tx| {
                let folders = repo::folder_ids(tx, account)?;
                let mut messages = BTreeSet::new();
                let mut arrived = Vec::new();
                for (uid, flags, mut p) in prepared {
                    let sender = p
                        .record
                        .from
                        .as_ref()
                        .map(|a| a.email.clone())
                        .unwrap_or_default();
                    let facts = repo::sender_facts(tx, &sender, p.record.list_id.as_deref())?;
                    let replies_to_me = match &p.record.in_reply_to {
                        Some(id) => repo::is_my_message(tx, account, id)?,
                        None => false,
                    };
                    p.classify(&email, &facts, replies_to_me);
                    let news = p.arrived();
                    let r = p.record;
                    let recipients: Vec<_> =
                        r.to.iter().chain(&r.cc).chain(&r.bcc).cloned().collect();
                    let (from, at) = (r.from.clone(), r.received_at);
                    let (message, new) =
                        cache::store_copy(tx, account, folder_id, uid, flags, r, &folders)?;
                    messages.insert(message);
                    if !new {
                        continue;
                    }
                    arrived.push(news);
                    if sent {
                        repo::note_sent_to(tx, &recipients, at)?;
                    } else if let Some(from) = from {
                        repo::note_received_from(tx, &from, at)?;
                    }
                }
                cache::relabel(tx, account, &messages)?;
                lessons::settle(tx, account, &arrived)
            })
            .await?;
        Ok(())
    }

    // -----------------------------------------------------------------------------------------
    // History

    /// Downloads what is still missing of the account's history, newest messages first. Returns
    /// at once when everything is here; after an error it resumes where it stopped.
    pub async fn backfill(&self) -> Result<(), SyncError> {
        let account = self.account();
        let left = |f: &MailFolder| f.headers_below != Some(0) || f.bodies_below != Some(0);
        let folders = self
            .store()
            .read(move |c| cache::mail_folders(c, account))
            .await?;
        if !folders.iter().any(left) {
            return Ok(());
        }
        let mut imap = self.sign_in().await?;
        let result = self.history(&mut imap, folders).await;
        if result.is_ok() {
            imap.logout().await;
        }
        self.emit(SyncEvent::Idle { account });
        result
    }

    async fn history(
        &self,
        imap: &mut Client,
        mut folders: Vec<MailFolder>,
    ) -> Result<(), SyncError> {
        let account = self.account();
        let total: u64 = folders.iter().map(|f| u64::from(f.exists)).sum();
        for stage in [Stage::Headers, Stage::Bodies] {
            let bodies = stage == Stage::Bodies;
            let mut done = 0;
            // The latest messages of every folder come first, then the rest, folder by folder.
            for first in [true, false] {
                for f in &mut folders {
                    let below = if bodies {
                        f.bodies_below
                    } else {
                        f.headers_below
                    };
                    let below = below.unwrap_or(u32::MAX);
                    if below == 0 {
                        if !first {
                            done += u64::from(f.exists);
                        }
                        continue;
                    }
                    let opened = match imap.examine(&f.path).await {
                        Ok(m) => m,
                        Err(ImapError::Refused { text, .. }) => {
                            tracing::warn!(account, folder = %f.path, %text, "folder skipped");
                            continue;
                        }
                        Err(e) => return Err(e.into()),
                    };
                    if Some(opened.uid_validity) != f.uid_validity {
                        // The next look starts the folder over, and the history with it.
                        return Ok(());
                    }
                    let mut uids = if below > 1 {
                        imap.uid_search(&format!("UID 1:{}", below - 1)).await?
                    } else {
                        Vec::new()
                    };
                    uids.retain(|u| *u < below);
                    uids.sort_unstable_by(|a, b| b.cmp(a));
                    if !first {
                        done += u64::from(f.exists).saturating_sub(uids.len() as u64);
                    }
                    let size = match (bodies, first) {
                        (true, _) => BODY_CHUNK,
                        (false, true) => FIRST_CHUNK,
                        (false, false) => CHUNK,
                    };
                    let mut chunks = uids.chunks(size).peekable();
                    while let Some(chunk) = chunks.next() {
                        self.emit(SyncEvent::Progress {
                            account,
                            stage,
                            done,
                            total,
                        });
                        if bodies {
                            self.texts(imap, f, chunk).await?;
                        } else {
                            let _busy = self.hold().await;
                            self.download(imap, f, chunk).await?;
                        }
                        let at = if chunks.peek().is_some() {
                            chunk.last().copied().unwrap_or(0)
                        } else {
                            0
                        };
                        self.reached(f, bodies, at).await?;
                        if !bodies {
                            self.emit(SyncEvent::Changed { account });
                        }
                        if first {
                            break;
                        }
                        done += chunk.len() as u64;
                    }
                    if uids.is_empty() {
                        self.reached(f, bodies, 0).await?;
                    }
                }
            }
        }
        tracing::info!(account, "whole mailbox downloaded");
        Ok(())
    }

    async fn reached(&self, f: &mut MailFolder, bodies: bool, below: u32) -> Result<(), SyncError> {
        if bodies {
            f.bodies_below = Some(below);
        } else {
            f.headers_below = Some(below);
        }
        let (id, headers_below, bodies_below) = (f.id, f.headers_below, f.bodies_below);
        self.store()
            .write(move |tx| cache::save_history(tx, id, headers_below, bodies_below))
            .await?;
        Ok(())
    }

    /// Downloads the texts still missing among some messages of the open folder.
    async fn texts(
        &self,
        imap: &mut Client,
        folder: &MailFolder,
        uids: &[u32],
    ) -> Result<(), SyncError> {
        let (id, wanted) = (folder.id, uids.to_vec());
        let todo = self
            .store()
            .read(move |c| cache::without_body(c, id, &wanted))
            .await?;
        let bodies = content::bodies(imap, &todo, content::MAX_BODY).await?;
        content::store_bodies(self.store(), bodies).await
    }

    // -----------------------------------------------------------------------------------------
    // Texts and attachments

    /// Opens a folder that has the message. Returns its UID there.
    async fn locate(&self, imap: &mut Client, message: i64) -> Result<u32, SyncError> {
        let found = self
            .store()
            .read(move |c| {
                let Some((account, remote)) = repo::message_remote(c, message)? else {
                    return Ok(Vec::new());
                };
                cache::copies_of(c, account, &remote)
            })
            .await?;
        let copy = found
            .first()
            .ok_or_else(|| SyncError::Other("il messaggio non è più sul server".into()))?;
        imap.view(&copy.path).await?;
        Ok(copy.uid)
    }

    /// Downloads, sanitizes and stores the text of a cached message.
    pub async fn load_body(&self, message: i64) -> Result<(), SyncError> {
        let mut imap = self.side().await?;
        let uid = self.locate(&mut imap, message).await?;
        let todo = BTreeMap::from([(uid, message)]);
        let bodies = content::bodies(&mut imap, &todo, i64::MAX).await?;
        if bodies.is_empty() {
            self.store()
                .write(move |tx| repo::set_body_state(tx, message, "error"))
                .await?;
            return Err(SyncError::Other("il messaggio non è più sul server".into()));
        }
        content::store_bodies(self.store(), bodies).await
    }

    /// The bytes of an attachment.
    pub async fn attachment_bytes(
        &self,
        message: i64,
        part_id: &str,
    ) -> Result<Vec<u8>, SyncError> {
        let mut imap = self.side().await?;
        let uid = self.locate(&mut imap, message).await?;
        let section = content::section(part_id);
        let items = format!("UID BODYSTRUCTURE BODY.PEEK[{section}]");
        let fetched = imap.uid_fetch(&[uid], &items).await?;
        let missing = || SyncError::Other("attachment part not found".into());
        let f = fetched.first().ok_or_else(missing)?;
        let bytes = f.section(&section).ok_or_else(missing)?;
        let encoding = f
            .get("BODYSTRUCTURE")
            .and_then(Value::list)
            .map(content::structure)
            .and_then(|p| {
                p.walk()
                    .into_iter()
                    .find(|p| p.part_id.as_deref() == Some(part_id))
                    .and_then(|p| p.header("Content-Transfer-Encoding").map(str::to_owned))
            })
            .unwrap_or_default();
        Ok(content::decode_bytes(&encoding, bytes))
    }

    /// The whole message as it was sent.
    pub(super) async fn raw_message(&self, message: i64) -> Result<Vec<u8>, SyncError> {
        let mut imap = self.side().await?;
        let uid = self.locate(&mut imap, message).await?;
        let fetched = imap.uid_fetch(&[uid], "UID BODY.PEEK[]").await?;
        fetched
            .first()
            .and_then(|f| f.section(""))
            .map(<[u8]>::to_vec)
            .ok_or_else(|| SyncError::Other("il messaggio non è più sul server".into()))
    }

    /// Downloads the texts of the most recent messages, so they open instantly.
    pub async fn prefetch_bodies(&self, limit: u32) -> Result<(), SyncError> {
        let account = self.account();
        let todo = self
            .store()
            .read(move |c| repo::messages_without_body(c, account, limit))
            .await?;
        for (message, _) in todo {
            match self.load_body(message).await {
                Err(e) if e.is_transient() || e.needs_reconnect() => return Err(e),
                Err(e) => tracing::debug!(message, error = %e, "body prefetch failed"),
                Ok(()) => {}
            }
        }
        Ok(())
    }
}
