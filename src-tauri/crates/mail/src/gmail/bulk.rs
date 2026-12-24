//! Backfill: the whole mailbox, newest messages first (`docs/ARCHITECTURE.md` §4.5).
//!
//! Gmail's API allows about 300 messages a minute, so the history goes through IMAP, which
//! returns hundreds of messages per command and has separate limits. Two stages: headers and
//! previews of everything, then the bodies (for reading and searching offline). Progress is
//! saved after each batch, so closing the app loses nothing. Where IMAP cannot be reached the
//! API does the first stage, slowly.

use std::collections::{BTreeMap, HashMap, HashSet};

use flymail_store::mail as repo;
use mail_parser::{DateTime, MessageParser};
use serde::{Deserialize, Serialize};

use super::api::{Body, Header, Message, Part};
use super::convert::prepare;
use super::sync::{
    GmailSync, SCOPE, Stage, SyncError, SyncEvent, build_body, decode_part, html_to_text, text_part,
};
use crate::headers;
use crate::imap::{Client, Fetched, ImapError, Value, decode_utf7};

/// The first batch is small, so the list fills at once.
const FIRST_CHUNK: usize = 60;
const CHUNK: usize = 250;
const BODY_CHUNK: usize = 40;
/// Text parts larger than this are downloaded only when the message is opened.
const MAX_BODY: i64 = 2 * 1024 * 1024;
/// Bytes of the body read to make the preview shown in lists.
const PREVIEW_PLAIN: usize = 1200;
const PREVIEW_HTML: usize = 16 * 1024;
const STATE: &str = "backfill";
/// Set by a resync: labels of cached messages must be read again.
pub(super) const REFRESH: &str = "backfill_refresh";

