//! Applies the operation queue to IMAP and SMTP: flags, moves, drafts, sending
//! (`docs/ARCHITECTURE.md` §4.5).

use std::collections::{BTreeMap, BTreeSet};

use flymail_store::compose::{self as drafts, DraftRow, File};
use flymail_store::imap::{self as cache, MailFolder};
use flymail_store::mail::{self as repo, AttachmentRecord};
use flymail_store::ops::{self, Change, Op, Payload};
use mail_parser::{MessageParser, MimeHeaders};

use super::sync::{ImapSync, message_key};
use super::{Client, ImapError, encode_utf7, folders};
use crate::compose;
use crate::headers;
use crate::outbox::{self, Ctx, Imported, Remote, editable, paragraphs, split_quote};
use crate::smtp::SmtpError;
use crate::sync::{Drained, SyncError, SyncEvent};

const CHUNK: usize = 200;

impl Remote for ImapSync {
    fn ctx(&self) -> Ctx<'_> {
        let setup = self.setup();
        Ctx {
            store: &setup.store,
            account: setup.account,
            account_email: &setup.account_email,
            events: &setup.events,
        }
    }

    async fn run_op(&self, op: &Op) -> Result<(), SyncError> {
        match &op.payload {
            Payload::SetLabels { changes } => self.apply(op, changes).await,
            Payload::SaveDraft { draft } => self.upload_draft(*draft).await,
            Payload::DeleteDraft { remote } => {
                let _busy = self.hold().await;
                let mut imap = self.side().await?;
                self.erase(&mut imap, remote).await
            }
            Payload::Erase { messages } => {
                let _busy = self.hold().await;
                let mut imap = self.side().await?;
                for m in messages {
                    self.erase(&mut imap, m).await?;
                }
                Ok(())
            }
            Payload::StoreSent { key, message_id } => self.store_sent(key, message_id).await,
            Payload::Send {
                draft,
                message_id,
                started,
            } => self.send_draft(op.id, *draft, message_id, *started).await,
        }
    }

    async fn attachment_bytes(
        &self,
        message: i64,
        part_id: &str,
        _remote: Option<&str>,
    ) -> Result<Vec<u8>, SyncError> {
        ImapSync::attachment_bytes(self, message, part_id).await
    }
}

/// What to do to some messages of one folder.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Step {
    folder: i64,
    path: String,
    add_flags: Vec<&'static str>,
    remove_flags: Vec<&'static str>,
    /// Remote id of the folder to move them to.
    target: Option<String>,
}

impl Step {
    fn new(change: &Change, copy: &cache::Located) -> Option<Self> {
        let mut step = Self {
            folder: copy.folder,
            path: copy.path.clone(),
            add_flags: Vec::new(),
            remove_flags: Vec::new(),
            target: None,
        };
        for l in &change.add {
            match l.as_str() {
                "UNREAD" => step.remove_flags.push("\\Seen"),
                "STARRED" => step.add_flags.push("\\Flagged"),
                folder => step.target = Some(folder.to_owned()),
            }
        }
        for l in &change.remove {
            match l.as_str() {
                "UNREAD" => step.add_flags.push("\\Seen"),
                "STARRED" => step.remove_flags.push("\\Flagged"),
                _ => {}
            }
        }
        // Only the copies in the folders to leave move.
        if step.target.as_ref() == Some(&copy.folder_remote)
            || !change.remove.contains(&copy.folder_remote)
        {
            step.target = None;
        }
        (step.target.is_some() || !step.add_flags.is_empty() || !step.remove_flags.is_empty())
            .then_some(step)
    }
}

impl ImapSync {
    /// Runs everything that is due.
    pub async fn drain(&self) -> Result<Drained, SyncError> {
        outbox::drain(self).await
    }

    async fn folder(&self, remote_id: &str) -> Result<Option<MailFolder>, SyncError> {
        let (account, id) = (self.account(), remote_id.to_owned());
        Ok(self
            .store()
            .read(move |c| cache::mail_folders(c, account))
            .await?
            .into_iter()
            .find(|f| f.remote_id == id))
    }

