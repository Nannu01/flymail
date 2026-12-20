//! Gmail synchronization (`docs/ARCHITECTURE.md` §4.5): labels with server counts, an initial
//! sync of the last N days, incremental updates from `history.list`, bodies on demand.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use flymail_store::mail::{self as repo, BodyRecord, LabelRecord};
use flymail_store::{Store, StoreError};
use futures_util::{StreamExt, TryStreamExt, stream};

use super::api::{GmailClient, GmailError, Label, Message, Part, decode_base64url};
use super::convert::{ALL_MAIL, Prepared, prepare};
use crate::sanitize;

/// Parallel `messages.get` calls (Gmail allows ~50 per second per user).
const CONCURRENCY: usize = 8;
/// Messages written per transaction; the list updates after each batch.
const BATCH: usize = 100;
const SCOPE: &str = "gmail";

#[derive(Debug, thiserror::Error)]
pub enum SyncError {
    #[error(transparent)]
    Gmail(#[from] GmailError),
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error("{0}")]
    Other(String),
}

impl SyncError {
    #[must_use]
    pub fn needs_reconnect(&self) -> bool {
        matches!(
            self,
            Self::Gmail(GmailError::Auth(
                flymail_auth::google::AuthError::InvalidGrant
                    | flymail_auth::google::AuthError::InvalidClient
            ))
        )
    }

    #[must_use]
    pub fn is_transient(&self) -> bool {
        match self {
            Self::Gmail(e) => e.is_transient(),
            _ => false,
        }
    }
}

/// What the sync tells the app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SyncEvent {
    /// Initial sync or resync progress.
    Progress { account: i64, done: u64, total: u64 },
    /// Cached mail changed: lists should reload.
    Changed { account: i64 },
}

pub type EventSink = Arc<dyn Fn(SyncEvent) + Send + Sync>;

#[derive(Clone)]
pub struct GmailSync {
    pub store: Store,
    pub client: GmailClient,
    pub account: i64,
    pub account_email: String,
    pub window_days: i64,
    pub events: EventSink,
}

impl std::fmt::Debug for GmailSync {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GmailSync")
            .field("account", &self.account)
            .finish_non_exhaustive()
    }
}

/// Folder role and Italian name of Gmail's system labels.
fn system_label(id: &str) -> Option<(&'static str, &'static str, bool)> {
    Some(match id {
        "INBOX" => ("inbox", "Posta in arrivo", false),
        "STARRED" => ("starred", "Speciali", false),
        "IMPORTANT" => ("important", "Importanti", true),
        "SENT" => ("sent", "Inviati", false),
        "DRAFT" => ("drafts", "Bozze", false),
        "TRASH" => ("trash", "Cestino", false),
        "SPAM" => ("spam", "Spam", false),
        "CATEGORY_PERSONAL" => ("custom", "Principale", true),
        "CATEGORY_SOCIAL" => ("custom", "Social", true),
        "CATEGORY_PROMOTIONS" => ("custom", "Promozioni", true),
        "CATEGORY_UPDATES" => ("custom", "Aggiornamenti", true),
        "CATEGORY_FORUMS" => ("custom", "Forum", true),
        "CHAT" => ("custom", "Chat", true),
        _ => return None,
    })
}

impl GmailSync {
    fn emit(&self, event: SyncEvent) {
        (self.events)(event);
    }

    /// One sync step: the initial sync if it never completed, an incremental one otherwise.
    /// Returns whether anything changed.
    pub async fn run_once(&self) -> Result<bool, SyncError> {
        let account = self.account;
        let history = self
            .store
            .read(move |c| repo::sync_state_get(c, account, SCOPE, "history_id"))
            .await?;
        match history {
            None => {
                self.initial(false).await?;
                Ok(true)
            }
            Some(start) => match self.incremental(&start).await {
                Err(SyncError::Gmail(GmailError::HistoryExpired)) => {
                    tracing::info!(account, "history id expired: full resync");
                    self.initial(true).await?;
                    Ok(true)
                }
                other => other,
            },
        }
    }