const CATEGORIES: [(&str, &str); 4] = [
    ("CATEGORY_SOCIAL", "social"),
    ("CATEGORY_PROMOTIONS", "promotions"),
    ("CATEGORY_UPDATES", "updates"),
    ("CATEGORY_FORUMS", "forums"),
];

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Cursor {
    uid_validity: u32,
    /// UIDs from here up are done.
    below: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct Progress {
    stage: Stage,
    refresh: bool,
    /// Per IMAP mailbox.
    cursors: BTreeMap<String, Cursor>,
    /// API: everything received from here on (milliseconds) is done.
    before: Option<i64>,
}

/// A mailbox to walk: `extra` is the label its messages have by being there.
struct Mailbox {
    name: String,
    extra: Option<&'static str>,
    uid_validity: u32,
    /// Newest first.
    uids: Vec<u32>,
}

impl GmailSync {
    async fn load_progress(&self) -> Result<Progress, SyncError> {
        let account = self.account;
        let (saved, refresh) = self
            .store
            .read(move |c| {
                Ok((
                    repo::sync_state_get(c, account, SCOPE, STATE)?,
                    repo::sync_state_get(c, account, SCOPE, REFRESH)?,
                ))
            })
            .await?;
        if refresh.as_deref() == Some("true") {
            let progress = Progress {
                refresh: true,
                ..Progress::default()
            };
            let json = serde_json::to_string(&progress).unwrap_or_default();
            self.store
                .write(move |tx| {
                    repo::sync_state_set(tx, account, SCOPE, STATE, &json)?;
                    repo::sync_state_set(tx, account, SCOPE, REFRESH, "false")
                })
                .await?;
            return Ok(progress);
        }
        Ok(saved
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default())
    }

    async fn save_progress(&self, progress: &Progress) -> Result<(), SyncError> {
        let account = self.account;
        let json = serde_json::to_string(progress).unwrap_or_default();
        self.store
            .write(move |tx| repo::sync_state_set(tx, account, SCOPE, STATE, &json))
            .await?;
        Ok(())
    }

    /// Downloads what is still missing of the account's history. Returns at once when
    /// everything is here. After an error, call it again: it resumes where it stopped.
    ///
    /// `avoid_imap` uses the API only, for networks where IMAP keeps failing.
    pub async fn backfill(&self, avoid_imap: bool) -> Result<(), SyncError> {
        let mut progress = self.load_progress().await?;
        if progress.stage == Stage::Done {
            return Ok(());
        }
        if !avoid_imap {
            match self.open_imap().await {
                Ok(mut imap) => {
                    let result = self.backfill_imap(&mut imap, &mut progress).await;
                    if result.is_ok() {
                        imap.logout().await;
                    }
                    self.emit(SyncEvent::Idle {
                        account: self.account,
                    });
                    return result;
                }
                Err(SyncError::Imap(e)) => {
                    tracing::info!(account = self.account, error = %e, "IMAP unavailable: using the API");
                }
                Err(e) => return Err(e),
            }
        }
        let result = if progress.stage == Stage::Headers {
            self.backfill_api(&mut progress).await
        } else {
            // Bodies would take the whole API quota: they come when messages are opened.
            Ok(())
        };
        self.emit(SyncEvent::Idle {
            account: self.account,
        });
        result
    }

    async fn open_imap(&self) -> Result<Client, SyncError> {
        let Some(target) = &self.imap else {
            return Err(ImapError::Network("not configured".into()).into());
        };
        let tokens = self.client.tokens();
        let mut renewed = false;
        loop {
            let token = tokens
                .access_token()
                .await
                .map_err(super::api::GmailError::from)?;
            let mut client = Client::connect(target).await?;
            match client
                .login_oauth(&self.account_email, token.secret())
                .await
            {
                Ok(()) => return Ok(client),
                Err(ImapError::Refused { .. }) if !renewed => {
                    renewed = true;
                    tokens.invalidate().await;
                }
                Err(e) => return Err(e.into()),
            }
        }
    }

    async fn mailboxes(&self, imap: &mut Client) -> Result<Vec<Mailbox>, SyncError> {
        let listed = imap.list().await?;
        let mut out = Vec::new();
        for (attribute, extra) in [
            ("\\All", None),
            ("\\Trash", Some("TRASH")),
            ("\\Junk", Some("SPAM")),
        ] {
            let Some(found) = listed.iter().find(|m| {
                m.attributes
                    .iter()
                    .any(|a| a.eq_ignore_ascii_case(attribute))
            }) else {
                // Users can hide these folders from IMAP in Gmail's settings.
                if extra.is_none() {
                    return Err(ImapError::Refused {
                        command: "LIST".into(),
                        text: "All Mail is hidden from IMAP".into(),
                    }
                    .into());
                }
                continue;
            };
            let opened = imap.examine(&found.raw_name).await?;
            let mut uids = if opened.exists == 0 {
                Vec::new()
            } else {
                imap.uid_search("ALL").await?
            };
            uids.sort_unstable_by(|a, b| b.cmp(a));
            out.push(Mailbox {
                name: found.raw_name.clone(),
                extra,
                uid_validity: opened.uid_validity,
                uids,
            });
        }
        Ok(out)
    }

    async fn backfill_imap(
        &self,
        imap: &mut Client,
        progress: &mut Progress,
    ) -> Result<(), SyncError> {
        let mailboxes = match self.mailboxes(imap).await {
            Err(SyncError::Imap(ImapError::Refused { text, .. }))
                if progress.stage == Stage::Headers =>
            {
                tracing::info!(account = self.account, reason = %text, "IMAP incomplete: using the API");
                return self.backfill_api(progress).await;
            }
            other => other?,
        };
        if progress.stage == Stage::Headers {
            self.walk(imap, &mailboxes, progress).await?;
            progress.stage = Stage::Bodies;
            progress.cursors.clear();
            self.save_progress(progress).await?;
            tracing::info!(account = self.account, "all headers downloaded");
        }
        self.walk(imap, &mailboxes, progress).await?;
        progress.stage = Stage::Done;
        self.save_progress(progress).await?;
        tracing::info!(account = self.account, "whole mailbox downloaded");
        Ok(())
    }

    /// Goes through every mailbox from the newest message to the oldest, for the current stage.
    async fn walk(
        &self,
        imap: &mut Client,
        mailboxes: &[Mailbox],
        progress: &mut Progress,
    ) -> Result<(), SyncError> {
        let account = self.account;
        let stage = progress.stage;
        let total: usize = mailboxes.iter().map(|m| m.uids.len()).sum();
        let mut done = 0;
        for mailbox in mailboxes {
            let below = progress
                .cursors
                .get(&mailbox.name)
                .filter(|c| c.uid_validity == mailbox.uid_validity)
                .map_or(u32::MAX, |c| c.below);
            let todo: Vec<u32> = mailbox
                .uids
                .iter()
                .copied()
                .filter(|u| *u < below)
                .collect();
            done += mailbox.uids.len() - todo.len();
            if todo.is_empty() {
                continue;
            }
            imap.examine(&mailbox.name).await?;
            let names = Names::load(self, imap, mailbox, stage).await?;
            let mut rest = todo.as_slice();
            let mut size = if stage == Stage::Bodies {
                BODY_CHUNK
            } else {
                FIRST_CHUNK
            };
            while !rest.is_empty() {
                self.emit(SyncEvent::Progress {
                    account,
                    stage,
                    done: done as u64,
                    total: total as u64,
                });
                let (chunk, tail) = rest.split_at(size.min(rest.len()));
                if stage == Stage::Bodies {
                    self.bodies_chunk(imap, chunk).await?;
                } else {
                    self.headers_chunk(imap, chunk, &names, progress.refresh)
                        .await?;
                    size = CHUNK;
                    self.emit(SyncEvent::Changed { account });
                }
                done += chunk.len();
                rest = tail;
                progress.cursors.insert(
                    mailbox.name.clone(),
                    Cursor {
                        uid_validity: mailbox.uid_validity,
                        below: chunk.last().copied().unwrap_or(0),
                    },
                );
                self.save_progress(progress).await?;
            }
        }
        Ok(())
    }

    /// Remote id of each UID of the chunk.
    async fn remote_ids(
        &self,
        imap: &mut Client,
        chunk: &[u32],
    ) -> Result<Vec<(u32, String)>, SyncError> {
        Ok(imap
            .uid_fetch(chunk, "UID X-GM-MSGID")
            .await?
            .iter()
            .filter_map(|f| Some((f.uid, hex_id(f, "X-GM-MSGID")?)))
            .collect())
    }

    async fn headers_chunk(
        &self,
        imap: &mut Client,
        chunk: &[u32],
        names: &Names,
        refresh: bool,
    ) -> Result<(), SyncError> {
        let account = self.account;
        let ids = self.remote_ids(imap, chunk).await?;
        let remote: Vec<String> = ids.iter().map(|(_, id)| id.clone()).collect();
        let cached = self
            .store
            .read(move |c| repo::cached_ids(c, account, &remote))
            .await?;
        let (old, new): (Vec<_>, Vec<_>) = ids.into_iter().partition(|(_, id)| cached.contains(id));
        if refresh {
            let uids: Vec<u32> = old.iter().map(|(uid, _)| *uid).collect();
            let labels = imap
                .uid_fetch(&uids, "UID X-GM-MSGID X-GM-LABELS FLAGS")
                .await?
                .iter()
                .filter_map(|f| Some((hex_id(f, "X-GM-MSGID")?, names.labels(f))))
                .collect();
            self.apply_labels(labels).await?;
        }
        let uids: Vec<u32> = new.iter().map(|(uid, _)| *uid).collect();
        let items = format!(
            "UID X-GM-MSGID X-GM-THRID X-GM-LABELS FLAGS INTERNALDATE RFC822.SIZE BODYSTRUCTURE \
             BODY.PEEK[HEADER.FIELDS ({})]",
            headers::WANTED.join(" ")
        );
        let messages: Vec<(u32, Message)> = imap
            .uid_fetch(&uids, &items)
            .await?
            .iter()
            .filter_map(|f| Some((f.uid, message(f, names.labels(f))?)))
            .collect();
        let mut previews = previews(imap, &messages).await?;
        let prepared = messages
            .iter()
            .filter_map(|(uid, m)| {
                let mut p = prepare(m)?;
                p.record.snippet = previews.remove(uid).unwrap_or_default();
                Some(p)
            })
            .collect();
        self.write_batch(prepared).await
    }

    async fn bodies_chunk(&self, imap: &mut Client, chunk: &[u32]) -> Result<(), SyncError> {
        let account = self.account;
        let ids = self.remote_ids(imap, chunk).await?;
        let remote: Vec<String> = ids.iter().map(|(_, id)| id.clone()).collect();
        let missing = self
            .store
            .read(move |c| repo::cached_without_body(c, account, &remote))
            .await?;
        let todo: HashMap<u32, i64> = ids
            .iter()
            .filter_map(|(uid, id)| Some((*uid, *missing.get(id)?)))
            .collect();
        let uids: Vec<u32> = todo.keys().copied().collect();
        // Messages with the same layout are fetched together.
        let mut layouts: BTreeMap<(Option<TextPart>, Option<TextPart>), Vec<u32>> = BTreeMap::new();
        for f in imap.uid_fetch(&uids, "UID BODYSTRUCTURE").await? {
            let Some(payload) = f.get("BODYSTRUCTURE").and_then(Value::list).map(structure) else {
                continue;
            };
            let html = text_part(&payload, "text/html").map(TextPart::new);
            let plain = text_part(&payload, "text/plain").map(TextPart::new);
            if [&html, &plain]
                .into_iter()
                .flatten()
                .all(|p| p.size <= MAX_BODY)
            {
                layouts
                    .entry((
                        html.map(TextPart::without_size),
                        plain.map(TextPart::without_size),
                    ))
                    .or_default()
                    .push(f.uid);
            }
        }
        for ((html, plain), uids) in layouts {
            let sections: Vec<String> = [&html, &plain]
                .into_iter()
                .flatten()
                .map(|p| format!("BODY.PEEK[{}]", p.section))
                .collect();
            let fetched = imap
                .uid_fetch(&uids, &format!("UID {}", sections.join(" ")))
                .await?;
            let raw: Vec<_> = fetched
                .iter()
                .filter_map(|f| {
                    let bytes = |p: &Option<TextPart>| {
                        p.as_ref()
                            .and_then(|p| f.section(&p.section))
                            .map(<[u8]>::to_vec)
                    };
                    Some((*todo.get(&f.uid)?, bytes(&html), bytes(&plain)))
                })
                .collect();
            // Sanitizing is CPU work: keep it off the async threads.
            let bodies = tokio::task::spawn_blocking(move || {
                raw.into_iter()
                    .map(|(id, h, p)| {
                        let h = h.zip(html.as_ref()).map(|(b, part)| part.decode(&b, true));
                        let p = p
                            .zip(plain.as_ref())
                            .map(|(b, part)| part.decode(&b, false));
                        (id, build_body(id, h.as_deref(), p.as_deref()))
                    })
                    .collect::<Vec<_>>()
            })
            .await
            .map_err(|e| SyncError::Other(e.to_string()))?;
            self.store
                .write(move |tx| {
                    let mut threads = std::collections::BTreeSet::new();
                    for (id, body) in &bodies {
                        repo::save_body(tx, *id, body)?;
                        let text = body.text_plain.as_deref().unwrap_or_default();
                        threads.extend(repo::fill_snippet(tx, *id, &shorten(text))?);
                    }
                    repo::refresh_threads(tx, &threads)
                })
                .await?;
        }
        Ok(())
    }

    /// The first stage through the API.
    async fn backfill_api(&self, progress: &mut Progress) -> Result<(), SyncError> {
        let account = self.account;
        let total = self.client.profile().await?.messages_total.unwrap_or(0);
        let query = progress
            .before
            .map(|ms| format!("before:{}", ms / 1000 + 1))
            .unwrap_or_default();
        let mut page: Option<String> = None;
        loop {
            let list = self
                .client
                .list_messages(&query, page.as_deref(), true)
                .await?;
            let ids: Vec<String> = list
                .messages
                .unwrap_or_default()
                .into_iter()
                .map(|m| m.id)
                .collect();
            for chunk in ids.chunks(50) {
                let done = self
                    .store
                    .read(move |c| repo::count_messages(c, account))
                    .await?;
                self.emit(SyncEvent::Progress {
                    account,
                    stage: Stage::Headers,
                    done: u64::try_from(done.min(total)).unwrap_or(0),
                    total: u64::try_from(total).unwrap_or(0),
                });
                let chunk = chunk.to_vec();
                let cached = {
                    let ids = chunk.clone();
                    self.store
                        .read(move |c| repo::cached_ids(c, account, &ids))
                        .await?
                };
                if progress.refresh {
                    self.refresh_cached_labels(cached.iter().cloned().collect())
                        .await?;
                }
                let new: Vec<String> = chunk
                    .iter()
                    .filter(|id| !cached.contains(*id))
                    .cloned()
                    .collect();
                let changed = !new.is_empty();
                self.download(new).await?;
                if let Some(oldest) = self
                    .store
                    .read(move |c| repo::oldest_received(c, account, &chunk))
                    .await?
                {
                    progress.before = Some(progress.before.map_or(oldest, |b| b.min(oldest)));
                }
                self.save_progress(progress).await?;
                if changed {
                    self.emit(SyncEvent::Changed { account });
                }
            }
            match list.next_page_token {
                Some(token) => page = Some(token),
                None => break,
            }
        }
        progress.stage = Stage::Bodies;
        progress.cursors.clear();
        self.save_progress(progress).await
    }
}

/// What is needed to turn IMAP flags and label names into Gmail label ids.
struct Names {
    user: HashMap<String, String>,
    extra: Option<&'static str>,
    categories: Vec<(&'static str, HashSet<u32>)>,
}

impl Names {
    async fn load(
        sync: &GmailSync,
        imap: &mut Client,
        mailbox: &Mailbox,
        stage: Stage,
    ) -> Result<Self, SyncError> {
        let account = sync.account;
        let mut names = Self {
            user: HashMap::new(),
            extra: mailbox.extra,
            categories: Vec::new(),
        };
        if stage != Stage::Headers {
            return Ok(names);
        }
        names.user = sync
            .store
            .read(move |c| repo::user_labels(c, account))
            .await?;
        if mailbox.extra.is_none() {
            // `X-GM-LABELS` leaves the inbox tabs out; Gmail's own search knows them.
            for (label, tab) in CATEGORIES {
                match imap
                    .uid_search(&format!("X-GM-RAW \"category:{tab}\""))
                    .await
                {
                    Ok(uids) => names.categories.push((label, uids.into_iter().collect())),
                    Err(ImapError::Refused { .. }) => {}
                    Err(e) => return Err(e.into()),
                }
            }
        }
        Ok(names)
    }

    fn labels(&self, f: &Fetched) -> Vec<String> {
        let texts = |name: &str| -> Vec<String> {
            f.get(name)
                .and_then(Value::list)
                .into_iter()
                .flatten()
                .filter_map(Value::text)
                .collect()
        };
        let mut out: Vec<String> = Vec::new();
        for label in texts("X-GM-LABELS") {
            let id = match label.to_ascii_lowercase().as_str() {
                "\\inbox" => Some("INBOX".to_owned()),
                "\\sent" => Some("SENT".to_owned()),
                "\\important" => Some("IMPORTANT".to_owned()),
                "\\starred" => Some("STARRED".to_owned()),
                "\\draft" | "\\drafts" => Some("DRAFT".to_owned()),
                _ => self.user.get(&decode_utf7(&label)).cloned(),
            };
            out.extend(id);
        }
        let flags = texts("FLAGS");
        let has = |flag: &str| flags.iter().any(|x| x.eq_ignore_ascii_case(flag));
        if !has("\\Seen") {
            out.push("UNREAD".into());
        }
        if has("\\Flagged") {
            out.push("STARRED".into());
        }
        out.extend(self.extra.map(str::to_owned));
        for (label, uids) in &self.categories {
            if uids.contains(&f.uid) {
                out.push((*label).to_owned());
            }
        }
        out.sort_unstable();
        out.dedup();
        out
    }
}

/// Gmail's ids are decimal in IMAP and hexadecimal in the API.
fn hex_id(f: &Fetched, attribute: &str) -> Option<String> {
    Some(format!("{:x}", f.get(attribute)?.number()?))
}

/// A `FETCH` answer in the shape of the API's, so both follow the same path from here on.
fn message(f: &Fetched, labels: Vec<String>) -> Option<Message> {
    // `17-Jul-2026 02:44:25 -0700`
    let date = f.get("INTERNALDATE")?.text()?.replacen('-', " ", 2);
    let at = DateTime::parse_rfc822(date.trim())?.to_timestamp() * 1000;
    let mut payload = f
        .get("BODYSTRUCTURE")
        .and_then(Value::list)
        .map(structure)
        .unwrap_or_default();
    let mut top: Vec<Header> = headers::split(f.header_fields().unwrap_or_default())
        .into_iter()
        .map(|(name, value)| Header { name, value })
        .collect();
    // The structure's own headers (transfer encoding, disposition) of a one-part message.
    for h in payload.headers.take().unwrap_or_default() {
        if !top.iter().any(|t| t.name.eq_ignore_ascii_case(&h.name)) {
            top.push(h);
        }
    }
    payload.headers = Some(top);
    Some(Message {
        id: hex_id(f, "X-GM-MSGID")?,
        thread_id: hex_id(f, "X-GM-THRID"),
        label_ids: Some(labels),
        snippet: None,
        history_id: None,
        internal_date: Some(at.to_string()),
        size_estimate: f
            .get("RFC822.SIZE")
            .and_then(Value::number)
            .and_then(|n| i64::try_from(n).ok()),
        payload: Some(payload),
    })
}

/// `BODYSTRUCTURE` as the API's part tree, with the API's part numbers (from zero).
fn structure(value: &[Value]) -> Part {
    fn build(value: &[Value], id: String, depth: usize) -> Part {
        if matches!(value.first(), Some(Value::List(_))) {
            let children: Vec<&[Value]> = value.iter().map_while(Value::list).collect();
            let subtype = value
                .get(children.len())
                .and_then(Value::text)
                .unwrap_or_else(|| "mixed".into());
            let parts = if depth > 20 {
                Vec::new()
            } else {
                children
                    .iter()
                    .enumerate()
                    .map(|(i, child)| {
                        let child_id = if id.is_empty() {
                            i.to_string()
                        } else {
                            format!("{id}.{i}")
                        };
                        build(child, child_id, depth + 1)
                    })
                    .collect()
            };
            return Part {
                part_id: Some(id),
                mime_type: Some(format!("multipart/{}", subtype.to_lowercase())),
                parts: Some(parts),
                ..Part::default()
            };
        }
        let text = |i: usize| value.get(i).and_then(Value::text);
        let mime = format!(
            "{}/{}",
            text(0).unwrap_or_else(|| "application".into()),
            text(1).unwrap_or_else(|| "octet-stream".into())
        )
        .to_lowercase();
        let type_params = params(value.get(2));
        // Its position depends on the type: look for the only list that starts with a word
        // and holds parameters.
        let disposition = value.iter().skip(7).find_map(|v| {
            let list = v.list()?;
            let kind = list.first()?.text()?.to_lowercase();
            matches!(kind.as_str(), "attachment" | "inline").then(|| (kind, params(list.get(1))))
        });
        let mut headers = vec![header("Content-Type", mime.clone(), &type_params)];
        if let Some(id) = text(3) {
            headers.push(header("Content-ID", id, &[]));
        }
        if let Some(encoding) = text(5) {
            headers.push(header("Content-Transfer-Encoding", encoding, &[]));
        }
        let mut filename = file_name(&type_params, "name");
        if let Some((kind, disposition_params)) = disposition {
            filename = file_name(&disposition_params, "filename").or(filename);
            headers.push(header("Content-Disposition", kind, &disposition_params));
        }
        if filename.is_none() && mime == "message/rfc822" {
            filename = Some("messaggio.eml".into());
        }
        Part {
            part_id: Some(id),
            mime_type: Some(mime),
            filename: Some(filename.unwrap_or_default()),
            headers: Some(headers),
            body: Some(Body {
                attachment_id: None,
                size: value
                    .get(6)
                    .and_then(Value::number)
                    .and_then(|n| i64::try_from(n).ok()),
                data: None,
            }),
            parts: None,
        }
    }
    build(value, String::new(), 0)
}

fn params(value: Option<&Value>) -> Vec<(String, String)> {
    value
        .and_then(Value::list)
        .unwrap_or_default()
        .chunks_exact(2)
        .filter_map(|p| Some((p[0].text()?.to_lowercase(), p[1].text()?)))
        .collect()
}

fn header(name: &str, value: String, params: &[(String, String)]) -> Header {
    let mut value = value;
    for (k, v) in params {
        value.push_str("; ");
        value.push_str(k);
        if k.ends_with('*') {
            value.push('=');
            value.push_str(v);
        } else {
            value.push_str("=\"");
            value.push_str(&v.replace('\\', "\\\\").replace('"', "\\\""));
            value.push('"');
        }
    }
    Header {
        name: name.into(),
        value: value.replace(['\r', '\n'], " "),
    }
}

/// The file name in the parameters: plain, RFC 2231 (`filename*0*=…`) or with encoded words.
fn file_name(params: &[(String, String)], key: &str) -> Option<String> {
    if !params.iter().any(|(k, _)| k.starts_with(key)) {
        return None;
    }
    let h = header("Content-Disposition", "attachment".into(), params);
    let raw = format!("{}: {}\r\n\r\n", h.name, h.value);
    let parsed = MessageParser::default().parse_headers(raw.as_bytes())?;
    let name = parsed
        .header("Content-Disposition")?
        .as_content_type()?
        .attribute(key)?
        .to_owned();
    let name = if name.contains("=?") {
        headers::parse([("Subject", name.as_str())]).subject
    } else {
        name
    };
    let name = name.trim().to_owned();
    (!name.is_empty()).then_some(name)
}

/// Where a text part is and how to decode it.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct TextPart {
    section: String,
    content_type: String,
    encoding: String,
    size: i64,
}

impl TextPart {
    fn new(part: &Part) -> Self {
        Self {
            section: section(part.part_id.as_deref().unwrap_or_default()),
            content_type: part
                .header("Content-Type")
                .map_or_else(|| part.mime(), str::to_owned),
            encoding: part
                .header("Content-Transfer-Encoding")
                .unwrap_or("7bit")
                .to_lowercase(),
            size: part.body.as_ref().and_then(|b| b.size).unwrap_or(0),
        }
    }

    /// Parts that differ only by size can be fetched and decoded together.
    fn without_size(self) -> Self {
        Self { size: 0, ..self }
    }

    fn decode(&self, bytes: &[u8], html: bool) -> String {
        decode_part(&self.content_type, &self.encoding, bytes, html)
    }
}

/// IMAP section of an API part: `""` → `1`, `0.1` → `1.2`.
fn section(part_id: &str) -> String {
    if part_id.is_empty() {
        return "1".into();
    }
    part_id
        .split('.')
        .map(|n| (n.parse::<u32>().unwrap_or(0) + 1).to_string())
        .collect::<Vec<_>>()
        .join(".")
}

/// The first words of each message, by UID.
async fn previews(
    imap: &mut Client,
    messages: &[(u32, Message)],
) -> Result<HashMap<u32, String>, SyncError> {
    let mut groups: BTreeMap<(TextPart, bool), Vec<u32>> = BTreeMap::new();
    for (uid, m) in messages {
        let Some(payload) = &m.payload else { continue };
        let part = text_part(payload, "text/plain")
            .filter(|p| p.body.as_ref().and_then(|b| b.size).unwrap_or(0) > 0)
            .map(|p| (TextPart::new(p).without_size(), false))
            .or_else(|| {
                text_part(payload, "text/html").map(|p| (TextPart::new(p).without_size(), true))
            });
        if let Some(part) = part {
            groups.entry(part).or_default().push(*uid);
        }
    }
    let mut out = HashMap::new();
    for ((part, html), uids) in groups {
        let limit = if html { PREVIEW_HTML } else { PREVIEW_PLAIN };
        let items = format!("UID BODY.PEEK[{}]<0.{limit}>", part.section);
        for f in imap.uid_fetch(&uids, &items).await? {
            let Some(bytes) = f.section(&part.section) else {
                continue;
            };
            let text = part.decode(whole_units(bytes, &part.encoding), html);
            let text = if html {
                html_to_text(cut_style(&text))
            } else {
                text
            };
            out.insert(f.uid, shorten(&text));
        }
    }
    Ok(out)
}

/// Drops an encoded character cut in half by the partial fetch.
fn whole_units<'a>(bytes: &'a [u8], encoding: &str) -> &'a [u8] {
    if encoding == "base64" {
        let mut symbols = 0;
        let mut end = 0;
        for (i, b) in bytes.iter().enumerate() {
            if !b.is_ascii_whitespace() {
                symbols += 1;
                if symbols % 4 == 0 {
                    end = i + 1;
                }
            }
        }
        &bytes[..end]
    } else if encoding == "quoted-printable" {
        let tail = bytes.len().saturating_sub(2);
        match bytes[tail..].iter().position(|b| *b == b'=') {
            Some(i) => &bytes[..tail + i],
            None => bytes,
        }
    } else {
        bytes
    }
}

