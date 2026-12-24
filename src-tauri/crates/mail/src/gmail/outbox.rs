//! Applies the operation queue to Gmail: label changes, drafts, sending
//! (`docs/ARCHITECTURE.md` §4.5).
//!
//! Operations run in order. A network error stops the queue, which resumes later; an answer
//! that will not change by trying again undoes the change in the cache and tells the user.

use std::collections::BTreeMap;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use flymail_core::mail::Address;
use flymail_store::compose::{self as drafts, DraftRow, File};
use flymail_store::mail as repo;
use flymail_store::ops::{self, Change, Op, Payload};

use super::api::{GmailError, Part, decode_base64url};
use super::convert;
use super::sync::{GmailSync, SyncError, SyncEvent};
use crate::compose::{self, Attached, Outgoing, QUOTE_OPEN};
use crate::headers;
use crate::sanitize;

/// Server errors on the same operation before giving up on it.
const MAX_SERVER_ERRORS: u32 = 10;
/// After a send with no answer, how long Gmail may take to show the message among the sent.
const SEND_CHECK_AFTER: i64 = 10_000;
/// Largest inline image taken from a remote draft into the editor.
const MAX_INLINE: usize = 5 * 1024 * 1024;

/// Outcome of a round of the queue.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Drained {
    /// Operations handled.
    pub ran: u32,
    /// When the next one becomes due, if any (milliseconds).
    pub next: Option<i64>,
}

impl GmailSync {
    /// Runs everything that is due.
    pub async fn drain(&self) -> Result<Drained, SyncError> {
        let account = self.account;
        let mut ran = 0;
        loop {
            let Some(op) = self
                .store
                .write(move |tx| ops::take_next(tx, account))
                .await?
            else {
                let next = self.store.read(move |c| ops::next_due(c, account)).await?;
                return Ok(Drained { ran, next });
            };
            ran += 1;
            let id = op.id;
            match self.run_op(&op).await {
                Ok(()) => {
                    self.store
                        .write(move |tx| ops::set_state(tx, id, "done", None))
                        .await?;
                }
                Err(e) if retry_later(&e, op.attempts) => {
                    let detail = e.to_string();
                    self.store
                        .write(move |tx| ops::set_state(tx, id, "queued", Some(&detail)))
                        .await?;
                    return Err(e);
                }
                Err(e) => {
                    tracing::warn!(account, op = id, error = %e, "operation refused");
                    self.give_up(op, readable(&e)).await?;
                }
            }
        }
    }

    async fn run_op(&self, op: &Op) -> Result<(), SyncError> {
        match &op.payload {
            Payload::SetLabels { changes } => self.set_labels(op, changes).await,
            Payload::SaveDraft { draft } => self.upload_draft(*draft).await,
            Payload::DeleteDraft { remote } => match self.client.delete_draft(remote).await {
                Ok(()) | Err(GmailError::NotFound) => Ok(()),
                Err(e) => Err(e.into()),
            },
            Payload::Send {
                draft,
                message_id,
                started,
            } => self.send_draft(op.id, *draft, message_id, *started).await,
        }
    }

    /// Undoes in the cache what the server refused.
    async fn give_up(&self, op: Op, detail: String) -> Result<(), SyncError> {
        let account = self.account;
        let text = detail.clone();
        let draft = self
            .store
            .write(move |tx| {
                match &op.payload {
                    Payload::SetLabels { changes } => {
                        ops::fail_labels(tx, op.id, op.account_id, changes, &text)?;
                    }
                    Payload::Send { draft, .. } => {
                        drafts::set_draft_state(tx, *draft, "failed", None, Some(&text))?;
                        ops::set_state(tx, op.id, "failed", Some(&text))?;
                        return Ok(Some(*draft));
                    }
                    // The text stays on this computer.
                    Payload::SaveDraft { .. } | Payload::DeleteDraft { .. } => {
                        ops::set_state(tx, op.id, "failed", Some(&text))?;
                    }
                }
                Ok(None)
            })
            .await?;
        self.emit(SyncEvent::Refused {
            account,
            draft,
            detail,
        });
        self.emit(SyncEvent::Changed { account });
        if draft.is_some() {
            self.emit(SyncEvent::Drafts { account });
        }
        Ok(())
    }

