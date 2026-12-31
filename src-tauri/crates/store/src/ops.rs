//! Operation queue (`docs/ARCHITECTURE.md` §4.5): each change to the mailbox is applied to the
//! cache and queued for the server in one transaction, so the interface answers at once and
//! nothing is lost offline.
//!
//! Every action on messages is a change of Gmail labels, saved message by message as what was
//! really added and removed. That makes undo and rollback the same thing: the opposite change.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use rusqlite::{Connection, OptionalExtension, Row, Transaction, params};
use serde::{Deserialize, Serialize};

use crate::StoreError;
use crate::mail::{self, now_ms};
use crate::snooze::Dealt;

type Result<T> = std::result::Result<T, StoreError>;

/// Synthetic label of the messages outside Trash and Spam.
const ALL_MAIL: &str = "__ALL__";

/// What the user (or an agent) does to conversations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    Archive,
    Trash,
    Spam,
    /// Out of Trash, Spam or the archive, back to the inbox.
    ToInbox,
    Read,
    Unread,
    Star,
    Unstar,
    /// The time of "Ricorda dopo" has come: unread again, and in the inbox wherever it was.
    Remind,
    /// Adds the label and leaves the inbox.
    MoveTo(String),
    AddLabel(String),
    RemoveLabel(String),
}

/// The change of one message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Change {
    /// Gmail message id.
    pub id: String,
    pub add: Vec<String>,
    pub remove: Vec<String>,
    /// Gmail draft id, for drafts known here: their message id changes at every save, so it may
    /// be out of date when the operation runs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub draft: Option<String>,
}

impl Change {
    fn reversed(&self) -> Self {
        Self {
            id: self.id.clone(),
            add: self.remove.clone(),
            remove: self.add.clone(),
            draft: self.draft.clone(),
        }
    }

