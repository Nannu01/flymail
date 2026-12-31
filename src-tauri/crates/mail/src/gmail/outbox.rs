//! Applies the operation queue to Gmail: label changes, drafts, sending
//! (`docs/ARCHITECTURE.md` §4.5).

use std::collections::BTreeMap;

use flymail_core::mail::Address;
use flymail_store::compose::{self as drafts, DraftRow, File};
use flymail_store::mail as repo;
use flymail_store::ops::{self, Change, Op, Payload};

use super::api::{GmailError, Part, decode_base64url};
use super::convert;
use super::sync::GmailSync;
use crate::compose;
use crate::headers;
use crate::outbox::{self, Ctx, Imported, Remote, editable, paragraphs, readable, split_quote};
use crate::sync::{Drained, SyncError, SyncEvent};

/// After a send with no answer, how long Gmail may take to show the message among the sent.
const SEND_CHECK_AFTER: i64 = 10_000;

impl Remote for GmailSync {
    fn ctx(&self) -> Ctx<'_> {
        Ctx {
            store: &self.store,
            account: self.account,
            account_email: &self.account_email,
            events: &self.events,
        }
    }

    async fn run_op(&self, op: &Op) -> Result<(), SyncError> {
        self.run(op).await
    }

    async fn attachment_bytes(
        &self,
        message: i64,
        part_id: &str,
        remote: Option<&str>,
    ) -> Result<Vec<u8>, SyncError> {
        GmailSync::attachment_bytes(self, message, part_id, remote).await
    }
}

impl GmailSync {
    /// Runs everything that is due.
    pub async fn drain(&self) -> Result<Drained, SyncError> {
        outbox::drain(self).await
    }

    async fn run(&self, op: &Op) -> Result<(), SyncError> {
        match &op.payload {
            Payload::SetLabels { changes } => self.set_labels(op, changes).await,
            Payload::SaveDraft { draft } => self.upload_draft(*draft).await,
            Payload::DeleteDraft { remote } => match self.client.delete_draft(remote).await {
                Ok(()) | Err(GmailError::NotFound) => Ok(()),
                Err(e) => Err(e.into()),
            },
            Payload::Erase { messages } => self.erase(messages).await,
            // Gmail files what it sends by itself.
            Payload::StoreSent { .. } => Ok(()),
            Payload::Send {
                draft,
                message_id,
                started,
            } => self.send_draft(op.id, *draft, message_id, *started).await,
        }
    }

    /// Deletes messages for good, here and on Gmail.
    async fn erase(&self, messages: &[String]) -> Result<(), SyncError> {
        for id in messages {
            match self.client.delete_message(id).await {
                Ok(()) | Err(GmailError::NotFound) => {}
                Err(e) => return Err(e.into()),
            }
            let (account, id) = (self.account, id.clone());
            self.store
                .write(move |tx| {
                    let thread = repo::delete_message(tx, account, &id)?;
                    repo::refresh_threads(tx, &thread.into_iter().collect())
                })
                .await?;
        }
        self.emit(SyncEvent::Changed {
            account: self.account,
        });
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
        outbox::give_up(self, partial, detail).await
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
        let (mime, thread) = outbox::render(self, &draft, &compose::message_id(&sender)).await?;
        let mut saved = self
            .client
            .save_draft(existing.as_deref(), &mime, thread.as_deref())
            .await;
        // Deleted on Gmail, or its conversation was: the text here is newer, keep it.
        if matches!(saved, Err(GmailError::NotFound)) {
            saved = self.client.save_draft(None, &mime, None).await;
        }
        let saved = saved?;
        let (old, new) = (draft.remote_message_id.clone(), saved.message.id.clone());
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
            // The list and its number follow now, not at the next look at Gmail.
            if let Err(e) = self.replace_draft_message(old, new).await {
                tracing::debug!(account, error = %e, "the new draft will be listed later");
            }
            self.emit(SyncEvent::Drafts { account });
        }
        Ok(())
    }

    /// Every save on Gmail is another message in place of the one before.
    async fn replace_draft_message(
        &self,
        old: Option<String>,
        new: String,
    ) -> Result<(), SyncError> {
        let account = self.account;
        self.download(vec![new.clone()]).await?;
        if let Some(old) = old.filter(|o| *o != new) {
            self.store
                .write(move |tx| {
                    let threads = repo::delete_message(tx, account, &old)?;
                    repo::refresh_threads(tx, &threads.into_iter().collect())
                })
                .await?;
        }
        self.emit(SyncEvent::Changed { account });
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
                return outbox::sent(self, &draft, message_id).await;
            }
        }
        self.store
            .write(move |tx| drafts::set_draft_state(tx, id, "sending", None, None))
            .await?;
        self.emit(SyncEvent::Drafts { account });
        let (mime, thread) = outbox::render(self, &draft, message_id).await?;
        outbox::mark_started(self, op, id, message_id, Some(repo::now_ms())).await?;
        let mut result = self.client.send(&mime, thread.as_deref()).await;
        // The conversation is gone (deleted elsewhere): the message can still leave.
        if thread.is_some() && matches!(result, Err(GmailError::NotFound)) {
            result = self.client.send(&mime, None).await;
        }
        match result {
            Ok(()) => outbox::sent(self, &draft, message_id).await,
            Err(e) => {
                // Refused before leaving: no doubt about it, the next attempt just sends.
                if matches!(e, GmailError::RateLimited(_) | GmailError::Auth(_)) {
                    outbox::mark_started(self, op, id, message_id, None).await?;
                }
                Err(e.into())
            }
        }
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
        let (body, quote) = split_quote(&raw);
        let (mut body, mut quote) = (editable(body), editable(quote));
        for a in convert::attachments(&payload) {
            if outbox::shows(&body, &a) || outbox::shows(&quote, &a) {
                let data = self
                    .part_bytes(remote_message, &payload, &a.part_id)
                    .await?;
                body = outbox::embed(&body, &a, &data);
                quote = outbox::embed(&quote, &a, &data);
            }
        }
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
        let found = Imported {
            headers: h,
            body,
            quote,
            files,
            remote_draft: remote_draft.to_owned(),
            remote_message: remote_message.to_owned(),
        };
        outbox::save_imported(Remote::ctx(self), found, existing).await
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