    // -----------------------------------------------------------------------------------------
    // Labels

    async fn set_labels(&self, op: &Op, changes: &[Change]) -> Result<(), SyncError> {
        let mut groups: BTreeMap<(&[String], &[String]), Vec<&str>> = BTreeMap::new();
        let mut refused: Vec<Change> = Vec::new();
        let mut reason = None;
        for c in changes {
            let Some(draft) = &c.draft else {
                groups.entry((&c.add, &c.remove)).or_default().push(&c.id);
                continue;
            };
            if let Err(e) = self.change_draft(draft, c).await {
                if e.is_transient() || matches!(e, GmailError::Auth(_)) {
                    return Err(e.into());
                }
                reason = Some(readable(&e.into()));
                refused.push(c.clone());
            }
        }
        for ((add, remove), ids) in groups {
            for chunk in ids.chunks(1000) {
                match self.client.batch_modify(chunk, add, remove).await {
                    Ok(()) => {}
                    Err(e) if e.is_transient() || matches!(e, GmailError::Auth(_)) => {
                        return Err(e.into());
                    }
                    // One bad message makes Gmail refuse them all: go one by one.
                    Err(_) => {
                        for id in chunk {
                            match self.client.modify(id, add, remove).await {
                                // Deleted elsewhere: the sync will take it away here too.
                                Ok(()) | Err(GmailError::NotFound) => {}
                                Err(e) if e.is_transient() || matches!(e, GmailError::Auth(_)) => {
                                    return Err(e.into());
                                }
                                Err(e) => {
                                    if add.iter().any(|l| l == "TRASH")
                                        && let Some(d) = self.client.find_draft(id).await?
                                    {
                                        self.throw_away(&d.id).await?;
                                        continue;
                                    }
                                    reason = Some(readable(&e.into()));
                                    refused.push(Change {
                                        id: (*id).to_owned(),
                                        add: add.to_vec(),
                                        remove: remove.to_vec(),
                                        draft: None,
                                    });
                                }
                            }
                        }
                    }
                }
            }
        }
        let Some(detail) = reason else { return Ok(()) };
        // Only what was refused goes back.
        let mut partial = op.clone();
        partial.payload = Payload::SetLabels { changes: refused };
        self.give_up(partial, detail).await
    }

    /// Changes the labels of a draft, on whatever message it is now: Gmail gives it a new one
    /// at every save.
    async fn change_draft(&self, draft: &str, c: &Change) -> Result<(), GmailError> {
        let current = match self.client.draft(draft).await {
            Ok(d) => d.message.id,
            // No longer a draft: thrown away, or sent.
            Err(GmailError::NotFound) => c.id.clone(),
            Err(e) => return Err(e),
        };
        match self.client.modify(&current, &c.add, &c.remove).await {
            Ok(()) | Err(GmailError::NotFound) => Ok(()),
            Err(e) if e.is_transient() || matches!(e, GmailError::Auth(_)) => Err(e),
            Err(_) if c.add.iter().any(|l| l == "TRASH") => self.throw_away(draft).await,
            Err(e) => Err(e),
        }
    }

    /// For a draft Gmail does not want in the trash: it deletes them, like its own website.
    async fn throw_away(&self, draft: &str) -> Result<(), GmailError> {
        match self.client.delete_draft(draft).await {
            Ok(()) | Err(GmailError::NotFound) => Ok(()),
            Err(e) => Err(e),
        }
    }

    // -----------------------------------------------------------------------------------------
    // Drafts and sending