/// Without its end, a style sheet would be read as text.
fn cut_style(html: &str) -> &str {
    let lower = html.to_ascii_lowercase();
    match lower.rfind("<style") {
        Some(start) if !lower[start..].contains("</style") => &html[..start],
        _ => html,
    }
}

/// One line of at most 200 characters.
fn shorten(text: &str) -> String {
    let mut out = String::new();
    let mut count = 0;
    for word in text.split_whitespace() {
        let word = word.trim_matches(|c: char| {
            c == '\u{fffd}'
                || c == '\u{feff}'
                || ('\u{200b}'..='\u{200f}').contains(&c)
                || c == '\u{34f}'
        });
        if word.is_empty() {
            continue;
        }
        if count > 0 {
            out.push(' ');
            count += 1;
        }
        for c in word.chars() {
            if count >= 200 {
                return out;
            }
            out.push(c);
            count += 1;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::imap::value::parse;

    fn tree(raw: &str) -> Part {
        structure(parse(raw.as_bytes())[0].list().unwrap())
    }

    #[test]
    fn converts_body_structures() {
        let p = tree(
            "(((\"TEXT\" \"PLAIN\" (\"CHARSET\" \"utf-8\") NIL NIL \"QUOTED-PRINTABLE\" 12 1 NIL NIL NIL)\
             (\"TEXT\" \"HTML\" (\"CHARSET\" \"utf-8\") NIL NIL \"BASE64\" 90 2 NIL NIL NIL) \
             \"ALTERNATIVE\" (\"BOUNDARY\" \"x\") NIL NIL)\
             (\"IMAGE\" \"PNG\" (\"NAME\" \"logo.png\") \"<logo@x>\" NIL \"BASE64\" 500 NIL (\"INLINE\" (\"FILENAME\" \"logo.png\")) NIL)\
             (\"APPLICATION\" \"PDF\" NIL NIL NIL \"BASE64\" 9000 NIL (\"ATTACHMENT\" (\"FILENAME\" \"=?UTF-8?Q?Universit=C3=A0.pdf?=\")) NIL) \
             \"MIXED\" (\"BOUNDARY\" \"y\") NIL NIL)",
        );
        assert_eq!(p.mime(), "multipart/mixed");
        let html = text_part(&p, "text/html").unwrap();
        assert_eq!(html.part_id.as_deref(), Some("0.1"));
        assert_eq!(TextPart::new(html).section, "1.2");
        let files = super::super::convert::attachments(&p);
        assert_eq!(files.len(), 2);
        assert!(files[0].is_inline);
        assert_eq!(files[0].content_id.as_deref(), Some("logo@x"));
        assert_eq!(files[1].filename.as_deref(), Some("Università.pdf"));
        assert_eq!(
            (files[1].part_id.as_str(), files[1].size_bytes),
            ("2", Some(9000))
        );
    }

    #[test]
    fn a_single_part_message_is_section_one() {
        let p = tree("(\"text\" \"plain\" NIL NIL NIL \"7BIT\" 5 1)");
        assert_eq!(p.part_id.as_deref(), Some(""));
        assert_eq!(section(""), "1");
        assert!(text_part(&p, "text/plain").is_some());
    }

    #[test]
    fn previews_survive_truncation() {
        assert_eq!(whole_units(b"Y2lh\r\nbyB", "base64"), b"Y2lh");
        assert_eq!(whole_units(b"citt=C3=A", "quoted-printable"), b"citt=C3");
        assert_eq!(cut_style("<p>Ciao</p><style>a{"), "<p>Ciao</p>");
        assert_eq!(shorten("  a \n\u{200b} b\t c "), "a b c");
        assert_eq!(shorten(&"è".repeat(300)).chars().count(), 200);
    }
}