    /// Labels with their counts. Hidden ones (categories, chat) are kept for filtering but
    /// not shown in the sidebar.
    pub async fn refresh_labels(&self) -> Result<(), SyncError> {
        let labels = self.client.labels().await?;
        let client = self.client.clone();
        let detailed: Vec<Label> = stream::iter(labels.into_iter().filter(|l| l.id != "UNREAD"))
            .map(|l| {
                let client = client.clone();
                async move {
                    let hidden = system_label(&l.id).is_some_and(|s| s.2)
                        || l.label_list_visibility.as_deref() == Some("labelHide");
                    if hidden {
                        return Ok::<_, GmailError>(l);
                    }
                    match client.label(&l.id).await {
                        Ok(mut full) => {
                            full.color = full.color.or(l.color);
                            full.label_list_visibility =
                                full.label_list_visibility.or(l.label_list_visibility);
                            Ok(full)
                        }
                        Err(GmailError::NotFound) => Ok(l),
                        Err(e) => Err(e),
                    }
                }
            })
            .buffer_unordered(CONCURRENCY)
            .try_collect()
            .await?;
        let profile_total = self.client.profile().await?.threads_total.unwrap_or(0);
        let mut records: Vec<LabelRecord> = detailed
            .into_iter()
            .map(|l| {
                let system = system_label(&l.id);
                LabelRecord {
                    remote_id: l.id.clone(),
                    name: system.map_or_else(|| l.name.clone(), |s| s.1.to_owned()),
                    role: Some(system.map_or("custom", |s| s.0).to_owned()),
                    color: l.color.and_then(|c| c.background_color),
                    hidden: system.is_some_and(|s| s.2)
                        || l.label_list_visibility.as_deref() == Some("labelHide"),
                    total: l.threads_total.unwrap_or(0),
                    unread: l.threads_unread.unwrap_or(0),
                }
            })
            .collect();
        records.push(LabelRecord {
            remote_id: ALL_MAIL.into(),
            name: "Tutti i messaggi".into(),
            role: Some("all".into()),
            color: None,
            hidden: false,
            total: profile_total,
            unread: 0,
        });
        let account = self.account;
        self.store
            .write(move |tx| repo::sync_labels(tx, account, &records).map(|_| ()))
            .await?;
        Ok(())
    }

    fn window_start_ms(&self) -> i64 {
        repo::now_ms() - self.window_days * 24 * 3600 * 1000
    }

    /// Lists the window and downloads what is missing. With `resync`, cached messages of the
    /// window that are no longer on the server are removed.
    async fn initial(&self, resync: bool) -> Result<(), SyncError> {
        let account = self.account;
        // Taken before listing: changes made during the sync are replayed by the next
        // incremental step.
        let profile = self.client.profile().await?;
        self.refresh_labels().await?;
        let mut ids: Vec<String> = Vec::new();
        let mut page: Option<String> = None;
        let query = format!("newer_than:{}d", self.window_days);
        loop {
            let list = self
                .client
                .list_messages(&query, page.as_deref(), true)
                .await?;
            ids.extend(list.messages.unwrap_or_default().into_iter().map(|m| m.id));
            match list.next_page_token {
                Some(token) => page = Some(token),
                None => break,
            }
        }
        let cached = {
            let since = self.window_start_ms();
            self.store
                .read(move |c| repo::message_remote_ids_since(c, account, since))
                .await?
        };
        if resync {
            let listed: BTreeSet<&String> = ids.iter().collect();
            let gone: Vec<String> = cached
                .iter()
                .filter(|id| !listed.contains(id))
                .cloned()
                .collect();
            if !gone.is_empty() {
                self.store
                    .write(move |tx| {
                        let mut threads = BTreeSet::new();
                        for id in &gone {
                            threads.extend(repo::delete_message(tx, account, id)?);
                        }
                        repo::refresh_threads(tx, &threads)
                    })
                    .await?;
            }
        }
        // Already cached messages only need their labels, which a resync refreshes through
        // the full download anyway; a first sync skips them.
        let todo: Vec<String> = if resync {
            ids
        } else {
            ids.into_iter().filter(|id| !cached.contains(id)).collect()
        };
        self.download(todo).await?;
        let history = profile.history_id;
        self.store
            .write(move |tx| {
                repo::sync_state_set(tx, account, SCOPE, "history_id", &history)?;
                repo::sync_state_set(tx, account, SCOPE, "initial_done", "true")?;
                repo::set_account_status(tx, account, "ok", None)
            })
            .await?;
        self.emit(SyncEvent::Changed { account });
        Ok(())
    }