    /// The labels after this change.
    pub fn apply(&self, labels: &mut Vec<String>) {
        labels.retain(|l| !self.remove.contains(l));
        for l in &self.add {
            if !labels.contains(l) {
                labels.push(l.clone());
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Payload {
    SetLabels {
        changes: Vec<Change>,
    },
    SaveDraft {
        draft: i64,
    },
    DeleteDraft {
        remote: String,
    },
    /// Deletes messages for good.
    Erase {
        messages: Vec<String>,
    },
    /// IMAP: puts a message that left among the sent ones. Its text is in the blob `key`.
    StoreSent {
        key: String,
        message_id: String,
    },
    Send {
        draft: i64,
        /// `Message-ID` of the message, the same at every attempt.
        message_id: String,
        /// When the request to send left (milliseconds): if its answer is lost, it must not be
        /// repeated blindly.
        started: Option<i64>,
    },
}

impl Payload {
    fn kind(&self) -> &'static str {
        match self {
            Self::SetLabels { .. } => "set_labels",
            Self::SaveDraft { .. } => "save_draft",
            Self::DeleteDraft { .. } => "delete_draft",
            Self::Erase { .. } => "delete_permanently",
            Self::StoreSent { .. } => "store_sent",
            Self::Send { .. } => "send",
        }
    }

    fn target(&self) -> String {
        match self {
            Self::SetLabels { .. } | Self::Erase { .. } => "labels".into(),
            Self::SaveDraft { draft } | Self::Send { draft, .. } => format!("draft:{draft}"),
            Self::DeleteDraft { remote } => format!("remote-draft:{remote}"),
            Self::StoreSent { key, .. } => format!("sent:{key}"),
        }
    }
}

#[derive(Debug, Clone)]
pub struct Op {
    pub id: i64,
    pub account_id: i64,
    pub payload: Payload,
    pub state: String,
    pub not_before: i64,
    pub attempts: u32,
}

/// Adds an operation; it runs after `not_before` (milliseconds).
pub fn enqueue(
    tx: &Transaction<'_>,
    account: i64,
    payload: &Payload,
    not_before: i64,
) -> Result<i64> {
    let now = now_ms();
    tx.execute(
        "INSERT INTO pending_ops (account_id, kind, target_key, payload, origin, not_before,
                                  created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, 'user', ?5, ?6, ?6)",
        params![
            account,
            payload.kind(),
            payload.target(),
            serde_json::to_string(payload)?,
            not_before,
            now
        ],
    )?;
    Ok(tx.last_insert_rowid())
}

fn op_from_row(r: &Row<'_>) -> rusqlite::Result<(Op, String)> {
    Ok((
        Op {
            id: r.get(0)?,
            account_id: r.get(1)?,
            payload: Payload::SetLabels {
                changes: Vec::new(),
            },
            state: r.get(3)?,
            not_before: r.get(4)?,
            attempts: r.get(5)?,
        },
        r.get(2)?,
    ))
}

const COLUMNS: &str = "id, account_id, payload, state, not_before, attempts";

fn parse((mut op, json): (Op, String)) -> Result<Op> {
    op.payload = serde_json::from_str(&json)?;
    Ok(op)
}

pub fn get(conn: &Connection, id: i64) -> Result<Option<Op>> {
    conn.query_row(
        &format!("SELECT {COLUMNS} FROM pending_ops WHERE id = ?1"),
        [id],
        op_from_row,
    )
    .optional()?
    .map(parse)
    .transpose()
}

/// Takes the oldest operation that is due and marks it as running.
pub fn take_next(tx: &Transaction<'_>, account: i64) -> Result<Option<Op>> {
    let op = tx
        .query_row(
            &format!(
                "SELECT {COLUMNS} FROM pending_ops
                 WHERE account_id = ?1 AND state = 'queued' AND not_before <= ?2
                 ORDER BY id LIMIT 1"
            ),
            params![account, now_ms()],
            op_from_row,
        )
        .optional()?
        .map(parse)
        .transpose()?;
    if let Some(op) = &op {
        set_state(tx, op.id, "running", None)?;
    }
    Ok(op)
}

/// When the next queued operation becomes due.
pub fn next_due(conn: &Connection, account: i64) -> Result<Option<i64>> {
    Ok(conn.query_row(
        "SELECT MIN(not_before) FROM pending_ops WHERE account_id = ?1 AND state = 'queued'",
        [account],
        |r| r.get(0),
    )?)
}

pub fn set_state(tx: &Transaction<'_>, id: i64, state: &str, error: Option<&str>) -> Result<()> {
    tx.execute(
        "UPDATE pending_ops SET state = ?2, last_error = ?3, updated_at = ?4,
             attempts = attempts + (?2 = 'running')
         WHERE id = ?1",
        params![id, state, error, now_ms()],
    )?;
    Ok(())
}

pub fn set_payload(tx: &Transaction<'_>, id: i64, payload: &Payload) -> Result<()> {
    tx.execute(
        "UPDATE pending_ops SET payload = ?2 WHERE id = ?1",
        params![id, serde_json::to_string(payload)?],
    )?;
    Ok(())
}

/// When the worker of an account starts: operations interrupted by the end of the app go back
/// to the queue, old finished ones are forgotten.
pub fn recover(tx: &Transaction<'_>, account: i64) -> Result<()> {
    tx.execute(
        "UPDATE pending_ops SET state = 'queued' WHERE state = 'running' AND account_id = ?1",
        [account],
    )?;
    tx.execute(
        "DELETE FROM pending_ops WHERE state IN ('done', 'cancelled', 'failed') AND updated_at < ?1",
        [now_ms() - 7 * 24 * 3600 * 1000],
    )?;
    Ok(())
}

/// Cancels the queued operations on a target. Returns how many there were.
fn cancel_target(tx: &Transaction<'_>, target: &str, kind: &str) -> Result<usize> {
    Ok(tx.execute(
        "UPDATE pending_ops SET state = 'cancelled', updated_at = ?3
         WHERE target_key = ?1 AND kind = ?2 AND state = 'queued'",
        params![target, kind, now_ms()],
    )?)
}

/// Queues the upload of a draft, replacing one still waiting.
pub fn enqueue_draft_upload(
    tx: &Transaction<'_>,
    account: i64,
    draft: i64,
    not_before: i64,
) -> Result<i64> {
    cancel_draft_upload(tx, draft)?;
    enqueue(tx, account, &Payload::SaveDraft { draft }, not_before)
}

pub fn cancel_draft_upload(tx: &Transaction<'_>, draft: i64) -> Result<()> {
    cancel_target(tx, &format!("draft:{draft}"), "save_draft")?;
    Ok(())
}

/// Cancels a send that has not started. False if it is too late: also when a request left
/// without an answer, since the message may have been delivered.
pub fn cancel_send(tx: &Transaction<'_>, draft: i64) -> Result<bool> {
    Ok(tx.execute(
        "UPDATE pending_ops SET state = 'cancelled', updated_at = ?2
         WHERE target_key = ?1 AND kind = 'send' AND state = 'queued'
           AND json_extract(payload, '$.started') IS NULL",
        params![format!("draft:{draft}"), now_ms()],
    )? > 0)
}

/// True if the account still has messages to send, now or later.
pub fn sends_waiting(conn: &Connection, account: i64) -> Result<bool> {
    Ok(conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM pending_ops
         WHERE account_id = ?1 AND kind = 'send' AND state IN ('queued', 'running'))",
        [account],
        |r| r.get(0),
    )?)
}

