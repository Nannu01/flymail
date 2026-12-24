//! Mail of IMAP accounts (`docs/DATA_MODEL.md` §3.2): folders with their sync state, the copies
//! of each message on the server, conversations.
//!
//! Folders with a role have the same ids as Gmail's labels (`INBOX`, `SENT`…), so actions,
//! lists and searches treat every account alike.

use std::collections::{BTreeMap, BTreeSet};

use rusqlite::{Connection, OptionalExtension, Transaction, params};

use crate::StoreError;
use crate::mail::{self, FolderIds, MessageRecord};
use crate::ops;

type Result<T> = std::result::Result<T, StoreError>;

/// A folder as the server lists it, or one the app needs and the server does not have.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderSpec {
    pub remote_id: String,
    pub path: Option<String>,
    pub name: String,
    pub role: String,
}

/// A folder of the server and how far its sync is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MailFolder {
    pub id: i64,
    pub remote_id: String,
    pub path: String,
    pub role: String,
    /// `None` until the first sync.
    pub uid_validity: Option<u32>,
    /// Messages from here up are new.
    pub uid_next: u32,
    pub modseq: u64,
    pub exists: u32,
    pub headers_below: Option<u32>,
    pub bodies_below: Option<u32>,
    /// When all the flags were last compared (milliseconds).
    pub checked_at: i64,
}

/// One copy of a message on the server.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Flags {
    pub seen: bool,
    pub flagged: bool,
    pub draft: bool,
}

/// Makes the account's folders match the server's. Messages that were only in the folders gone
/// are left without copies, for [`purge_orphans`].
pub fn sync_folders(tx: &Transaction<'_>, account: i64, folders: &[FolderSpec]) -> Result<()> {
    let keep: BTreeSet<&str> = folders.iter().map(|f| f.remote_id.as_str()).collect();
    let mut touched = BTreeSet::new();
    let mut existing: BTreeMap<String, (i64, Option<String>)> = BTreeMap::new();
    {
        let mut stmt =
            tx.prepare("SELECT remote_id, id, path FROM folders WHERE account_id = ?1")?;
        let rows = stmt.query_map([account], |r| Ok((r.get(0)?, (r.get(1)?, r.get(2)?))))?;
        for row in rows {
            let (remote, value) = row?;
            existing.insert(remote, value);
        }
    }
    for (remote, (id, _)) in &existing {
        if !keep.contains(remote.as_str()) {
            touched.extend(messages_in(tx, *id)?);
            tx.execute("DELETE FROM folders WHERE id = ?1", [id])?;
        }
    }
    for f in folders {
        if let Some((id, path)) = existing.get(&f.remote_id)
            && *path != f.path
        {
            // The role went to another mailbox: what is known is about the old one.
            touched.extend(messages_in(tx, *id)?);
            forget_folder(tx, *id)?;
        }
        tx.execute(
            "INSERT INTO folders (account_id, kind, remote_id, path, name, role)
             VALUES (?1, 'folder', ?2, ?3, ?4, ?5)
             ON CONFLICT (account_id, remote_id) DO UPDATE SET path = ?3, name = ?4, role = ?5",
            params![account, f.remote_id, f.path, f.name, f.role],
        )?;
    }
    relabel(tx, account, &touched)
}