    /// A folder with a role, created on the server if it is not there.
    async fn need_folder(
        &self,
        imap: &mut Client,
        remote_id: &str,
    ) -> Result<MailFolder, SyncError> {
        if let Some(f) = self.folder(remote_id).await? {
            return Ok(f);
        }
        let listed = imap.list().await?;
        let path = format!(
            "{}{}",
            folders::prefix(&listed),
            encode_utf7(folders::name_to_create(remote_id))
        );
        // It may be there without anyone having noticed.
        if !listed.iter().any(|l| l.raw_name == path) {
            imap.create(&path).await?;
        }
        let account = self.account();
        let id = remote_id.to_owned();
        self.store()
            .write(move |tx| match repo::folder_ids(tx, account)?.get(&id) {
                Some(folder) => cache::set_path(tx, *folder, &path),
                None => Ok(()),
            })
            .await?;
        self.folder(remote_id)
            .await?
            .ok_or_else(|| SyncError::Other(format!("folder {remote_id} not found")))
    }

    /// Reads what arrived in a folder after changing it.
    async fn catch_up(&self, imap: &mut Client, remote_id: &str) -> Result<(), SyncError> {
        if let Some(f) = self.folder(remote_id).await? {
            self.sync_folder(imap, f).await?;
        }
        Ok(())
    }

    // -----------------------------------------------------------------------------------------
    // Flags and moves

    async fn apply(&self, op: &Op, changes: &[Change]) -> Result<(), SyncError> {
        let _busy = self.hold().await;
        let mut imap = self.side().await?;
        let account = self.account();
        let ids: Vec<String> = changes.iter().map(|c| c.id.clone()).collect();
        let copies = self
            .store()
            .read(move |c| {
                ids.iter()
                    .map(|id| cache::copies_of(c, account, id))
                    .collect::<Result<Vec<_>, _>>()
            })
            .await?;
        // Messages with the same thing to do go together.
        let mut steps: BTreeMap<Step, Vec<(u32, usize)>> = BTreeMap::new();
        for (i, (change, copies)) in changes.iter().zip(&copies).enumerate() {
            for copy in copies {
                if let Some(step) = Step::new(change, copy) {
                    steps.entry(step).or_default().push((copy.uid, i));
                }
            }
        }
        let mut refused: BTreeSet<usize> = BTreeSet::new();
        let mut reason = None;
        for (step, messages) in &steps {
            for chunk in messages.chunks(CHUNK) {
                let uids: Vec<u32> = chunk.iter().map(|(uid, _)| *uid).collect();
                match self.run_step(&mut imap, step, &uids).await {
                    Ok(()) => {}
                    Err(SyncError::Imap(e @ ImapError::Refused { .. })) if !e.is_transient() => {
                        reason = Some(e.to_string());
                        refused.extend(chunk.iter().map(|(_, i)| *i));
                    }
                    Err(e) => return Err(e),
                }
            }
        }
        let Some(detail) = reason else { return Ok(()) };
        // Only what was refused goes back.
        let mut partial = op.clone();
        partial.payload = Payload::SetLabels {
            changes: refused.into_iter().map(|i| changes[i].clone()).collect(),
        };
        outbox::give_up(self, partial, detail).await
    }

    async fn run_step(
        &self,
        imap: &mut Client,
        step: &Step,
        uids: &[u32],
    ) -> Result<(), SyncError> {
        let target = match &step.target {
            Some(id) => Some(self.need_folder(imap, id).await?),
            None => None,
        };
        imap.select(&step.path).await?;
        for (add, flags) in [(true, &step.add_flags), (false, &step.remove_flags)] {
            if !flags.is_empty() {
                imap.store_flags(uids, add, &flags.join(" ")).await?;
            }
        }
        self.note_flags(step, uids).await?;
        let Some(target) = target else { return Ok(()) };
        let moved = imap.move_to(uids, &target.path).await?;
        let (from, to, gone) = (step.folder, target.id, uids.to_vec());
        let told = moved.len() == uids.len();
        self.store()
            .write(move |tx| {
                let known = cache::copies_in(tx, from)?;
                if told {
                    for (old, new) in &moved {
                        if let Some((message, flags)) = known.get(old) {
                            cache::put_copy(tx, to, *new, *message, *flags)?;
                        }
                    }
                }
                cache::take_away(tx, from, &gone)
            })
            .await?;
        if !told {
            // The server does not say where they went: look.
            self.catch_up(imap, &target.remote_id).await?;
        }
        Ok(())
    }