/// Sends due within `horizon` milliseconds, to finish before the app closes.
pub fn sends_due(conn: &Connection, horizon: i64) -> Result<Vec<i64>> {
    let mut stmt = conn.prepare(
        "SELECT id FROM pending_ops
         WHERE kind = 'send' AND state IN ('queued', 'running') AND not_before <= ?1",
    )?;
    let rows = stmt.query_map([now_ms() + horizon], |r| r.get(0))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Makes the given sends due now.
pub fn hurry(tx: &Transaction<'_>, ids: &[i64]) -> Result<()> {
    for id in ids {
        tx.execute(
            "UPDATE pending_ops SET not_before = MIN(not_before, ?2) WHERE id = ?1",
            params![id, now_ms()],
        )?;
    }
    Ok(())
}

/// An upload of this draft is waiting or running: the local text is newer than Gmail's.
pub fn draft_upload_pending(conn: &Connection, draft: i64) -> Result<bool> {
    Ok(conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM pending_ops WHERE target_key = ?1
                         AND state IN ('queued', 'running'))",
        [format!("draft:{draft}")],
        |r| r.get(0),
    )?)
}

/// A message got a new remote id (IMAP drafts, at every save): the operations that name the old
/// one follow it, those already done too, or undoing them would miss it.
pub fn rename_message(tx: &Transaction<'_>, account: i64, old: &str, new: &str) -> Result<()> {
    tx.execute(
        "UPDATE pending_ops SET payload = replace(payload, ?2, ?3)
         WHERE account_id = ?1 AND kind IN ('set_labels', 'delete_draft')
           AND instr(payload, ?2) > 0",
        params![account, format!("\"{old}\""), format!("\"{new}\"")],
    )?;
    Ok(())
}

/// The label changes the server has not confirmed yet, in order, by message.
pub fn pending_changes(conn: &Connection, account: i64) -> Result<HashMap<String, Vec<Change>>> {
    let mut stmt = conn.prepare_cached(
        "SELECT payload FROM pending_ops
         WHERE account_id = ?1 AND kind = 'set_labels' AND state IN ('queued', 'running')
         ORDER BY id",
    )?;
    let mut out: HashMap<String, Vec<Change>> = HashMap::new();
    for json in stmt.query_map([account], |r| r.get::<_, String>(0))? {
        if let Payload::SetLabels { changes } = serde_json::from_str(&json?)? {
            for c in changes {
                out.entry(c.id.clone()).or_default().push(c);
            }
        }
    }
    Ok(out)
}