    async fn upload_draft(&self, id: i64) -> Result<(), SyncError> {
        let account = self.account;
        let Some(draft) = self.store.read(move |c| drafts::get_draft(c, id)).await? else {
            return Ok(());
        };
        if draft.state != "editing" && draft.state != "failed" {
            return Ok(());
        }
        let existing = draft.remote_draft_id.clone();
        let sender = self.account_email.clone();
        let (mime, thread) = self.render(&draft, &compose::message_id(&sender)).await?;
        let mut saved = self
            .client
            .save_draft(existing.as_deref(), &mime, thread.as_deref())
            .await;
        // Deleted on Gmail, or its conversation was: the text here is newer, keep it.
        if matches!(saved, Err(GmailError::NotFound)) {
            saved = self.client.save_draft(None, &mime, None).await;
        }
        let saved = saved?;
        let gone = self
            .store
            .write(move |tx| {
                if drafts::get_draft(tx, id)?.is_none() {
                    // Discarded while it was being uploaded.
                    ops::enqueue(tx, account, &Payload::DeleteDraft { remote: saved.id }, 0)?;
                    return Ok(true);
                }
                drafts::set_draft_remote(tx, id, Some(&saved.id), Some(&saved.message.id))?;
                Ok(false)
            })
            .await?;
        if !gone {
            self.emit(SyncEvent::Drafts { account });
        }
        Ok(())
    }

    async fn send_draft(
        &self,
        op: i64,
        id: i64,
        message_id: &str,
        started: Option<i64>,
    ) -> Result<(), SyncError> {
        let account = self.account;
        let Some(draft) = self.store.read(move |c| drafts::get_draft(c, id)).await? else {
            return Ok(());
        };
        if draft.state != "queued" && draft.state != "sending" {
            return Ok(());
        }
        if let Some(at) = started {
            let wait = at + SEND_CHECK_AFTER - repo::now_ms();
            if wait > 0 {
                tokio::time::sleep(std::time::Duration::from_millis(wait.unsigned_abs())).await;
            }
            if self.already_sent(&draft, message_id, at).await? {
                return self.sent(&draft).await;
            }
        }
        self.store
            .write(move |tx| drafts::set_draft_state(tx, id, "sending", None, None))
            .await?;
        self.emit(SyncEvent::Drafts { account });
        let (mime, thread) = self.render(&draft, message_id).await?;
        self.mark_started(op, id, message_id, Some(repo::now_ms()))
            .await?;
        let mut result = self.client.send(&mime, thread.as_deref()).await;
        // The conversation is gone (deleted elsewhere): the message can still leave.
        if thread.is_some() && matches!(result, Err(GmailError::NotFound)) {
            result = self.client.send(&mime, None).await;
        }
        match result {
            Ok(()) => self.sent(&draft).await,
            Err(e) => {
                // Refused before leaving: no doubt about it, the next attempt just sends.
                if matches!(e, GmailError::RateLimited(_) | GmailError::Auth(_)) {
                    self.mark_started(op, id, message_id, None).await?;
                }
                Err(e.into())
            }
        }
    }

    async fn mark_started(
        &self,
        op: i64,
        draft: i64,
        message_id: &str,
        started: Option<i64>,
    ) -> Result<(), SyncError> {
        let payload = Payload::Send {
            draft,
            message_id: message_id.to_owned(),
            started,
        };
        self.store
            .write(move |tx| ops::set_payload(tx, op, &payload))
            .await?;
        Ok(())
    }