    /// The flags just changed on the server, in the cache.
    async fn note_flags(&self, step: &Step, uids: &[u32]) -> Result<(), SyncError> {
        let (step, uids) = (step.clone(), uids.to_vec());
        self.store()
            .write(move |tx| {
                let known = cache::copies_in(tx, step.folder)?;
                for uid in uids {
                    let Some((message, mut flags)) = known.get(&uid).copied() else {
                        continue;
                    };
                    for (list, on) in [(&step.add_flags, true), (&step.remove_flags, false)] {
                        for f in list {
                            match *f {
                                "\\Seen" => flags.seen = on,
                                _ => flags.flagged = on,
                            }
                        }
                    }
                    cache::put_copy(tx, step.folder, uid, message, flags)?;
                }
                Ok(())
            })
            .await?;
        Ok(())
    }

    /// Deletes every copy of a message for good, here and on the server.
    async fn erase(&self, imap: &mut Client, remote: &str) -> Result<(), SyncError> {
        let (account, id) = (self.account(), remote.to_owned());
        let copies = self
            .store()
            .read(move |c| cache::copies_of(c, account, &id))
            .await?;
        for copy in &copies {
            imap.select(&copy.path).await?;
            imap.erase(&[copy.uid]).await?;
        }
        let id = remote.to_owned();
        self.store()
            .write(move |tx| {
                for copy in &copies {
                    cache::take_away(tx, copy.folder, &[copy.uid])?;
                }
                let thread = repo::delete_message(tx, account, &id)?;
                repo::refresh_threads(tx, &thread.into_iter().collect())
            })
            .await?;
        self.emit(SyncEvent::Changed { account });
        Ok(())
    }

    // -----------------------------------------------------------------------------------------
    // Drafts and sending

    async fn upload_draft(&self, id: i64) -> Result<(), SyncError> {
        let account = self.account();
        let Some(draft) = self.store().read(move |c| drafts::get_draft(c, id)).await? else {
            return Ok(());
        };
        if draft.state != "editing" && draft.state != "failed" {
            return Ok(());
        }
        let message_id = compose::message_id(&self.setup().account_email);
        let (mime, _) = outbox::render(self, &draft, &message_id).await?;
        let key = key_of(&mime);
        let _busy = self.hold().await;
        let mut imap = self.side().await?;
        let folder = self.need_folder(&mut imap, "DRAFT").await?;
        imap.append(&folder.path, "\\Draft \\Seen", &mime).await?;
        self.catch_up(&mut imap, "DRAFT").await?;
        // A new version is a new message: what was meant for the old one follows it.
        let old = draft.remote_message_id.clone();
        let (previous, new) = (old.clone(), key.clone());
        let gone = self
            .store()
            .write(move |tx| {
                if let Some(old) = &previous {
                    ops::rename_message(tx, account, old, &new)?;
                }
                if drafts::get_draft(tx, id)?.is_none() {
                    // Discarded while it was being uploaded.
                    ops::enqueue(tx, account, &Payload::DeleteDraft { remote: new }, 0)?;
                    return Ok(true);
                }
                drafts::set_draft_remote(tx, id, Some(&new), Some(&new))?;
                Ok(false)
            })
            .await?;
        if let Some(old) = old.filter(|o| *o != key) {
            self.erase(&mut imap, &old).await?;
        }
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
        let account = self.account();
        let Some(draft) = self.store().read(move |c| drafts::get_draft(c, id)).await? else {
            return Ok(());
        };
        if draft.state != "queued" && draft.state != "sending" {
            return Ok(());
        }
        if started.is_some() {
            // The answer to the last attempt was lost: only the server knows how it ended.
            return if self.is_among_sent(message_id).await? {
                outbox::sent(self, &draft, message_id).await
            } else {
                Err(SmtpError::Uncertain.into())
            };
        }
        self.store()
            .write(move |tx| drafts::set_draft_state(tx, id, "sending", None, None))
            .await?;
        self.emit(SyncEvent::Drafts { account });
        let (mime, _) = outbox::render(self, &draft, message_id).await?;
        let mut smtp = self.open_smtp().await?;
        let result = smtp
            .deliver(
                &self.setup().account_email,
                &recipients(&draft),
                &without_bcc(&mime),
                async {
                    let at = Some(repo::now_ms());
                    if let Err(e) = outbox::mark_started(self, op, id, message_id, at).await {
                        tracing::warn!(account, error = %e, "cannot note the delivery");
                    }
                },
            )
            .await;
        match result {
            Ok(()) => {}
            Err(SmtpError::Uncertain) if self.is_among_sent(message_id).await? => {}
            Err(SmtpError::Uncertain) => return Err(SmtpError::Uncertain.into()),
            Err(e) => {
                // Refused: no doubt about it, the next attempt just sends.
                outbox::mark_started(self, op, id, message_id, None).await?;
                return Err(e.into());
            }
        }
        smtp.quit().await;
        let key = format!("sent-{}", compose::random_id());
        let stored = Payload::StoreSent {
            key: key.clone(),
            message_id: message_id.to_owned(),
        };
        self.store()
            .write(move |tx| {
                drafts::put_blob(tx, &key, &mime)?;
                ops::enqueue(tx, account, &stored, 0)?;
                Ok(())
            })
            .await?;
        outbox::sent(self, &draft, message_id).await
    }