    /// Downloads the metadata of `ids` and stores it in batches, reporting progress.
    async fn download(&self, ids: Vec<String>) -> Result<(), SyncError> {
        let total = ids.len() as u64;
        let account = self.account;
        self.emit(SyncEvent::Progress {
            account,
            done: 0,
            total,
        });
        let mut done = 0u64;
        for chunk in ids.chunks(BATCH) {
            let client = self.client.clone();
            let messages: Vec<Option<Message>> = stream::iter(chunk.iter().cloned())
                .map(|id| {
                    let client = client.clone();
                    async move {
                        match client.message_metadata(&id).await {
                            Ok(m) => Ok(Some(m)),
                            // Deleted between listing and download.
                            Err(GmailError::NotFound) => Ok(None),
                            Err(e) => Err(e),
                        }
                    }
                })
                .buffer_unordered(CONCURRENCY)
                .try_collect()
                .await?;
            let prepared: Vec<Prepared> = messages.iter().flatten().filter_map(prepare).collect();
            self.write_batch(prepared).await?;
            done += chunk.len() as u64;
            self.emit(SyncEvent::Progress {
                account,
                done,
                total,
            });
            self.emit(SyncEvent::Changed { account });
        }
        Ok(())
    }

    /// Classifies and stores prepared messages in one transaction.
    async fn write_batch(&self, prepared: Vec<Prepared>) -> Result<(), SyncError> {
        if prepared.is_empty() {
            return Ok(());
        }
        let account = self.account;
        let account_email = self.account_email.clone();
        self.store
            .write(move |tx| {
                let folders = repo::folder_ids(tx, account)?;
                let mut threads = BTreeSet::new();
                for mut p in prepared {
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
                    p.classify(&account_email, &facts, replies_to_me);
                    let r = &p.record;
                    let up = repo::upsert_message(tx, account, r, &folders)?;
                    if up.inserted {
                        if r.labels.iter().any(|l| l == "SENT") {
                            let recipients: Vec<_> =
                                r.to.iter().chain(&r.cc).chain(&r.bcc).cloned().collect();
                            repo::note_sent_to(tx, &recipients, r.received_at)?;
                        } else if let Some(from) = &r.from {
                            repo::note_received_from(tx, from, r.received_at)?;
                        }
                    }
                    threads.insert(up.thread);
                }
                repo::refresh_threads(tx, &threads)
            })
            .await?;
        Ok(())
    }