// ---------------------------------------------------------------------------------------------
// Actions

struct Cached {
    remote: String,
    labels: Vec<String>,
    is_draft: bool,
    mine: bool,
    /// The copy in the editor: its id here and Gmail's.
    local: Option<(i64, Option<String>)>,
}

/// The messages of a thread with their labels, `UNREAD` included and [`ALL_MAIL`] left out.
fn messages_of(conn: &Connection, thread: i64) -> Result<Vec<Cached>> {
    let mut stmt = conn.prepare_cached(
        "SELECT m.remote_id, m.is_read, m.is_draft, COALESCE(json_group_array(f.remote_id)
                FILTER (WHERE f.remote_id IS NOT NULL), '[]'), d.id, d.remote_draft_id,
                m.from_addr = a.email COLLATE NOCASE
         FROM messages m JOIN accounts a ON a.id = m.account_id
         LEFT JOIN drafts d ON m.is_draft AND d.account_id = m.account_id
                           AND d.remote_message_id = m.remote_id
         LEFT JOIN message_folders mf ON mf.message_id = m.id
         LEFT JOIN folders f ON f.id = mf.folder_id
         WHERE m.thread_id = ?1 AND m.remote_id IS NOT NULL
         GROUP BY m.id ORDER BY m.received_at, m.id",
    )?;
    let rows = stmt
        .query_map([thread], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, bool>(1)?,
                r.get::<_, bool>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, Option<i64>>(4)?,
                r.get::<_, Option<String>>(5)?,
                r.get::<_, Option<bool>>(6)?.unwrap_or(false),
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    rows.into_iter()
        .map(
            |(remote, is_read, is_draft, labels, local, remote_draft, from_me)| {
                let mut labels: Vec<String> = serde_json::from_str(&labels)?;
                labels.retain(|l| l != ALL_MAIL);
                if !is_read {
                    labels.push("UNREAD".into());
                }
                Ok(Cached {
                    remote,
                    mine: labels.iter().any(|l| l == "SENT")
                    // In the trash of an IMAP account only the sender tells.
                    || (from_me && !labels.iter().any(|l| l == "INBOX")),
                    labels,
                    is_draft,
                    local: local.map(|id| (id, remote_draft)),
                })
            },
        )
        .collect()
}

/// The changes an action makes to a thread of an IMAP account, where a message is in one folder:
/// going to one means leaving the others. Everything it leaves is written down, so that undoing
/// brings it back exactly there.
fn moves_for(messages: &[Cached], action: &Action) -> Vec<Change> {
    let not_folder = |l: &str| matches!(l, "UNREAD" | "STARRED");
    let latest = messages
        .iter()
        .rposition(|m| !m.is_draft && !m.mine)
        .or_else(|| messages.iter().rposition(|m| !m.is_draft));
    messages
        .iter()
        .enumerate()
        .filter_map(|(i, m)| {
            let has = |l: &str| m.labels.iter().any(|x| x == l);
            // A message to oneself is also received, wherever that copy is.
            let received = m.labels.iter().any(|l| {
                !not_folder(l) && !matches!(l.as_str(), "SENT" | "DRAFT" | "TRASH" | "SPAM")
            });
            let own = m.is_draft || (m.mine && !received);
            let hidden = has("TRASH") || has("SPAM");
            // What the user wrote stays in its folder, unless it goes to the trash.
            let home = if m.is_draft { "DRAFT" } else { "SENT" };
            let target = match action {
                Action::Archive if has("INBOX") => Some("ARCHIVE"),
                Action::Trash => Some("TRASH"),
                Action::Spam if !own => Some("SPAM"),
                Action::ToInbox if !own => Some("INBOX"),
                Action::ToInbox if hidden => Some(home),
                Action::Remind if Some(i) == latest && !own => Some("INBOX"),
                Action::MoveTo(l) | Action::AddLabel(l) if !own => Some(l.as_str()),
                Action::RemoveLabel(l) if has(l) => Some("ARCHIVE"),
                _ => None,
            };
            let mut add: Vec<String> = Vec::new();
            let mut remove: Vec<String> = Vec::new();
            if let Some(target) = target {
                add.push(target.to_owned());
                remove.extend(
                    m.labels
                        .iter()
                        .filter(|l| !not_folder(l) && *l != target)
                        // The copy among the sent ones of a message to oneself stays there.
                        .filter(|l| *l != "SENT" || matches!(action, Action::Trash))
                        .cloned(),
                );
            }
            match action {
                Action::Read => remove.push("UNREAD".into()),
                Action::Unread | Action::Remind if Some(i) == latest => add.push("UNREAD".into()),
                Action::Star if Some(i) == latest => add.push("STARRED".into()),
                Action::Unstar => remove.push("STARRED".into()),
                _ => {}
            }
            add.retain(|l| !has(l));
            remove.retain(|l| has(l));
            (!add.is_empty() || !remove.is_empty()).then(|| Change {
                id: m.remote.clone(),
                add,
                remove,
                draft: m.local.as_ref().and_then(|(_, remote)| remote.clone()),
            })
        })
        .collect()
}