    async fn is_among_sent(&self, message_id: &str) -> Result<bool, SyncError> {
        let _busy = self.hold().await;
        let mut imap = self.side().await?;
        let Some(folder) = self.folder("SENT").await? else {
            return Ok(false);
        };
        imap.examine(&folder.path).await?;
        let found = imap
            .uid_search(&format!(
                "HEADER Message-ID {}",
                super::quote(&format!("<{message_id}>"))
            ))
            .await?;
        Ok(!found.is_empty())
    }

    /// Puts a message that left among the sent ones, unless the server already did.
    async fn store_sent(&self, key: &str, message_id: &str) -> Result<(), SyncError> {
        let blob = key.to_owned();
        let Some(mime) = self
            .store()
            .read(move |c| drafts::get_blob(c, &blob))
            .await?
        else {
            return Ok(());
        };
        if !self.is_among_sent(message_id).await? {
            let _busy = self.hold().await;
            let mut imap = self.side().await?;
            let folder = self.need_folder(&mut imap, "SENT").await?;
            imap.append(&folder.path, "\\Seen", &mime).await?;
            self.catch_up(&mut imap, "SENT").await?;
        }
        let (account, blob) = (self.account(), key.to_owned());
        self.store()
            .write(move |tx| drafts::delete_blob(tx, &blob))
            .await?;
        self.emit(SyncEvent::Changed { account });
        Ok(())
    }

    // -----------------------------------------------------------------------------------------
    // Drafts written elsewhere

    /// The local copy of the draft shown by a cached message, downloading it if needed.
    pub async fn open_draft_message(&self, message: i64) -> Result<i64, SyncError> {
        let account = self.account();
        let known = self
            .store()
            .read(move |c| {
                let Some((_, remote)) = repo::message_remote(c, message)? else {
                    return Ok(None);
                };
                let draft = drafts::draft_of_message(c, account, &remote)?;
                Ok(Some((remote, draft)))
            })
            .await?;
        let (remote, draft) = known.ok_or_else(|| SyncError::Other("draft not found".into()))?;
        if let Some(d) = draft {
            return Ok(d.id);
        }
        let raw = self.raw_message(message).await?;
        self.import(&remote, &raw).await
    }

