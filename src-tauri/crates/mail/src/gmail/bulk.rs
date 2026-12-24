//! Backfill: the whole mailbox, newest messages first (`docs/ARCHITECTURE.md` §4.5).
//!
//! Gmail's API allows about 300 messages a minute, so the history goes through IMAP, which
//! returns hundreds of messages per command and has separate limits. Two stages: headers and
//! previews of everything, then the bodies (for reading and searching offline). Progress is
//! saved after each batch, so closing the app loses nothing. Where IMAP cannot be reached the
//! API does the first stage, slowly.

use std::collections::{BTreeMap, HashMap, HashSet};

use flymail_store::mail as repo;
use serde::{Deserialize, Serialize};

use super::api::Message;
use super::convert::prepare;
use super::sync::{GmailSync, SCOPE};
use crate::headers;
use crate::imap::content::{self, message, previews};
use crate::imap::{Client, Fetched, ImapError, Value, decode_utf7};
use crate::sync::{Stage, SyncError, SyncEvent};

/// The first batch is small, so the list fills at once.
const FIRST_CHUNK: usize = 60;
const CHUNK: usize = 250;
const BODY_CHUNK: usize = 40;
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
            .filter_map(|f| {
                let id = hex_id(f, "X-GM-MSGID")?;
                let thread = hex_id(f, "X-GM-THRID");
                Some((f.uid, message(f, id, thread, names.labels(f))?))
            })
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
        let todo: BTreeMap<u32, i64> = ids
            .iter()
            .filter_map(|(uid, id)| Some((*uid, *missing.get(id)?)))
            .collect();
        let bodies = content::bodies(imap, &todo, content::MAX_BODY).await?;
        content::store_bodies(&self.store, bodies).await?;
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