fn messages_in(conn: &Connection, folder: i64) -> Result<Vec<i64>> {
    let mut stmt =
        conn.prepare("SELECT DISTINCT message_id FROM imap_copies WHERE folder_id = ?1")?;
    let rows = stmt.query_map([folder], |r| r.get(0))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Forgets the UIDs of a folder (`UIDVALIDITY` changed). The messages stay as they are until the
/// folder has been read again.
pub fn forget_folder(tx: &Transaction<'_>, folder: i64) -> Result<()> {
    tx.execute("DELETE FROM imap_copies WHERE folder_id = ?1", [folder])?;
    tx.execute(
        "UPDATE folders SET uidvalidity = NULL, uidnext = NULL, highest_modseq = NULL,
             exists_count = 0, headers_below = NULL, bodies_below = NULL,
             last_full_check_at = NULL WHERE id = ?1",
        [folder],
    )?;
    Ok(())
}

pub fn mail_folders(conn: &Connection, account: i64) -> Result<Vec<MailFolder>> {
    let mut stmt = conn.prepare_cached(
        "SELECT id, remote_id, path, COALESCE(role, 'custom'), uidvalidity, COALESCE(uidnext, 0),
                COALESCE(highest_modseq, 0), exists_count, headers_below, bodies_below,
                COALESCE(last_full_check_at, 0)
         FROM folders WHERE account_id = ?1 AND path IS NOT NULL
         ORDER BY CASE role WHEN 'inbox' THEN 0 WHEN 'drafts' THEN 1 WHEN 'sent' THEN 2
                            WHEN 'archive' THEN 3 WHEN 'trash' THEN 5 WHEN 'spam' THEN 6
                            ELSE 4 END, name COLLATE NOCASE",
    )?;
    let rows = stmt.query_map([account], |r| {
        Ok(MailFolder {
            id: r.get(0)?,
            remote_id: r.get(1)?,
            path: r.get(2)?,
            role: r.get(3)?,
            uid_validity: r.get(4)?,
            uid_next: r.get(5)?,
            modseq: u64::try_from(r.get::<_, i64>(6)?).unwrap_or(0),
            exists: r.get(7)?,
            headers_below: r.get(8)?,
            bodies_below: r.get(9)?,
            checked_at: r.get(10)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Saves the sync state of a folder, except how far the history is.
pub fn save_folder(tx: &Transaction<'_>, f: &MailFolder) -> Result<()> {
    tx.execute(
        "UPDATE folders SET uidvalidity = ?2, uidnext = ?3, highest_modseq = ?4,
             exists_count = ?5, last_full_check_at = ?6 WHERE id = ?1",
        params![
            f.id,
            f.uid_validity,
            f.uid_next,
            i64::try_from(f.modseq).unwrap_or(0),
            f.exists,
            f.checked_at
        ],
    )?;
    Ok(())
}

/// Saves how far the history of a folder is.
pub fn save_history(
    tx: &Transaction<'_>,
    folder: i64,
    headers_below: Option<u32>,
    bodies_below: Option<u32>,
) -> Result<()> {
    tx.execute(
        "UPDATE folders SET headers_below = ?2, bodies_below = ?3 WHERE id = ?1",
        params![folder, headers_below, bodies_below],
    )?;
    Ok(())
}

/// Path given to a folder the server did not have.
pub fn set_path(tx: &Transaction<'_>, folder: i64, path: &str) -> Result<()> {
    tx.execute(
        "UPDATE folders SET path = ?2 WHERE id = ?1",
        params![folder, path],
    )?;
    Ok(())
}

/// Known copies of a folder, by UID.
pub fn copies_in(conn: &Connection, folder: i64) -> Result<BTreeMap<u32, (i64, Flags)>> {
    let mut stmt = conn.prepare_cached(
        "SELECT uid, message_id, seen, flagged, draft FROM imap_copies WHERE folder_id = ?1",
    )?;
    let rows = stmt.query_map([folder], |r| {
        Ok((
            r.get(0)?,
            (
                r.get(1)?,
                Flags {
                    seen: r.get(2)?,
                    flagged: r.get(3)?,
                    draft: r.get(4)?,
                },
            ),
        ))
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// A copy of a message, with the folder it is in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Located {
    pub folder: i64,
    pub folder_remote: String,
    pub path: String,
    pub uid: u32,
}

/// Where the server keeps a message.
pub fn copies_of(conn: &Connection, account: i64, remote_id: &str) -> Result<Vec<Located>> {
    let mut stmt = conn.prepare_cached(
        "SELECT f.id, f.remote_id, f.path, c.uid FROM messages m
         JOIN imap_copies c ON c.message_id = m.id JOIN folders f ON f.id = c.folder_id
         WHERE m.account_id = ?1 AND m.remote_id = ?2 AND f.path IS NOT NULL
         ORDER BY f.id, c.uid",
    )?;
    let rows = stmt.query_map(params![account, remote_id], |r| {
        Ok(Located {
            folder: r.get(0)?,
            folder_remote: r.get(1)?,
            path: r.get(2)?,
            uid: r.get(3)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub fn put_copy(
    tx: &Transaction<'_>,
    folder: i64,
    uid: u32,
    message: i64,
    flags: Flags,
) -> Result<()> {
    tx.execute(
        "INSERT INTO imap_copies (folder_id, uid, message_id, seen, flagged, draft)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT (folder_id, uid) DO UPDATE SET message_id = ?3, seen = ?4, flagged = ?5,
           draft = ?6",
        params![folder, uid, message, flags.seen, flags.flagged, flags.draft],
    )?;
    Ok(())
}

/// Removes copies. Returns the messages they were of, to [`relabel`].
pub fn remove_copies(tx: &Transaction<'_>, folder: i64, uids: &[u32]) -> Result<BTreeSet<i64>> {
    let mut stmt = tx.prepare_cached(
        "DELETE FROM imap_copies WHERE folder_id = ?1 AND uid = ?2 RETURNING message_id",
    )?;
    let mut out = BTreeSet::new();
    for uid in uids {
        out.extend(
            stmt.query_row(params![folder, uid], |r| r.get::<_, i64>(0))
                .optional()?,
        );
    }
    Ok(out)
}

/// Removes copies this app has just taken away from the server: the count of the folder follows,
/// so the next look does not search for deletions.
pub fn take_away(tx: &Transaction<'_>, folder: i64, uids: &[u32]) -> Result<BTreeSet<i64>> {
    tx.execute(
        "UPDATE folders SET exists_count = MAX(0, exists_count - ?2) WHERE id = ?1",
        params![folder, i64::try_from(uids.len()).unwrap_or(0)],
    )?;
    remove_copies(tx, folder, uids)
}

/// Inserts a message found in a folder, or adds the copy to the one already here. Returns the
/// message and whether it is new. The caller calls [`relabel`] at the end of the batch.
pub fn store_copy(
    tx: &Transaction<'_>,
    account: i64,
    folder: i64,
    uid: u32,
    flags: Flags,
    mut record: MessageRecord,
    folders: &FolderIds,
) -> Result<(i64, bool)> {
    let known: Option<i64> = tx
        .prepare_cached("SELECT id FROM messages WHERE account_id = ?1 AND remote_id = ?2")?
        .query_row(params![account, record.remote_id], |r| r.get(0))
        .optional()?;
    if let Some(message) = known {
        put_copy(tx, folder, uid, message, flags)?;
        return Ok((message, false));
    }
    let own = record.message_id_hdr.clone();
    let mut ids: Vec<String> = record.references.clone();
    ids.extend(record.in_reply_to.clone());
    ids.extend(own);
    record.remote_thread_id = join_threads(tx, account, &ids)?.unwrap_or(record.remote_id.clone());
    let up = mail::upsert_message(tx, account, &record, folders)?;
    let mut stmt = tx.prepare_cached(
        "INSERT INTO thread_refs (account_id, msgid, thread_id) VALUES (?1, ?2, ?3)
         ON CONFLICT (account_id, msgid) DO UPDATE SET thread_id = ?3",
    )?;
    for id in &ids {
        stmt.execute(params![account, id, up.thread])?;
    }
    put_copy(tx, folder, uid, up.message, flags)?;
    Ok((up.message, true))
}

/// The thread of the messages named by `ids`; several become one, since this message ties them
/// together. Returns its remote id.
fn join_threads(tx: &Transaction<'_>, account: i64, ids: &[String]) -> Result<Option<String>> {
    let threads: Vec<(i64, String)> = tx
        .prepare_cached(
            "SELECT DISTINCT t.id, t.remote_thread_id FROM thread_refs r
             JOIN threads t ON t.id = r.thread_id
             WHERE r.account_id = ?1 AND r.msgid IN (SELECT value FROM json_each(?2))
             ORDER BY t.id",
        )?
        .query_map(params![account, serde_json::to_string(ids)?], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })?
        .collect::<rusqlite::Result<_>>()?;
    let Some(((keep, remote), others)) = threads.split_first() else {
        return Ok(None);
    };
    for (other, _) in others {
        tx.execute(
            "UPDATE messages SET thread_id = ?1 WHERE thread_id = ?2",
            [keep, other],
        )?;
        tx.execute(
            "UPDATE thread_refs SET thread_id = ?1 WHERE thread_id = ?2",
            [keep, other],
        )?;
        tx.execute(
            "UPDATE OR IGNORE snoozes SET thread_id = ?1 WHERE thread_id = ?2",
            [keep, other],
        )?;
        tx.execute("DELETE FROM threads WHERE id = ?1", [other])?;
    }
    Ok(Some(remote.clone()))
}

/// Brings the folders shown for some messages in line with their copies on the server, plus the
/// changes still in the queue.
pub fn relabel(tx: &Transaction<'_>, account: i64, messages: &BTreeSet<i64>) -> Result<()> {
    if messages.is_empty() {
        return Ok(());
    }
    let folders = mail::folder_ids(tx, account)?;
    let pending = ops::pending_changes(tx, account)?;
    let mut threads = BTreeSet::new();
    let mut copies = tx.prepare_cached(
        "SELECT f.remote_id, c.seen, c.flagged, c.draft FROM imap_copies c
         JOIN folders f ON f.id = c.folder_id WHERE c.message_id = ?1",
    )?;
    for &message in messages {
        let remote: Option<String> = tx
            .prepare_cached("SELECT remote_id FROM messages WHERE id = ?1")?
            .query_row([message], |r| r.get(0))
            .optional()?;
        let Some(remote) = remote else { continue };
        let mut labels: Vec<String> = Vec::new();
        let mut add = |l: &str| {
            if !labels.iter().any(|x| x == l) {
                labels.push(l.to_owned());
            }
        };
        let mut is_draft = false;
        let mut rows = copies.query([message])?;
        while let Some(r) = rows.next()? {
            let folder: String = r.get(0)?;
            let (seen, flagged, draft): (bool, bool, bool) = (r.get(1)?, r.get(2)?, r.get(3)?);
            // What the user wrote is read by definition, whatever the server says.
            if !seen && !matches!(folder.as_str(), "SENT" | "DRAFT") {
                add("UNREAD");
            }
            if flagged {
                add("STARRED");
            }
            is_draft |= folder == "DRAFT" || (draft && folder == "TRASH");
            add(&folder);
        }
        drop(rows);
        for change in pending.get(&remote).into_iter().flatten() {
            change.apply(&mut labels);
        }
        tx.prepare_cached("UPDATE messages SET is_draft = ?2 WHERE id = ?1")?
            .execute(params![message, is_draft])?;
        threads.extend(mail::store_labels(tx, account, &remote, &labels, &folders)?);
    }
    mail::refresh_threads(tx, &threads)
}

/// Deletes the messages the server no longer has anywhere. Returns their remote ids. Until the
/// history of every folder is complete nobody can say so, and nothing is deleted.
pub fn purge_orphans(tx: &Transaction<'_>, account: i64) -> Result<Vec<String>> {
    let incomplete: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM folders WHERE account_id = ?1 AND path IS NOT NULL
                         AND COALESCE(headers_below, 1) > 0)",
        [account],
        |r| r.get(0),
    )?;
    if incomplete {
        return Ok(Vec::new());
    }
    let gone: Vec<String> = tx
        .prepare_cached(
            "SELECT remote_id FROM messages m WHERE account_id = ?1
               AND NOT EXISTS (SELECT 1 FROM imap_copies c WHERE c.message_id = m.id)",
        )?
        .query_map([account], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    let mut threads = BTreeSet::new();
    for id in &gone {
        threads.extend(mail::delete_message(tx, account, id)?);
    }
    mail::refresh_threads(tx, &threads)?;
    Ok(gone)
}

/// Messages of a folder without a downloaded text among some UIDs: UID → message.
pub fn without_body(conn: &Connection, folder: i64, uids: &[u32]) -> Result<BTreeMap<u32, i64>> {
    let mut stmt = conn.prepare_cached(
        "SELECT c.uid, m.id FROM imap_copies c JOIN messages m ON m.id = c.message_id
         WHERE c.folder_id = ?1 AND c.uid IN (SELECT value FROM json_each(?2))
           AND m.body_state <> 'full'",
    )?;
    let rows = stmt.query_map(params![folder, serde_json::to_string(uids)?], |r| {
        Ok((r.get(0)?, r.get(1)?))
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}