    /// Looks among the messages sent since `started` for this one.
    async fn already_sent(
        &self,
        draft: &DraftRow,
        message_id: &str,
        started: i64,
    ) -> Result<bool, SyncError> {
        let query = format!("in:sent after:{}", started / 1000 - 5);
        let list = self.client.list_messages(&query, None, false).await?;
        let emails = |list: &[Address]| -> Vec<String> {
            let mut out: Vec<String> = list.iter().map(|a| a.email.to_lowercase()).collect();
            out.sort();
            out
        };
        for m in list.messages.unwrap_or_default().into_iter().take(20) {
            let message = match self.client.message_metadata(&m.id).await {
                Ok(m) => m,
                Err(GmailError::NotFound) => continue,
                Err(e) => return Err(e.into()),
            };
            let Some(p) = convert::prepare(&message) else {
                continue;
            };
            // Gmail may replace the Message-ID: subject and recipients tell the rest.
            if p.record.message_id_hdr.as_deref() == Some(message_id)
                || (p.record.subject.trim() == draft.subject.trim()
                    && emails(&p.record.to) == emails(&draft.to)
                    && emails(&p.record.cc) == emails(&draft.cc))
            {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// The message left: its draft goes away, here and on Gmail.
    async fn sent(&self, draft: &DraftRow) -> Result<(), SyncError> {
        let account = self.account;
        let id = draft.id;
        let remote = draft.remote_draft_id.clone();
        self.store
            .write(move |tx| {
                if let Some(remote) = remote {
                    ops::enqueue(tx, account, &Payload::DeleteDraft { remote }, 0)?;
                }
                drafts::delete_draft(tx, id)
            })
            .await?;
        self.emit(SyncEvent::Sent { account, draft: id });
        self.emit(SyncEvent::Drafts { account });
        Ok(())
    }

    /// The complete message of a draft, and the conversation it belongs to.
    async fn render(
        &self,
        draft: &DraftRow,
        message_id: &str,
    ) -> Result<(Vec<u8>, Option<String>), SyncError> {
        let account = self.account;
        let (source, signature) = (draft.source_message_id, draft.signature_id);
        let (from, threading, below) = self
            .store
            .read(move |c| {
                let from = repo::get_account(c, account)?;
                let threading = match source {
                    Some(m) => drafts::threading(c, m)?,
                    None => None,
                };
                let below = drafts::list_signatures(c)?
                    .iter()
                    .any(|s| Some(s.id) == signature && !s.above_quote);
                Ok((from, threading, below))
            })
            .await?;
        // A forwarded message starts a new conversation.
        let threading = threading.filter(|_| draft.mode.starts_with("reply"));
        let quote = self.resolve_quote(&draft.quote_html).await?;
        let body = compose::keep_blank_lines(&draft.body_html);
        let html = if quote.is_empty() {
            body
        } else if below {
            let (body, signature) = compose::split_signature(&body);
            format!("{body}<br>{QUOTE_OPEN}{quote}</div>{signature}")
        } else {
            format!("{body}<br>{QUOTE_OPEN}{quote}</div>")
        };
        let (html, inline) = compose::extract_data_images(&html);
        let mut files = Vec::new();
        for f in &draft.attachments {
            files.push(Attached {
                filename: f.filename.clone(),
                mime: f.mime.clone(),
                data: self.file_bytes(f).await?,
            });
        }
        let mut references = Vec::new();
        let mut in_reply_to = None;
        let mut thread = None;
        if let Some(t) = threading {
            references = t.references;
            if let Some(id) = t.message_id {
                references.retain(|r| *r != id);
                references.push(id.clone());
                in_reply_to = Some(id);
            }
            // Conversation ids belong to one mailbox: answering from another account, the
            // headers alone keep the thread together.
            if t.account_id == account {
                thread = t.remote_thread;
            }
        }
        let mime = compose::build(&Outgoing {
            from: Address {
                name: from
                    .map(|a| a.display_name)
                    .filter(|n| !n.trim().is_empty() && !n.contains('@')),
                email: self.account_email.clone(),
            },
            to: draft.to.clone(),
            cc: draft.cc.clone(),
            bcc: draft.bcc.clone(),
            subject: draft.subject.clone(),
            html,
            inline,
            files,
            message_id: message_id.to_owned(),
            in_reply_to,
            references,
            date: repo::now_ms() / 1000,
        })
        .map_err(|e| SyncError::Other(e.to_string()))?;
        Ok((mime, thread))
    }

    /// The bytes of a draft's file. Those of forwarded messages are downloaded once.
    async fn file_bytes(&self, file: &File) -> Result<Vec<u8>, SyncError> {
        let key = file.key.clone();
        if let Some(data) = self.store.read(move |c| drafts::get_blob(c, &key)).await? {
            return Ok(data);
        }
        let missing = || SyncError::Other(format!("the attachment {} is missing", file.filename));
        let id = file.attachment_id.ok_or_else(missing)?;
        let data = self.received_attachment(id).await?.ok_or_else(missing)?;
        if !file.key.is_empty() {
            let (key, copy) = (file.key.clone(), data.clone());
            self.store
                .write(move |tx| drafts::put_blob(tx, &key, &copy))
                .await?;
        }
        Ok(data)
    }

    /// Only for attachments of this account: ids of another one mean nothing to Gmail here.
    async fn received_attachment(&self, id: i64) -> Result<Option<Vec<u8>>, SyncError> {
        let account = self.account;
        let found = self
            .store
            .read(move |c| {
                let Some(a) = repo::get_attachment(c, id)? else {
                    return Ok(None);
                };
                let owner = repo::message_remote(c, a.message_id)?;
                Ok(owner.filter(|o| o.0 == account).map(|_| a))
            })
            .await?;
        let Some(a) = found else { return Ok(None) };
        Ok(Some(
            self.attachment_bytes(a.message_id, &a.part_id, a.remote_id.as_deref())
                .await?,
        ))
    }

    /// Replaces the sanitizer's placeholders in a quoted message with images that will still
    /// be there for who receives it.
    async fn resolve_quote(&self, quote: &str) -> Result<String, SyncError> {
        const IMG: &str = "src=\"flymail-img:";
        const CID: &str = "src=\"flymail-cid:";
        let mut out = String::with_capacity(quote.len());
        let mut rest = quote;
        loop {
            let next = [IMG, CID]
                .into_iter()
                .filter_map(|p| rest.find(p).map(|i| (i, p)))
                .min();
            let Some((i, prefix)) = next else { break };
            let value = &rest[i + prefix.len()..];
            let Some(end) = value.find('"') else { break };
            let url = match value[..end].split_once('/') {
                Some((message, name)) => {
                    let message: i64 = message.parse().unwrap_or(0);
                    if prefix == IMG {
                        self.remote_image(message, name).await?
                    } else {
                        self.inline_image(message, name).await?
                    }
                }
                None => None,
            };
            out.push_str(&rest[..i]);
            out.push_str("src=\"");
            out.push_str(url.as_deref().unwrap_or_default());
            rest = &value[end..];
        }
        out.push_str(rest);
        Ok(out.replace(" data-flymail-remote=\"\"", ""))
    }

    async fn remote_image(&self, message: i64, index: &str) -> Result<Option<String>, SyncError> {
        let index: usize = index.parse().unwrap_or(usize::MAX);
        let body = self.store.read(move |c| repo::get_body(c, message)).await?;
        Ok(body
            .and_then(|b| b.remote_images.get(index).cloned())
            .map(|u| escape(&u)))
    }

    async fn inline_image(&self, message: i64, name: &str) -> Result<Option<String>, SyncError> {
        let cid = decode_component(name);
        let Some(a) = self
            .store
            .read(move |c| repo::attachment_by_content_id(c, message, &cid))
            .await?
        else {
            return Ok(None);
        };
        let key = format!("att-{}", a.id);
        let file = File {
            key,
            attachment_id: Some(a.id),
            filename: String::new(),
            mime: a.mime_type.clone(),
            size: 0,
        };
        match self.file_bytes(&file).await {
            Ok(data) => Ok(Some(data_url(&a.mime_type, &data))),
            Err(e) if retry_later(&e, 0) => Err(e),
            // An image missing from the quoted text is no reason not to send.
            Err(_) => Ok(None),
        }
    }

    // -----------------------------------------------------------------------------------------
    // Drafts edited elsewhere

    /// Gmail replaces the message of a draft at every change: when the message of a local
    /// draft disappears, the draft was edited, sent or deleted on another device.
    pub(super) async fn reconcile_drafts(&self, deleted: Vec<String>) -> Result<(), SyncError> {
        if deleted.is_empty() {
            return Ok(());
        }
        let account = self.account;
        let candidates = self
            .store
            .read(move |c| drafts::drafts_of_messages(c, account, &deleted))
            .await?;
        for draft in candidates {
            let id = draft.id;
            // Unsaved text here wins: it is about to be uploaded.
            if self
                .store
                .read(move |c| ops::draft_upload_pending(c, id))
                .await?
            {
                continue;
            }
            let Some(remote) = draft.remote_draft_id.clone() else {
                continue;
            };
            match self.client.draft(&remote).await {
                Ok(d) if Some(&d.message.id) == draft.remote_message_id.as_ref() => continue,
                Ok(d) => {
                    self.import(&d.message.id, &remote, Some(draft)).await?;
                }
                Err(GmailError::NotFound) => {
                    self.store
                        .write(move |tx| drafts::delete_draft(tx, id))
                        .await?;
                }
                Err(e) => return Err(e.into()),
            }
            self.emit(SyncEvent::Drafts { account });
        }
        Ok(())
    }

    /// The local copy of the draft shown by a cached message, downloading it if needed.
    pub async fn open_draft_message(&self, message: i64) -> Result<i64, SyncError> {
        let account = self.account;
        let missing = || SyncError::Gmail(GmailError::NotFound);
        let (_, remote) = self
            .store
            .read(move |c| repo::message_remote(c, message))
            .await?
            .ok_or_else(missing)?;
        let id = remote.clone();
        if let Some(d) = self
            .store
            .read(move |c| drafts::draft_of_message(c, account, &id))
            .await?
        {
            return Ok(d.id);
        }
        let draft = self.client.find_draft(&remote).await?.ok_or_else(missing)?;
        let id = draft.id.clone();
        let local = self
            .store
            .read(move |c| drafts::draft_by_remote(c, account, &id))
            .await?;
        self.import(&remote, &draft.id, local).await
    }

    /// Copies a draft from Gmail into the local ones.
    async fn import(
        &self,
        remote_message: &str,
        remote_draft: &str,
        existing: Option<DraftRow>,
    ) -> Result<i64, SyncError> {
        let account = self.account;
        let message = self.client.message_full(remote_message).await?;
        let payload = message.payload.unwrap_or_default();
        let h = headers::parse(
            payload
                .headers
                .iter()
                .flatten()
                .map(|h| (h.name.as_str(), h.value.as_str())),
        );
        let raw = if let Some(html) = self
            .part_text(remote_message, &payload, "text/html")
            .await?
        {
            html
        } else {
            let text = self
                .part_text(remote_message, &payload, "text/plain")
                .await?
                .unwrap_or_default();
            paragraphs(&text)
        };
        let (body, quote) = match raw.find("<div class=\"gmail_quote") {
            Some(i) => raw.split_at(i),
            None => (raw.as_str(), ""),
        };
        let body = self.editable(remote_message, &payload, body).await?;
        let quote = self.editable(remote_message, &payload, quote).await?;
        let mut files = Vec::new();
        for a in convert::attachments(&payload) {
            if a.is_inline {
                continue;
            }
            let data = self
                .part_bytes(remote_message, &payload, &a.part_id)
                .await?;
            let file = File {
                key: compose::random_id(),
                attachment_id: None,
                filename: a.filename.unwrap_or_else(|| "allegato".into()),
                mime: a.mime_type,
                size: i64::try_from(data.len()).unwrap_or(i64::MAX),
            };
            let key = file.key.clone();
            self.store
                .write(move |tx| drafts::put_blob(tx, &key, &data))
                .await?;
            files.push(file);
        }
        let (remote_message, remote_draft) = (remote_message.to_owned(), remote_draft.to_owned());
        let id = self
            .store
            .write(move |tx| {
                let mut row = existing.unwrap_or_default();
                row.account_id = account;
                if row.id == 0 {
                    row.mode = "new".into();
                    if let Some(parent) = &h.in_reply_to
                        && let Some(source) = drafts::message_by_header(tx, account, parent)?
                    {
                        row.mode = "reply".into();
                        row.source_message_id = Some(source);
                    }
                }
                row.to = h.to;
                row.cc = h.cc;
                row.bcc = h.bcc;
                row.subject = h.subject;
                row.body_html = body;
                row.quote_html = quote;
                row.attachments = files;
                if row.id == 0 {
                    row.id = drafts::insert_draft(tx, &row)?;
                } else {
                    drafts::update_draft(tx, &row)?;
                }
                drafts::set_draft_remote(tx, row.id, Some(&remote_draft), Some(&remote_message))?;
                Ok(row.id)
            })
            .await?;
        Ok(id)
    }

    /// Sanitizes a piece of a remote draft for the editor, with its images inside.
    async fn editable(
        &self,
        remote_message: &str,
        payload: &Part,
        html: &str,
    ) -> Result<String, SyncError> {
        if html.is_empty() {
            return Ok(String::new());
        }
        let clean = sanitize::clean_html(html, 0);
        let mut out = clean
            .html
            .replace(" data-flymail-remote=\"\"", "")
            // The line breaks added when sending (`keep_blank_lines`).
            .replace("><br></p>", "></p>");
        for (i, url) in clean.remote_images.iter().enumerate() {
            out = out.replace(
                &format!("src=\"flymail-img:0/{i}\""),
                &format!("src=\"{}\"", escape(url)),
            );
        }
        for a in convert::attachments(payload) {
            let Some(cid) = a.content_id.as_deref().filter(|_| a.is_inline) else {
                continue;
            };
            let encoded: String = url::form_urlencoded::byte_serialize(cid.as_bytes()).collect();
            let placeholder = format!("src=\"flymail-cid:0/{encoded}\"");
            if !out.contains(&placeholder) {
                continue;
            }
            let data = self.part_bytes(remote_message, payload, &a.part_id).await?;
            if data.len() <= MAX_INLINE {
                let url = data_url(&a.mime_type, &data);
                out = out.replace(&placeholder, &format!("src=\"{url}\""));
            }
        }
        Ok(out)
    }

    async fn part_bytes(
        &self,
        remote_message: &str,
        payload: &Part,
        part_id: &str,
    ) -> Result<Vec<u8>, SyncError> {
        let body = payload
            .walk()
            .into_iter()
            .find(|p| p.part_id.as_deref() == Some(part_id))
            .and_then(|p| p.body.clone())
            .unwrap_or_default();
        Ok(match (body.data, body.attachment_id) {
            (Some(data), _) => decode_base64url(&data)?,
            (None, Some(id)) => self.client.attachment(remote_message, &id).await?,
            (None, None) => Vec::new(),
        })
    }
}

/// Worth another attempt later, instead of giving up on the operation.
fn retry_later(e: &SyncError, attempts: u32) -> bool {
    match e {
        // The server is reachable but keeps failing on this one: do not block the others forever.
        SyncError::Gmail(GmailError::Api { status, .. }) if *status >= 500 => {
            attempts < MAX_SERVER_ERRORS
        }
        // Until the account is reconnected.
        SyncError::Gmail(GmailError::Auth(_)) => true,
        SyncError::Store(_) => attempts < MAX_SERVER_ERRORS,
        other => other.is_transient(),
    }
}

/// What to tell the user about a refusal.
fn readable(e: &SyncError) -> String {
    match e {
        SyncError::Gmail(GmailError::Api { message, .. }) if !message.is_empty() => message.clone(),
        other => other.to_string(),
    }
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('"', "&quot;")
}

fn data_url(mime: &str, data: &[u8]) -> String {
    let mime = if mime.starts_with("image/") && !mime.contains(['"', ';', ' ']) {
        mime
    } else {
        "image/png"
    };
    format!("data:{mime};base64,{}", BASE64.encode(data))
}

fn decode_component(s: &str) -> String {
    url::form_urlencoded::parse(format!("x={s}").as_bytes())
        .next()
        .map(|(_, v)| v.into_owned())
        .unwrap_or_default()
}

/// Plain text as paragraphs for the editor.
fn paragraphs(text: &str) -> String {
    text.lines()
        .map(|l| {
            let l = l.replace('&', "&amp;").replace('<', "&lt;");
            if l.trim().is_empty() {
                "<p></p>".to_owned()
            } else {
                format!("<p>{l}</p>")
            }
        })
        .collect()
}