    /// Applies the changes since `start`. Returns whether anything changed.
    async fn incremental(&self, start: &str) -> Result<bool, SyncError> {
        let account = self.account;
        let mut added: BTreeSet<String> = BTreeSet::new();
        let mut deleted: BTreeSet<String> = BTreeSet::new();
        // Latest known label set per message, from label events.
        let mut relabeled: BTreeMap<String, Vec<String>> = BTreeMap::new();
        let mut page: Option<String> = None;
        let latest;
        loop {
            let h = self.client.history(start, page.as_deref()).await?;
            for record in h.history.unwrap_or_default() {
                for m in record.messages_added.unwrap_or_default() {
                    deleted.remove(&m.message.id);
                    added.insert(m.message.id);
                }
                for m in record.messages_deleted.unwrap_or_default() {
                    added.remove(&m.message.id);
                    relabeled.remove(&m.message.id);
                    deleted.insert(m.message.id);
                }
                for change in record
                    .labels_added
                    .unwrap_or_default()
                    .into_iter()
                    .chain(record.labels_removed.unwrap_or_default())
                {
                    if let Some(labels) = change.message.label_ids {
                        relabeled.insert(change.message.id, labels);
                    }
                }
            }
            if let Some(token) = h.next_page_token {
                page = Some(token);
            } else {
                latest = h.history_id;
                break;
            }
        }
        let changed = !added.is_empty() || !deleted.is_empty() || !relabeled.is_empty();
        if !deleted.is_empty() || !relabeled.is_empty() {
            let deleted: Vec<String> = deleted.into_iter().collect();
            let relabeled: Vec<(String, Vec<String>)> = relabeled
                .into_iter()
                .filter(|(id, _)| !added.contains(id))
                .collect();
            let missing: Vec<String> = self
                .store
                .write(move |tx| {
                    let folders = repo::folder_ids(tx, account)?;
                    let mut threads = BTreeSet::new();
                    let mut missing = Vec::new();
                    for id in &deleted {
                        threads.extend(repo::delete_message(tx, account, id)?);
                    }
                    for (id, labels) in &relabeled {
                        let has = |l: &str| labels.iter().any(|x| x == l);
                        let mut folder_labels: Vec<String> =
                            labels.iter().filter(|l| *l != "UNREAD").cloned().collect();
                        if !has("TRASH") && !has("SPAM") {
                            folder_labels.push(ALL_MAIL.to_owned());
                        }
                        match repo::set_message_labels(
                            tx,
                            account,
                            id,
                            &folder_labels,
                            !has("UNREAD"),
                            has("STARRED"),
                            &folders,
                        )? {
                            Some(thread) => {
                                threads.insert(thread);
                            }
                            // Not cached (outside the window): download it.
                            None => missing.push(id.clone()),
                        }
                    }
                    repo::refresh_threads(tx, &threads)?;
                    Ok(missing)
                })
                .await?;
            added.extend(missing);
        }
        if !added.is_empty() {
            self.download(added.into_iter().collect()).await?;
        }
        if changed {
            self.refresh_labels().await?;
        }
        self.store
            .write(move |tx| {
                repo::sync_state_set(tx, account, SCOPE, "history_id", &latest)?;
                repo::set_account_status(tx, account, "ok", None)
            })
            .await?;
        if changed {
            self.emit(SyncEvent::Changed { account });
        }
        Ok(changed)
    }

    /// Downloads, sanitizes and stores the body of a cached message.
    pub async fn load_body(&self, message: i64) -> Result<(), SyncError> {
        let Some((_, remote)) = self
            .store
            .read(move |c| repo::message_remote(c, message))
            .await?
        else {
            return Err(SyncError::Other("message not found".into()));
        };
        let full = match self.client.message_full(&remote).await {
            Ok(m) => m,
            Err(e) => {
                let _ = self
                    .store
                    .write(move |tx| repo::set_body_state(tx, message, "error"))
                    .await;
                return Err(e.into());
            }
        };
        let payload = full.payload.unwrap_or_default();
        let html = self.part_text(&remote, &payload, "text/html").await?;
        let plain = self.part_text(&remote, &payload, "text/plain").await?;
        let body = build_body(message, html.as_deref(), plain.as_deref());
        self.store
            .write(move |tx| repo::save_body(tx, message, &body))
            .await?;
        Ok(())
    }

    /// The decoded text of the first body part of type `mime` (not an attachment).
    async fn part_text(
        &self,
        remote: &str,
        payload: &Part,
        mime: &str,
    ) -> Result<Option<String>, SyncError> {
        let Some(part) = payload.walk().into_iter().find(|p| {
            p.mime() == mime
                && p.filename.as_deref().unwrap_or_default().is_empty()
                && !p
                    .header("Content-Disposition")
                    .unwrap_or_default()
                    .to_lowercase()
                    .starts_with("attachment")
        }) else {
            return Ok(None);
        };
        let body = part.body.clone().unwrap_or_default();
        let bytes = match (body.data, body.attachment_id) {
            (Some(data), _) => decode_base64url(&data)?,
            // Large bodies are stored like attachments.
            (None, Some(id)) => self.client.attachment(remote, &id).await?,
            (None, None) => return Ok(None),
        };
        let content_type = part
            .header("Content-Type")
            .map_or_else(|| mime.to_owned(), str::to_owned);
        Ok(Some(decode_charset(
            &content_type,
            &bytes,
            mime == "text/html",
        )))
    }

