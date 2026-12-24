//! Gmail synchronization (`docs/ARCHITECTURE.md` §4.5): labels with server counts, incremental
//! updates from `history.list`, bodies on demand. The mail that was already there when the
//! account was added comes from the backfill (`bulk.rs`).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use flymail_store::mail::{self as repo, BodyRecord, LabelRecord};
use flymail_store::ops;
use flymail_store::{Store, StoreError};
use futures_util::{StreamExt, TryStreamExt, stream};
use serde::{Deserialize, Serialize};

use super::api::{GmailClient, GmailError, Label, Message, Part, decode_base64url};
use super::convert::{ALL_MAIL, Prepared, prepare};
use crate::imap::{ImapError, Target};
use crate::sanitize;

/// Parallel requests; Gmail also limits how many run at the same time.
const CONCURRENCY: usize = 6;
/// Messages written per transaction, so that other writes never wait long.
const BATCH: usize = 50;
pub(super) const SCOPE: &str = "gmail";

#[derive(Debug, thiserror::Error)]
pub enum SyncError {
    #[error(transparent)]
    Gmail(#[from] GmailError),
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error(transparent)]
    Imap(#[from] ImapError),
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
            Self::Imap(_) => true,
            _ => false,
        }
    }
}

/// How far the backfill is.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Stage {
    #[default]
    Headers,
    Bodies,
    Done,
}

/// What the sync tells the app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SyncEvent {
    /// The backfill goes on.
    Progress {
        account: i64,
        stage: Stage,
        done: u64,
        total: u64,
    },
    /// The backfill stopped: finished, or interrupted by an error.
    Idle { account: i64 },
    /// Cached mail changed: lists should reload.
    Changed { account: i64 },
    /// Drafts changed (sent, saved on Gmail, edited on another device).
    Drafts { account: i64 },
    /// A message left.
    Sent { account: i64, draft: i64 },
    /// The server refused a change for good: it was undone here. `draft` is the message that
    /// could not be sent, if it was one.
    Refused {
        account: i64,
        draft: Option<i64>,
        detail: String,
    },
}

pub type EventSink = Arc<dyn Fn(SyncEvent) + Send + Sync>;

#[derive(Clone)]
pub struct GmailSync {
    pub store: Store,
    pub client: GmailClient,
    pub account: i64,
    pub account_email: String,
    /// Where to download the history from; without it, the API does everything.
    pub imap: Option<Target>,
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
    pub(super) fn emit(&self, event: SyncEvent) {
        (self.events)(event);
    }

    /// One sync step: labels and changes since the last one. Returns whether anything changed.
    pub async fn run_once(&self) -> Result<bool, SyncError> {
        let account = self.account;
        let history = self
            .store
            .read(move |c| repo::sync_state_get(c, account, SCOPE, "history_id"))
            .await?;
        match history {
            None => {
                self.start_over(false).await?;
                Ok(true)
            }
            Some(start) => match self.incremental(&start).await {
                Err(SyncError::Gmail(GmailError::HistoryExpired)) => {
                    tracing::info!(account, "history id expired: full resync");
                    self.start_over(true).await?;
                    Ok(true)
                }
                other => other,
            },
        }
    }

    /// Takes the current history id as the starting point: later changes come from there, all
    /// the rest from the backfill. With `resync`, messages deleted meanwhile are removed and
    /// the labels of the others will be read again.
    async fn start_over(&self, resync: bool) -> Result<(), SyncError> {
        let account = self.account;
        // Taken first: changes made from now on are replayed by the next step.
        let history = self.client.profile().await?.history_id;
        self.refresh_labels().await?;
        if resync {
            self.remove_deleted().await?;
        }
        self.store
            .write(move |tx| {
                repo::sync_state_set(tx, account, SCOPE, "history_id", &history)?;
                if resync {
                    repo::sync_state_set(tx, account, SCOPE, super::bulk::REFRESH, "true")?;
                }
                repo::set_account_status(tx, account, "ok", None)
            })
            .await?;
        self.emit(SyncEvent::Changed { account });
        Ok(())
    }