    async fn import(&self, remote: &str, raw: &[u8]) -> Result<i64, SyncError> {
        let pairs = headers::split(header_block(raw));
        let h = headers::parse(pairs.iter().map(|(n, v)| (n.as_str(), v.as_str())));
        let parsed = MessageParser::default()
            .parse(raw)
            .ok_or_else(|| SyncError::Other("unreadable draft".into()))?;
        let is_html = parsed
            .html_part(0)
            .is_some_and(|p| matches!(p.body, mail_parser::PartType::Html(_)));
        let html = if is_html {
            parsed.body_html(0).unwrap_or_default().into_owned()
        } else {
            paragraphs(&parsed.body_text(0).unwrap_or_default())
        };
        let (body, quote) = split_quote(&html);
        let (mut body, mut quote) = (editable(body), editable(quote));
        let mut files = Vec::new();
        for a in parsed.attachments() {
            let mime = a.content_type().map_or_else(
                || "application/octet-stream".to_owned(),
                |t| format!("{}/{}", t.ctype(), t.subtype().unwrap_or("octet-stream")),
            );
            let record = AttachmentRecord {
                part_id: String::new(),
                remote_id: None,
                filename: a.attachment_name().map(str::to_owned),
                kind: flymail_core::mail::AttachmentKind::Other,
                size_bytes: None,
                content_id: a.content_id().map(str::to_owned),
                is_inline: a.content_id().is_some(),
                mime_type: mime,
            };
            if outbox::shows(&body, &record) || outbox::shows(&quote, &record) {
                body = outbox::embed(&body, &record, a.contents());
                quote = outbox::embed(&quote, &record, a.contents());
                continue;
            }
            let data = a.contents().to_vec();
            let file = File {
                key: compose::random_id(),
                attachment_id: None,
                filename: record.filename.unwrap_or_else(|| "allegato".into()),
                mime: record.mime_type,
                size: i64::try_from(data.len()).unwrap_or(i64::MAX),
            };
            let key = file.key.clone();
            self.store()
                .write(move |tx| drafts::put_blob(tx, &key, &data))
                .await?;
            files.push(file);
        }
        let found = Imported {
            headers: h,
            body,
            quote,
            files,
            remote_draft: remote.to_owned(),
            remote_message: remote.to_owned(),
        };
        outbox::save_imported(Remote::ctx(self), found, None).await
    }
}

fn recipients(draft: &DraftRow) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for a in draft.to.iter().chain(&draft.cc).chain(&draft.bcc) {
        if !out.iter().any(|x| x.eq_ignore_ascii_case(&a.email)) {
            out.push(a.email.clone());
        }
    }
    out
}

fn header_block(raw: &[u8]) -> &[u8] {
    let end = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .map_or(raw.len(), |i| i + 2);
    &raw[..end]
}

/// The identity a message will have once the server gives it back.
fn key_of(mime: &[u8]) -> String {
    message_key(&headers::split(header_block(mime)), "")
}

/// The message to deliver: hidden recipients must not reach the others.
fn without_bcc(mime: &[u8]) -> Vec<u8> {
    let head = header_block(mime);
    let mut out = Vec::with_capacity(mime.len());
    let mut skipping = false;
    for line in head.split_inclusive(|&b| b == b'\n') {
        if !line.starts_with(b" ") && !line.starts_with(b"\t") {
            skipping = line.len() >= 4 && line[..4].eq_ignore_ascii_case(b"bcc:");
        }
        if !skipping {
            out.extend_from_slice(line);
        }
    }
    out.extend_from_slice(&mime[head.len()..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hidden_recipients_stay_hidden() {
        let mime =
            b"To: a@b.it\r\nBCC: x@y.it,\r\n\tz@y.it\r\nSubject: s\r\n\r\nBcc: in the text\r\n";
        assert_eq!(
            without_bcc(mime),
            b"To: a@b.it\r\nSubject: s\r\n\r\nBcc: in the text\r\n"
        );
    }

    #[test]
    fn the_key_does_not_depend_on_folding() {
        let one = b"Message-ID: <a@b>\r\nDate: Thu, 24 Dec 2026 10:00:00 +0100\r\nFrom: x@y.it\r\nSubject: uno\r\n due\r\n\r\n";
        let two = b"Subject: uno due\r\nFrom: x@y.it\r\nDate: Thu, 24 Dec 2026 10:00:00 +0100\r\nMessage-ID: <a@b>\r\nX-Other: 1\r\n\r\n";
        assert_eq!(key_of(one), key_of(two));
        assert_ne!(key_of(one), key_of(b"Message-ID: <a@b>\r\n\r\n"));
    }
}