/// The changes an action makes to a thread, leaving out what is already so.
fn changes_for(messages: &[Cached], action: &Action) -> Vec<Change> {
    let labels = |list: &[&str]| -> Vec<String> { list.iter().map(|&s| s.to_owned()).collect() };
    // Marking as unread or starring concerns the latest message someone sent.
    let latest = messages
        .iter()
        .rposition(|m| !m.is_draft && !m.mine)
        .or_else(|| messages.iter().rposition(|m| !m.is_draft));
    messages
        .iter()
        .enumerate()
        .filter_map(|(i, m)| {
            let (add, remove) = match action {
                Action::Archive => (vec![], labels(&["INBOX"])),
                Action::Trash => (labels(&["TRASH"]), labels(&["INBOX", "SPAM"])),
                Action::Spam => (labels(&["SPAM"]), labels(&["INBOX", "TRASH"])),
                Action::ToInbox if m.mine || m.is_draft => (vec![], labels(&["TRASH", "SPAM"])),
                Action::ToInbox => (labels(&["INBOX"]), labels(&["TRASH", "SPAM"])),
                Action::Read => (vec![], labels(&["UNREAD"])),
                Action::Unread if Some(i) == latest => (labels(&["UNREAD"]), vec![]),
                Action::Star if Some(i) == latest => (labels(&["STARRED"]), vec![]),
                Action::Remind if Some(i) == latest => (labels(&["INBOX", "UNREAD"]), vec![]),
                Action::Unread | Action::Star | Action::Remind => return None,
                Action::Unstar => (vec![], labels(&["STARRED"])),
                Action::MoveTo(label) => (vec![label.clone()], labels(&["INBOX", "TRASH", "SPAM"])),
                Action::AddLabel(label) => (vec![label.clone()], vec![]),
                Action::RemoveLabel(label) => (vec![], vec![label.clone()]),
            };
            let has = |l: &String| m.labels.contains(l);
            let change = Change {
                id: m.remote.clone(),
                add: add.into_iter().filter(|l| !has(l)).collect(),
                remove: remove
                    .into_iter()
                    .filter(|l| has(l) && !(m.is_draft && l == "DRAFT"))
                    .collect(),
                draft: m.local.as_ref().and_then(|(_, remote)| remote.clone()),
            };
            (!change.add.is_empty() || !change.remove.is_empty()).then_some(change)
        })
        .collect()
}