    /// Removes the cached messages that are no longer on the server.
    async fn remove_deleted(&self) -> Result<(), SyncError> {
        let account = self.account;
        let cached = self
            .store
            .read(move |c| repo::message_remote_ids(c, account))
            .await?;
        let mut gone = cached;
        let mut page: Option<String> = None;
        loop {
            let list = self.client.list_messages("", page.as_deref(), true).await?;
            for m in list.messages.unwrap_or_default() {
                gone.remove(&m.id);
            }
            match list.next_page_token {
                Some(token) => page = Some(token),
                None => break,
            }
        }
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
        Ok(())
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

    /// Downloads the metadata of `ids` and stores it. One unreadable message does not stop the
    /// others.
    pub(super) async fn download(&self, ids: Vec<String>) -> Result<(), SyncError> {
        for chunk in ids.chunks(BATCH) {
            let results: Vec<Result<Message, (String, GmailError)>> =
                stream::iter(chunk.iter().cloned())
                    .map(|id| async move {
                        self.client.message_metadata(&id).await.map_err(|e| (id, e))
                    })
                    .buffer_unordered(CONCURRENCY)
                    .collect()
                    .await;
            let mut failure = None;
            let mut prepared: Vec<Prepared> = Vec::new();
            for result in results {
                match result {
                    Ok(m) => prepared.extend(prepare(&m)),
                    // Deleted between listing and download.
                    Err((_, GmailError::NotFound)) => {}
                    Err((id, e @ (GmailError::Decode(_) | GmailError::Api { .. })))
                        if !e.is_transient() =>
                    {
                        tracing::warn!(account = self.account, message = %id, error = %e, "message skipped");
                    }
                    Err((_, e)) => failure = Some(e),
                }
            }
            // What arrived is kept even if the connection dropped halfway.
            self.write_batch(prepared).await?;
            if let Some(e) = failure {
                return Err(e.into());
            }
        }
        Ok(())
    }

    /// Reads again the labels of cached messages, through the API.
    pub(super) async fn refresh_cached_labels(&self, ids: Vec<String>) -> Result<(), SyncError> {
        let labels: Vec<Option<(String, Vec<String>)>> = stream::iter(ids)
            .map(|id| async move {
                match self.client.message_labels(&id).await {
                    Ok(m) => Ok(Some((id, m.label_ids.unwrap_or_default()))),
                    Err(GmailError::NotFound) => Ok(None),
                    Err(e) => Err(e),
                }
            })
            .buffer_unordered(CONCURRENCY)
            .try_collect()
            .await?;
        self.apply_labels(labels.into_iter().flatten().collect())
            .await?;
        Ok(())
    }

    /// Stores new label sets. Returns the ids of the messages that are not cached.
    pub(super) async fn apply_labels(
        &self,
        labels: Vec<(String, Vec<String>)>,
    ) -> Result<Vec<String>, SyncError> {
        let account = self.account;
        if labels.is_empty() {
            return Ok(Vec::new());
        }
        Ok(self
            .store
            .write(move |tx| {
                let folders = repo::folder_ids(tx, account)?;
                // Local changes the server has not received yet stay on top of its answer.
                let pending = ops::pending_changes(tx, account)?;
                let mut threads = BTreeSet::new();
                let mut missing = Vec::new();
                for (id, mut labels) in labels {
                    for change in pending.get(&id).into_iter().flatten() {
                        change.apply(&mut labels);
                    }
                    match repo::store_labels(tx, account, &id, &labels, &folders)? {
                        Some(thread) => {
                            threads.insert(thread);
                        }
                        None => missing.push(id),
                    }
                }
                repo::refresh_threads(tx, &threads)?;
                Ok(missing)
            })
            .await?)
    }

    /// Classifies and stores prepared messages.
    pub(super) async fn write_batch(&self, mut prepared: Vec<Prepared>) -> Result<(), SyncError> {
        while !prepared.is_empty() {
            let rest = prepared.split_off(prepared.len().min(BATCH));
            self.write_some(prepared).await?;
            prepared = rest;
        }
        Ok(())
    }

    async fn write_some(&self, prepared: Vec<Prepared>) -> Result<(), SyncError> {
        let account = self.account;
        let account_email = self.account_email.clone();
        self.store
            .write(move |tx| {
                let folders = repo::folder_ids(tx, account)?;
                let pending = ops::pending_changes(tx, account)?;
                let mut threads = BTreeSet::new();
                for mut p in prepared {
                    for change in pending.get(&p.record.remote_id).into_iter().flatten() {
                        p.apply(change);
                    }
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
        self.reconcile_drafts(deleted.iter().cloned().collect())
            .await?;
        if !deleted.is_empty() {
            self.store
                .write(move |tx| {
                    let mut threads = BTreeSet::new();
                    for id in &deleted {
                        threads.extend(repo::delete_message(tx, account, id)?);
                    }
                    repo::refresh_threads(tx, &threads)
                })
                .await?;
        }
        // Messages the backfill has not reached yet are downloaded now.
        added.extend(self.apply_labels(relabeled.into_iter().collect()).await?);
        if !added.is_empty() {
            let added: Vec<String> = added.into_iter().collect();
            let ids = added.clone();
            let cached = self
                .store
                .read(move |c| repo::cached_ids(c, account, &ids))
                .await?;
            self.download(
                added
                    .into_iter()
                    .filter(|id| !cached.contains(id))
                    .collect(),
            )
            .await?;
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

    /// The same sync for something the user is waiting for.
    #[must_use]
    pub fn interactive(&self) -> Self {
        Self {
            client: self.client.interactive(),
            ..self.clone()
        }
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
    pub(super) async fn part_text(
        &self,
        remote: &str,
        payload: &Part,
        mime: &str,
    ) -> Result<Option<String>, SyncError> {
        let Some(part) = text_part(payload, mime) else {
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
        Ok(Some(decode_part(
            &content_type,
            "8bit",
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

/// The first body part of type `mime` that is not an attachment.
pub(super) fn text_part<'a>(payload: &'a Part, mime: &str) -> Option<&'a Part> {
    payload.walk().into_iter().find(|p| {
        p.mime() == mime
            && p.filename.as_deref().unwrap_or_default().is_empty()
            && !p
                .header("Content-Disposition")
                .unwrap_or_default()
                .to_lowercase()
                .starts_with("attachment")
    })
}

/// Decodes a body part from its transfer encoding and charset (latin-1, windows-1252,
/// ISO-2022-JP…) by letting `mail-parser` read it as a one-part message.
pub(super) fn decode_part(content_type: &str, encoding: &str, bytes: &[u8], html: bool) -> String {
    let content_type = content_type.replace(['\r', '\n'], " ");
    let encoding = encoding.replace(['\r', '\n'], " ");
    let mut raw =
        format!("Content-Type: {content_type}\r\nContent-Transfer-Encoding: {encoding}\r\n\r\n")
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

/// The readable text of an HTML body.
pub(crate) fn html_to_text(html: &str) -> String {
    let mut raw = b"Content-Type: text/html; charset=utf-8\r\n\r\n".to_vec();
    raw.extend_from_slice(html.as_bytes());
    mail_parser::MessageParser::default()
        .parse(&raw)
        .and_then(|m| m.body_text(0).map(std::borrow::Cow::into_owned))
        .unwrap_or_default()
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
    let text_plain = plain.map(str::to_owned).or_else(|| html.map(html_to_text));
    BodyRecord {
        text_plain,
        html_safe: Some(html_safe),
        remote_images,
        trackers_blocked: trackers,
        sanitizer_version: sanitize::SANITIZER_VERSION,
    }
}