    /// The bytes of an attachment (from Gmail; the app caches them).
    pub async fn attachment_bytes(
        &self,
        message: i64,
        part_id: &str,
        remote_attachment: Option<&str>,
    ) -> Result<Vec<u8>, SyncError> {
        let Some((_, remote)) = self
            .store
            .read(move |c| repo::message_remote(c, message))
            .await?
        else {
            return Err(SyncError::Other("message not found".into()));
        };
        if let Some(id) = remote_attachment {
            return Ok(self.client.attachment(&remote, id).await?);
        }
        // Small parts come inline in the full message.
        let full = self.client.message_full(&remote).await?;
        let payload = full.payload.unwrap_or_default();
        let part = payload
            .walk()
            .into_iter()
            .find(|p| p.part_id.as_deref() == Some(part_id))
            .ok_or_else(|| SyncError::Other("attachment part not found".into()))?;
        let body = part.body.clone().unwrap_or_default();
        match (body.data, body.attachment_id) {
            (Some(data), _) => Ok(decode_base64url(&data)?),
            (None, Some(id)) => Ok(self.client.attachment(&remote, &id).await?),
            (None, None) => Ok(Vec::new()),
        }
    }

    /// Downloads the bodies of the most recent messages, so they open instantly.
    pub async fn prefetch_bodies(&self, limit: u32) -> Result<(), SyncError> {
        let account = self.account;
        let todo = self
            .store
            .read(move |c| repo::messages_without_body(c, account, limit))
            .await?;
        stream::iter(todo)
            .map(|(id, _)| async move {
                if let Err(e) = self.load_body(id).await {
                    tracing::debug!(message = id, error = %e, "body prefetch failed");
                }
            })
            .buffer_unordered(4)
            .collect::<Vec<()>>()
            .await;
        Ok(())
    }
}

/// Decodes a body part in its declared charset (latin-1, windows-1252, ISO-2022-JP…) by letting
/// `mail-parser` read it as a one-part message.
fn decode_charset(content_type: &str, bytes: &[u8], html: bool) -> String {
    let mut raw =
        format!("Content-Type: {content_type}\r\nContent-Transfer-Encoding: 8bit\r\n\r\n")
            .into_bytes();
    raw.extend_from_slice(bytes);
    let parsed = mail_parser::MessageParser::default().parse(&raw);
    let text = parsed.as_ref().and_then(|m| {
        if html {
            m.body_html(0).map(std::borrow::Cow::into_owned)
        } else {
            m.body_text(0).map(std::borrow::Cow::into_owned)
        }
    });
    text.unwrap_or_else(|| String::from_utf8_lossy(bytes).into_owned())
}

/// Sanitized HTML and plain text for the store. Without a text part, the text (for search and
/// agents) comes from the HTML.
#[must_use]
pub fn build_body(message: i64, html: Option<&str>, plain: Option<&str>) -> BodyRecord {
    let (html_safe, remote_images, trackers) = match (html, plain) {
        (Some(html), _) => {
            let clean = sanitize::clean_html(html, message);
            (clean.html, clean.remote_images, clean.trackers_blocked)
        }
        (None, Some(text)) => (sanitize::text_to_html(text), Vec::new(), 0),
        (None, None) => (String::new(), Vec::new(), 0),
    };
    let text_plain = plain.map(str::to_owned).or_else(|| {
        html.map(|h| {
            let mut raw = b"Content-Type: text/html; charset=utf-8\r\n\r\n".to_vec();
            raw.extend_from_slice(h.as_bytes());
            mail_parser::MessageParser::default()
                .parse(&raw)
                .and_then(|m| m.body_text(0).map(std::borrow::Cow::into_owned))
                .unwrap_or_default()
        })
    });
    BodyRecord {
        text_plain,
        html_safe: Some(html_safe),
        remote_images,
        trackers_blocked: trackers,
        sanitizer_version: sanitize::SANITIZER_VERSION,
    }
}