/// `(folder, threads, unread threads)` of the given threads.
fn footprint(conn: &Connection, threads: &BTreeSet<i64>) -> Result<BTreeMap<i64, (i64, i64)>> {
    let mut stmt = conn.prepare_cached(
        "SELECT folder_id, COUNT(*), SUM(unread) FROM thread_folders
         WHERE thread_id IN (SELECT value FROM json_each(?1)) GROUP BY folder_id",
    )?;
    let rows = stmt.query_map([serde_json::to_string(threads)?], |r| {
        Ok((r.get(0)?, (r.get(1)?, r.get(2)?)))
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Applies label changes to the cache and moves the folder counts accordingly.
pub fn apply_changes(tx: &Transaction<'_>, account: i64, changes: &[Change]) -> Result<()> {
    let folders = mail::folder_ids(tx, account)?;
    let ids: Vec<&str> = changes.iter().map(|c| c.id.as_str()).collect();
    let threads: BTreeSet<i64> = tx
        .prepare_cached(
            "SELECT DISTINCT thread_id FROM messages
             WHERE account_id = ?1 AND remote_id IN (SELECT value FROM json_each(?2))",
        )?
        .query_map(params![account, serde_json::to_string(&ids)?], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    let before = footprint(tx, &threads)?;
    for change in changes {
        let Some(mut labels) = mail::message_labels(tx, account, &change.id)? else {
            continue;
        };
        labels.retain(|l| l != ALL_MAIL);
        let unread: bool = tx.query_row(
            "SELECT NOT is_read FROM messages WHERE account_id = ?1 AND remote_id = ?2",
            params![account, change.id],
            |r| r.get(0),
        )?;
        if unread {
            labels.push("UNREAD".into());
        }
        change.apply(&mut labels);
        mail::store_labels(tx, account, &change.id, &labels, &folders)?;
    }
    mail::refresh_threads(tx, &threads)?;
    let after = footprint(tx, &threads)?;
    let touched: BTreeSet<i64> = before.keys().chain(after.keys()).copied().collect();
    for folder in touched {
        let (t0, u0) = before.get(&folder).copied().unwrap_or_default();
        let (t1, u1) = after.get(&folder).copied().unwrap_or_default();
        tx.execute(
            "UPDATE folders SET total_count = MAX(0, total_count + ?2),
                                unread_count = MAX(0, unread_count + ?3) WHERE id = ?1",
            params![folder, t1 - t0, u1 - u0],
        )?;
    }
    Ok(())
}

/// Applies an action to threads and queues it. Returns the operations, one per account, for
/// [`undo`]; none if nothing had to change.
pub fn act(tx: &Transaction<'_>, threads: &[i64], action: &Action) -> Result<Vec<i64>> {
    let mut by_account: BTreeMap<i64, Vec<Change>> = BTreeMap::new();
    for &thread in threads {
        let account: Option<(i64, bool)> = tx
            .query_row(
                "SELECT t.account_id, a.provider = 'gmail' FROM threads t
                 JOIN accounts a ON a.id = t.account_id WHERE t.id = ?1",
                [thread],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        // Labels belong to one account: threads of the others stay as they are.
        let Some((account, gmail)) = account else {
            continue;
        };
        if let Action::MoveTo(l) | Action::AddLabel(l) | Action::RemoveLabel(l) = action
            && !mail::folder_ids(tx, account)?.contains_key(l)
        {
            continue;
        }
        // Dealing with a conversation ends its reminder.
        if matches!(
            action,
            Action::Archive | Action::Trash | Action::Spam | Action::ToInbox | Action::MoveTo(_)
        ) {
            let how = if matches!(action, Action::Trash | Action::Spam) {
                Dealt::Gone
            } else {
                Dealt::Away
            };
            crate::snooze::dealt_with(tx, thread, how)?;
        }
        let messages = messages_of(tx, thread)?;
        if matches!(action, Action::Trash | Action::Spam) {
            // An upload still waiting would bring the draft back.
            for (draft, _) in messages.iter().filter_map(|m| m.local.as_ref()) {
                cancel_draft_upload(tx, *draft)?;
                if cancel_send(tx, *draft)? {
                    crate::compose::set_draft_state(tx, *draft, "editing", None, None)?;
                }
            }
        }
        by_account.entry(account).or_default().extend(if gmail {
            changes_for(&messages, action)
        } else {
            moves_for(&messages, action)
        });
    }
    let mut ops = Vec::new();
    for (account, changes) in by_account {
        if changes.is_empty() {
            continue;
        }
        apply_changes(tx, account, &changes)?;
        ops.push(enqueue(tx, account, &Payload::SetLabels { changes }, 0)?);
    }
    Ok(ops)
}

/// The operations come from an agent: the emergency stop takes back those still waiting.
pub fn mark_agent(tx: &Transaction<'_>, ids: &[i64]) -> Result<()> {
    tx.execute(
        "UPDATE pending_ops SET origin = 'mcp' WHERE id IN (SELECT value FROM json_each(?1))",
        [serde_json::to_string(ids)?],
    )?;
    Ok(())
}

/// Deletes for good what some threads have in the trash. Returns the operations, or `None` if
/// one of the threads has nothing there.
pub fn erase(tx: &Transaction<'_>, threads: &[i64]) -> Result<Option<Vec<i64>>> {
    let mut by_account: BTreeMap<i64, Vec<String>> = BTreeMap::new();
    for &thread in threads {
        let account: Option<i64> = tx
            .query_row(
                "SELECT account_id FROM threads WHERE id = ?1",
                [thread],
                |r| r.get(0),
            )
            .optional()?;
        let trashed: Vec<String> = messages_of(tx, thread)?
            .into_iter()
            .filter(|m| m.labels.iter().any(|l| l == "TRASH"))
            .map(|m| m.remote)
            .collect();
        match account {
            Some(account) if !trashed.is_empty() => {
                by_account.entry(account).or_default().extend(trashed);
            }
            _ => return Ok(None),
        }
    }
    let mut ops = Vec::new();
    for (account, messages) in by_account {
        ops.push(enqueue(tx, account, &Payload::Erase { messages }, 0)?);
    }
    Ok(Some(ops))
}

/// The labels on some threads, with how many of the threads have each.
pub fn labels_of_threads(conn: &Connection, threads: &[i64]) -> Result<Vec<(String, i64)>> {
    let mut stmt = conn.prepare_cached(
        "SELECT f.remote_id, COUNT(DISTINCT tf.thread_id) FROM thread_folders tf
         JOIN folders f ON f.id = tf.folder_id
         WHERE tf.thread_id IN (SELECT value FROM json_each(?1)) GROUP BY f.remote_id",
    )?;
    let rows = stmt.query_map([serde_json::to_string(threads)?], |r| {
        Ok((r.get(0)?, r.get(1)?))
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Undoes label operations. Those the server has not received yet are cancelled, for the
/// others the opposite is queued.
pub fn undo(tx: &Transaction<'_>, ids: &[i64]) -> Result<()> {
    for &id in ids.iter().rev() {
        let Some(op) = get(tx, id)? else { continue };
        let Payload::SetLabels { changes } = &op.payload else {
            continue;
        };
        if matches!(op.state.as_str(), "failed" | "cancelled") {
            continue;
        }
        let reversed: Vec<Change> = changes.iter().map(Change::reversed).collect();
        apply_changes(tx, op.account_id, &reversed)?;
        // One attempt may have reached the server even if it seemed to fail.
        if op.state == "queued" && op.attempts == 0 {
            set_state(tx, id, "cancelled", None)?;
        } else {
            enqueue(
                tx,
                op.account_id,
                &Payload::SetLabels { changes: reversed },
                0,
            )?;
        }
    }
    Ok(())
}

/// The server refused the operation for good: the cache goes back to how it was.
pub fn fail_labels(
    tx: &Transaction<'_>,
    op: i64,
    account: i64,
    changes: &[Change],
    error: &str,
) -> Result<()> {
    let reversed: Vec<Change> = changes.iter().map(Change::reversed).collect();
    apply_changes(tx, account, &reversed)?;
    set_state(tx, op, "failed", Some(error))
}
