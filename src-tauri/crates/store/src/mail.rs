//! Mail repository: accounts, folders/labels, threads, messages, bodies, sync state.
//!
//! Writers take a `&Transaction` (they run inside [`crate::Store::write`]); readers take a
//! `&Connection`. Thread aggregates and `thread_folders` are recomputed in code by
//! [`refresh_threads`] after each batch, instead of with triggers (`docs/ARCHITECTURE.md` §8).

#![allow(
    clippy::struct_excessive_bools,
    reason = "rows mirror the boolean columns of the schema"
)]
#![allow(
    clippy::implicit_hasher,
    reason = "folder maps are always built by `folder_ids`"
)]

use std::collections::{BTreeSet, HashMap};

use flymail_core::mail::{Address, AttachmentKind, Category, CategorySource, Services};
use rusqlite::{Connection, OptionalExtension, Row, Transaction, params};
use serde::{Deserialize, Serialize};

use crate::StoreError;
use crate::lessons::{self, Lesson};

type Result<T> = std::result::Result<T, StoreError>;

/// Milliseconds since the Unix epoch.
#[must_use]
pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

// ---------------------------------------------------------------------------------------------
// Accounts

#[derive(Debug, Clone)]
pub struct AccountRow {
    pub id: i64,
    pub provider: String,
    pub email: String,
    pub display_name: String,
    pub label: String,
    pub color: String,
    pub status: String,
    pub status_detail: Option<String>,
    pub sort_order: i64,
    pub signature_new: Option<i64>,
    pub signature_reply: Option<i64>,
    /// A server of this account is in legacy compatibility mode.
    pub legacy: bool,
    /// `auto`, `letter`, `photo` or `icon:<name>`.
    pub icon: String,
    /// The picture chosen by the user and the provider's one, WebP.
    pub photo: Option<Vec<u8>>,
    pub provider_photo: Option<Vec<u8>>,
    pub services: Services,
}

#[derive(Debug, Clone)]
pub struct NewAccount {
    pub provider: String,
    pub email: String,
    pub display_name: String,
    pub label: String,
    pub color: String,
}

pub fn insert_account(tx: &Transaction<'_>, account: &NewAccount) -> Result<i64> {
    let now = now_ms();
    let order: i64 = tx.query_row(
        "SELECT COALESCE(MAX(sort_order), -1) + 1 FROM accounts",
        [],
        |r| r.get(0),
    )?;
    tx.execute(
        "INSERT INTO accounts (provider, email, display_name, label, color, sort_order, status,
                               created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'syncing', ?7, ?7)",
        params![
            account.provider,
            account.email,
            account.display_name,
            account.label,
            account.color,
            order,
            now
        ],
    )?;
    let id = tx.last_insert_rowid();
    // What was found in its messages may be in the pages of the other devices.
    crate::found::forget_pages(tx)?;
    Ok(id)
}

pub fn find_account(conn: &Connection, provider: &str, email: &str) -> Result<Option<i64>> {
    Ok(conn
        .query_row(
            "SELECT id FROM accounts WHERE provider = ?1 AND email = ?2",
            params![provider, email],
            |r| r.get(0),
        )
        .optional()?)
}

fn account_from_row(r: &Row<'_>) -> rusqlite::Result<AccountRow> {
    Ok(AccountRow {
        id: r.get(0)?,
        provider: r.get(1)?,
        email: r.get(2)?,
        display_name: r.get(3)?,
        label: r.get(4)?,
        color: r.get(5)?,
        status: r.get(6)?,
        status_detail: r.get(7)?,
        sort_order: r.get(8)?,
        signature_new: r.get(9)?,
        signature_reply: r.get(10)?,
        legacy: r.get(11)?,
        icon: r.get(12)?,
        photo: r.get(13)?,
        provider_photo: r.get(14)?,
        services: Services {
            mail: r.get(15)?,
            calendar: r.get(16)?,
            contacts: r.get(17)?,
        },
    })
}

const ACCOUNT_COLUMNS: &str = "id, provider, email, display_name, label, color, status,
    status_detail, sort_order, default_signature_new_id, default_signature_reply_id,
    EXISTS(SELECT 1 FROM account_servers s
           WHERE s.account_id = accounts.id AND s.tls_mode = 'legacy'),
    icon, photo, provider_photo, use_mail, use_calendar, use_contacts";

pub fn list_accounts(conn: &Connection) -> Result<Vec<AccountRow>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {ACCOUNT_COLUMNS} FROM accounts WHERE enabled = 1 ORDER BY sort_order, id"
    ))?;
    let rows = stmt.query_map([], account_from_row)?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub fn get_account(conn: &Connection, id: i64) -> Result<Option<AccountRow>> {
    Ok(conn
        .query_row(
            &format!("SELECT {ACCOUNT_COLUMNS} FROM accounts WHERE id = ?1"),
            [id],
            account_from_row,
        )
        .optional()?)
}

pub fn update_account_appearance(
    tx: &Transaction<'_>,
    id: i64,
    label: &str,
    color: &str,
    icon: &str,
) -> Result<bool> {
    let n = tx.execute(
        "UPDATE accounts SET label = ?2, color = ?3, icon = ?4, updated_at = ?5 WHERE id = ?1",
        params![id, label, color, icon, now_ms()],
    )?;
    Ok(n == 1)
}

/// Chooses what to use of an account. What is off stays downloaded, but is not shown.
pub fn set_services(tx: &Transaction<'_>, id: i64, s: Services) -> Result<bool> {
    Ok(tx.execute(
        "UPDATE accounts SET use_mail = ?2, use_calendar = ?3, use_contacts = ?4, updated_at = ?5
         WHERE id = ?1",
        params![id, s.mail, s.calendar, s.contacts, now_ms()],
    )? > 0)
}

/// Puts the accounts in the given order; those not named keep theirs, after them.
pub fn order_accounts(tx: &Transaction<'_>, ids: &[i64]) -> Result<()> {
    let mut order: Vec<i64> = list_accounts(tx)?.into_iter().map(|a| a.id).collect();
    order.sort_by_key(|id| ids.iter().position(|x| x == id).unwrap_or(usize::MAX));
    for (at, id) in order.iter().enumerate() {
        tx.execute(
            "UPDATE accounts SET sort_order = ?2 WHERE id = ?1",
            params![id, i64::try_from(at).unwrap_or(i64::MAX)],
        )?;
    }
    Ok(())
}

/// The user's own picture for an account, which it then shows.
pub fn set_account_photo(tx: &Transaction<'_>, id: i64, webp: &[u8]) -> Result<bool> {
    let n = tx.execute(
        "UPDATE accounts SET photo = ?2, icon = 'photo', updated_at = ?3 WHERE id = ?1",
        params![id, webp, now_ms()],
    )?;
    Ok(n == 1)
}

pub fn provider_photo_url(conn: &Connection, id: i64) -> Result<Option<String>> {
    Ok(conn
        .query_row(
            "SELECT provider_photo_url FROM accounts WHERE id = ?1",
            [id],
            |r| r.get(0),
        )
        .optional()?
        .flatten())
}

/// The picture the user has at the provider, or that there is none.
pub fn set_provider_photo(
    tx: &Transaction<'_>,
    id: i64,
    photo: Option<(&str, &[u8])>,
) -> Result<()> {
    tx.execute(
        "UPDATE accounts SET provider_photo_url = ?2, provider_photo = ?3 WHERE id = ?1",
        params![id, photo.map(|p| p.0), photo.map(|p| p.1)],
    )?;
    Ok(())
}

pub fn set_account_status(
    tx: &Transaction<'_>,
    id: i64,
    status: &str,
    detail: Option<&str>,
) -> Result<()> {
    tx.execute(
        "UPDATE accounts SET status = ?2, status_detail = ?3, updated_at = ?4 WHERE id = ?1",
        params![id, status, detail, now_ms()],
    )?;
    Ok(())
}

/// Removes the account and, by cascade, everything cached for it.
pub fn delete_account(tx: &Transaction<'_>, id: i64) -> Result<()> {
    let messages: Vec<i64> = {
        let mut stmt = tx.prepare("SELECT id FROM messages WHERE account_id = ?1")?;
        stmt.query_map([id], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?
    };
    for m in messages {
        tx.execute("DELETE FROM messages_fts WHERE rowid = ?1", [m])?;
    }
    tx.execute("DELETE FROM accounts WHERE id = ?1", [id])?;
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Sync state

pub fn sync_state_get(
    conn: &Connection,
    account: i64,
    scope: &str,
    key: &str,
) -> Result<Option<String>> {
    Ok(conn
        .query_row(
            "SELECT value FROM sync_state WHERE account_id = ?1 AND scope = ?2 AND key = ?3",
            params![account, scope, key],
            |r| r.get(0),
        )
        .optional()?)
}

pub fn sync_state_set(
    tx: &Transaction<'_>,
    account: i64,
    scope: &str,
    key: &str,
    value: &str,
) -> Result<()> {
    tx.execute(
        "INSERT INTO sync_state (account_id, scope, key, value, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT (account_id, scope, key) DO UPDATE SET value = ?4, updated_at = ?5",
        params![account, scope, key, value, now_ms()],
    )?;
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Folders and labels

#[derive(Debug, Clone)]
pub struct LabelRecord {
    pub remote_id: String,
    pub name: String,
    /// `inbox`, `sent`, … or `None` for a user label.
    pub role: Option<String>,
    pub color: Option<String>,
    pub hidden: bool,
    /// Server-side counts of conversations (Gmail `threadsTotal`/`threadsUnread`).
    pub total: i64,
    pub unread: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct FolderRow {
    pub id: i64,
    pub account_id: i64,
    pub remote_id: String,
    pub name: String,
    pub role: Option<String>,
    pub color: Option<String>,
    pub hidden: bool,
    pub total: i64,
    pub unread: i64,
}

/// Makes the account's folders match `labels`: inserts, renames, updates counts and removes the
/// ones that disappeared. Returns `remote_id → folder id`.
pub fn sync_labels(
    tx: &Transaction<'_>,
    account: i64,
    labels: &[LabelRecord],
) -> Result<HashMap<String, i64>> {
    // The server's counts do not include local changes still in the queue.
    let pending: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM pending_ops WHERE account_id = ?1 AND kind = 'set_labels'
                         AND state IN ('queued', 'running'))",
        [account],
        |r| r.get(0),
    )?;
    for l in labels {
        tx.execute(
            "INSERT INTO folders (account_id, kind, remote_id, name, role, color, hidden,
                                  total_count, unread_count)
             VALUES (?1, 'label', ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT (account_id, remote_id) DO UPDATE SET
               name = ?3, role = ?4, color = ?5, hidden = ?6,
               total_count = iif(?9, total_count, ?7), unread_count = iif(?9, unread_count, ?8)",
            params![
                account,
                l.remote_id,
                l.name,
                l.role,
                l.color,
                l.hidden,
                l.total,
                l.unread,
                pending
            ],
        )?;
    }
    let keep: BTreeSet<&str> = labels.iter().map(|l| l.remote_id.as_str()).collect();
    let existing = folder_ids(tx, account)?;
    for (remote, id) in &existing {
        if !keep.contains(remote.as_str()) {
            tx.execute("DELETE FROM folders WHERE id = ?1", [id])?;
        }
    }
    folder_ids(tx, account)
}

/// Updates only the counts of one label (after `labels.get`).
pub fn set_label_counts(
    tx: &Transaction<'_>,
    account: i64,
    remote_id: &str,
    total: i64,
    unread: i64,
) -> Result<()> {
    tx.execute(
        "UPDATE folders SET total_count = ?3, unread_count = ?4
         WHERE account_id = ?1 AND remote_id = ?2",
        params![account, remote_id, total, unread],
    )?;
    Ok(())
}

/// Folder ids by remote id.
pub type FolderIds = HashMap<String, i64>;

pub fn folder_ids(conn: &Connection, account: i64) -> Result<FolderIds> {
    let mut stmt = conn.prepare("SELECT remote_id, id FROM folders WHERE account_id = ?1")?;
    let rows = stmt.query_map([account], |r| Ok((r.get(0)?, r.get(1)?)))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub fn list_folders(conn: &Connection) -> Result<Vec<FolderRow>> {
    let mut stmt = conn.prepare(
        // Gmail counts conversations itself, and what is put off here as still in the inbox.
        // IMAP counts messages: conversations are counted here. So are the drafts of everybody:
        // few, all here, and the number must follow the list at once.
        "SELECT f.id, f.account_id, f.remote_id, f.name, f.role, f.color, f.hidden,
                iif(a.provider = 'gmail' AND f.role IS NOT 'drafts',
                    MAX(0, f.total_count - COALESCE(z.total, 0)),
                    (SELECT COUNT(*) FROM thread_folders t WHERE t.folder_id = f.id)),
                iif(a.provider = 'gmail', MAX(0, f.unread_count - COALESCE(z.unread, 0)),
                    (SELECT COUNT(*) FROM thread_folders t WHERE t.folder_id = f.id AND t.unread))
         FROM folders f JOIN accounts a ON a.id = f.account_id
         LEFT JOIN (
           SELECT folder_id, COUNT(*) AS total, SUM(unread) AS unread FROM (
             SELECT mf.folder_id, m.thread_id, MAX(1 - m.is_read) AS unread
             FROM snoozes s JOIN messages m ON m.thread_id = s.thread_id
             JOIN message_folders mf ON mf.message_id = m.id
             JOIN folders i ON i.id = mf.folder_id AND i.role = 'inbox'
             WHERE s.returned = 0 AND s.waiting_reply = 0 GROUP BY mf.folder_id, m.thread_id)
           GROUP BY folder_id) z ON z.folder_id = f.id
         WHERE a.enabled = 1 AND a.use_mail
         ORDER BY a.sort_order, a.id, f.name COLLATE NOCASE",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(FolderRow {
            id: r.get(0)?,
            account_id: r.get(1)?,
            remote_id: r.get(2)?,
            name: r.get(3)?,
            role: r.get(4)?,
            color: r.get(5)?,
            hidden: r.get(6)?,
            total: r.get(7)?,
            unread: r.get(8)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

// ---------------------------------------------------------------------------------------------
// Messages

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AttachmentRecord {
    /// MIME part path (Gmail `partId`).
    pub part_id: String,
    /// Provider handle to download it (Gmail `attachmentId`).
    pub remote_id: Option<String>,
    pub filename: Option<String>,
    pub mime_type: String,
    pub size_bytes: Option<i64>,
    pub content_id: Option<String>,
    pub is_inline: bool,
    pub kind: AttachmentKind,
}

/// Everything known about a message before its body is downloaded.
#[derive(Debug, Clone)]
pub struct MessageRecord {
    pub remote_id: String,
    pub remote_thread_id: String,
    pub message_id_hdr: Option<String>,
    pub in_reply_to: Option<String>,
    pub references: Vec<String>,
    pub subject: String,
    pub from: Option<Address>,
    pub to: Vec<Address>,
    pub cc: Vec<Address>,
    pub bcc: Vec<Address>,
    pub reply_to: Vec<Address>,
    pub sent_at: Option<i64>,
    pub received_at: i64,
    pub snippet: String,
    pub size_bytes: Option<i64>,
    pub is_read: bool,
    pub is_starred: bool,
    pub is_draft: bool,
    pub has_calendar_invite: bool,
    pub list_unsubscribe: Option<String>,
    /// See [`MessageRow::one_click_unsubscribe`].
    pub one_click_unsubscribe: bool,
    pub list_id: Option<String>,
    pub is_automated: bool,
    pub category: Category,
    pub category_source: CategorySource,
    pub category_reason: Option<String>,
    /// Remote ids of the labels/folders that contain it.
    pub labels: Vec<String>,
    pub attachments: Vec<AttachmentRecord>,
}

fn addresses_json(list: &[Address]) -> String {
    serde_json::to_string(list).unwrap_or_else(|_| "[]".into())
}

fn parse_addresses(json: &str) -> Vec<Address> {
    serde_json::from_str(json).unwrap_or_default()
}

/// Result of [`upsert_message`].
#[derive(Debug, Clone, Copy)]
pub struct Upserted {
    pub message: i64,
    pub thread: i64,
    /// False when the message was already cached (a resync): counters must not grow again.
    pub inserted: bool,
}

/// Inserts or replaces a message with its labels and attachments. A message the user moved to
/// a category keeps it. Call [`refresh_threads`] for the returned thread once the batch is
/// written.
#[allow(
    clippy::too_many_lines,
    reason = "one statement per table, kept together"
)]
pub fn upsert_message(
    tx: &Transaction<'_>,
    account: i64,
    m: &MessageRecord,
    folders: &HashMap<String, i64>,
) -> Result<Upserted> {
    let inserted = message_ids(tx, account, &m.remote_id)?.is_none();
    tx.execute(
        "INSERT INTO threads (account_id, remote_thread_id, subject, last_message_at)
         VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT (account_id, remote_thread_id) DO NOTHING",
        params![account, m.remote_thread_id, m.subject, m.received_at],
    )?;
    let thread: i64 = tx.query_row(
        "SELECT id FROM threads WHERE account_id = ?1 AND remote_thread_id = ?2",
        params![account, m.remote_thread_id],
        |r| r.get(0),
    )?;
    let has_attachments = m.attachments.iter().any(|a| !a.is_inline);
    let (category, source, reason): (String, String, Option<String>) = tx
        .query_row(
            "SELECT category, category_source, category_reason FROM messages
             WHERE account_id = ?1 AND remote_id = ?2 AND category_source = 'user'",
            params![account, m.remote_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?
        .unwrap_or_else(|| {
            (
                m.category.as_str().to_owned(),
                m.category_source.as_str().to_owned(),
                m.category_reason.clone(),
            )
        });
    tx.execute(
        "INSERT INTO messages (account_id, thread_id, remote_id, message_id_hdr, in_reply_to,
            references_hdr, subject, from_name, from_addr, to_list, cc_list, bcc_list, reply_to,
            sent_at, received_at, snippet, size_bytes, is_read, is_starred, is_draft,
            has_attachments, has_calendar_invite, list_unsubscribe, list_id, is_automated,
            category, category_source, category_reason, one_click_unsubscribe)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18,
                 ?19, ?20, ?21, ?22, ?23, ?24, ?25, ?26, ?27, ?28, ?29)
         ON CONFLICT (account_id, remote_id) DO UPDATE SET
            thread_id = ?2, message_id_hdr = ?4, in_reply_to = ?5, references_hdr = ?6,
            subject = ?7, from_name = ?8, from_addr = ?9, to_list = ?10, cc_list = ?11,
            bcc_list = ?12, reply_to = ?13, sent_at = ?14, received_at = ?15, snippet = ?16,
            size_bytes = ?17, is_read = ?18, is_starred = ?19, is_draft = ?20,
            has_attachments = ?21, has_calendar_invite = ?22, list_unsubscribe = ?23,
            list_id = ?24, is_automated = ?25, category = ?26, category_source = ?27,
            category_reason = ?28, one_click_unsubscribe = ?29",
        params![
            account,
            thread,
            m.remote_id,
            m.message_id_hdr,
            m.in_reply_to,
            serde_json::to_string(&m.references)?,
            m.subject,
            m.from.as_ref().and_then(|a| a.name.clone()),
            m.from.as_ref().map(|a| a.email.to_lowercase()),
            addresses_json(&m.to),
            addresses_json(&m.cc),
            addresses_json(&m.bcc),
            addresses_json(&m.reply_to),
            m.sent_at,
            m.received_at,
            m.snippet,
            m.size_bytes,
            m.is_read,
            m.is_starred,
            m.is_draft,
            has_attachments,
            m.has_calendar_invite,
            m.list_unsubscribe,
            m.list_id,
            m.is_automated,
            category,
            source,
            reason,
            m.one_click_unsubscribe,
        ],
    )?;
    let id: i64 = tx.query_row(
        "SELECT id FROM messages WHERE account_id = ?1 AND remote_id = ?2",
        params![account, m.remote_id],
        |r| r.get(0),
    )?;
    set_folders(tx, id, &m.labels, folders)?;
    // Attachments: keep the rows that already have a thumbnail or a cached file.
    tx.execute(
        "DELETE FROM attachments WHERE message_id = ?1 AND thumbnail IS NULL AND cache_path IS NULL",
        [id],
    )?;
    for a in &m.attachments {
        let exists: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM attachments WHERE message_id = ?1 AND part_id = ?2)",
            params![id, a.part_id],
            |r| r.get(0),
        )?;
        if exists {
            tx.execute(
                "UPDATE attachments SET remote_id = ?3 WHERE message_id = ?1 AND part_id = ?2",
                params![id, a.part_id, a.remote_id],
            )?;
            continue;
        }
        tx.execute(
            "INSERT INTO attachments (message_id, part_id, remote_id, filename, mime_type,
                                      size_bytes, content_id, is_inline, kind)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                id,
                a.part_id,
                a.remote_id,
                a.filename,
                a.mime_type,
                a.size_bytes,
                a.content_id,
                a.is_inline,
                a.kind.as_str()
            ],
        )?;
    }
    index_message(tx, id)?;
    Ok(Upserted {
        message: id,
        thread,
        inserted,
    })
}

fn set_folders(
    tx: &Transaction<'_>,
    message: i64,
    labels: &[String],
    folders: &HashMap<String, i64>,
) -> Result<()> {
    tx.execute(
        "DELETE FROM message_folders WHERE message_id = ?1",
        [message],
    )?;
    for label in labels {
        if let Some(folder) = folders.get(label) {
            tx.execute(
                "INSERT OR IGNORE INTO message_folders (message_id, folder_id) VALUES (?1, ?2)",
                params![message, folder],
            )?;
        }
    }
    Ok(())
}

/// Applies a label change from the incremental sync. Returns the thread to refresh, or `None`
/// if the message is not cached.
pub fn set_message_labels(
    tx: &Transaction<'_>,
    account: i64,
    remote_id: &str,
    labels: &[String],
    is_read: bool,
    is_starred: bool,
    folders: &HashMap<String, i64>,
) -> Result<Option<i64>> {
    let Some((id, thread)) = message_ids(tx, account, remote_id)? else {
        return Ok(None);
    };
    tx.execute(
        "UPDATE messages SET is_read = ?2, is_starred = ?3 WHERE id = ?1",
        params![id, is_read, is_starred],
    )?;
    set_folders(tx, id, labels, folders)?;
    Ok(Some(thread))
}

/// Stores the complete Gmail label set of a message (`UNREAD` and `STARRED` included). Returns
/// the thread to refresh, or `None` if the message is not cached.
pub fn store_labels(
    tx: &Transaction<'_>,
    account: i64,
    remote_id: &str,
    labels: &[String],
    folders: &HashMap<String, i64>,
) -> Result<Option<i64>> {
    let has = |l: &str| labels.iter().any(|x| x == l);
    let mut kept: Vec<String> = labels.iter().filter(|l| *l != "UNREAD").cloned().collect();
    // "Tutti i messaggi" leaves Trash and Spam out.
    if !has("TRASH") && !has("SPAM") {
        kept.push("__ALL__".to_owned());
    }
    set_message_labels(
        tx,
        account,
        remote_id,
        &kept,
        !has("UNREAD"),
        has("STARRED"),
        folders,
    )
}

fn message_ids(conn: &Connection, account: i64, remote_id: &str) -> Result<Option<(i64, i64)>> {
    Ok(conn
        .query_row(
            "SELECT id, thread_id FROM messages WHERE account_id = ?1 AND remote_id = ?2",
            params![account, remote_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?)
}

/// Remote ids of the labels a cached message is in.
pub fn message_labels(
    conn: &Connection,
    account: i64,
    remote_id: &str,
) -> Result<Option<Vec<String>>> {
    let Some((id, _)) = message_ids(conn, account, remote_id)? else {
        return Ok(None);
    };
    let mut stmt = conn.prepare(
        "SELECT f.remote_id FROM message_folders mf JOIN folders f ON f.id = mf.folder_id
         WHERE mf.message_id = ?1",
    )?;
    let rows = stmt.query_map([id], |r| r.get(0))?;
    Ok(Some(rows.collect::<rusqlite::Result<_>>()?))
}

/// Deletes a message removed on the server. Returns its thread, to refresh.
pub fn delete_message(tx: &Transaction<'_>, account: i64, remote_id: &str) -> Result<Option<i64>> {
    let Some((id, thread)) = message_ids(tx, account, remote_id)? else {
        return Ok(None);
    };
    tx.execute("DELETE FROM messages_fts WHERE rowid = ?1", [id])?;
    tx.execute("DELETE FROM messages WHERE id = ?1", [id])?;
    Ok(Some(thread))
}

/// Remote ids of every cached message of an account (full resync).
pub fn message_remote_ids(conn: &Connection, account: i64) -> Result<BTreeSet<String>> {
    let mut stmt = conn.prepare("SELECT remote_id FROM messages WHERE account_id = ?1")?;
    let rows = stmt.query_map([account], |r| r.get(0))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AttachmentPreview {
    pub name: String,
    pub kind: AttachmentKind,
    pub size: i64,
}

/// Recomputes the aggregates of each thread and its rows in `thread_folders`; deletes threads
/// left without messages.
pub fn refresh_threads(tx: &Transaction<'_>, threads: &BTreeSet<i64>) -> Result<()> {
    for &thread in threads {
        refresh_thread(tx, thread)?;
    }
    Ok(())
}

struct Agg {
    from_name: Option<String>,
    from_addr: Option<String>,
    subject: String,
    snippet: String,
    received_at: i64,
    is_read: bool,
    is_starred: bool,
    category: String,
    sent_by_me: bool,
    is_draft: bool,
    is_automated: bool,
}

#[allow(clippy::too_many_lines, reason = "one pass over the thread's messages")]
fn refresh_thread(tx: &Transaction<'_>, thread: i64) -> Result<()> {
    let messages: Vec<(i64, Agg)> = {
        let mut stmt = tx.prepare(
            "SELECT m.id, m.from_name, m.from_addr, m.subject, m.snippet, m.received_at,
                    m.is_read, m.is_starred, m.category, m.is_draft,
                    EXISTS(SELECT 1 FROM message_folders mf JOIN folders f ON f.id = mf.folder_id
                           WHERE mf.message_id = m.id AND f.role = 'sent'),
                    m.is_automated
             FROM messages m WHERE m.thread_id = ?1 ORDER BY m.received_at, m.id",
        )?;
        stmt.query_map([thread], |r| {
            Ok((
                r.get(0)?,
                Agg {
                    from_name: r.get(1)?,
                    from_addr: r.get(2)?,
                    subject: r.get(3)?,
                    snippet: r.get(4)?,
                    received_at: r.get(5)?,
                    is_read: r.get(6)?,
                    is_starred: r.get(7)?,
                    category: r.get(8)?,
                    is_draft: r.get(9)?,
                    sent_by_me: r.get(10)?,
                    is_automated: r.get(11)?,
                },
            ))
        })?
        .collect::<rusqlite::Result<_>>()?
    };
    if messages.is_empty() {
        tx.execute("DELETE FROM threads WHERE id = ?1", [thread])?;
        return Ok(());
    }
    let first = &messages[0].1;
    let last = &messages[messages.len() - 1].1;
    let mut participants: Vec<Address> = Vec::new();
    for (_, m) in &messages {
        if let Some(addr) = &m.from_addr
            && participants.len() < 8
            && !participants.iter().any(|p| p.email == *addr)
        {
            participants.push(Address {
                name: m.from_name.clone(),
                email: addr.clone(),
            });
        }
    }
    // The category of the latest message someone else sent: a reply of mine must not move a
    // newsletter thread into People.
    let category = messages
        .iter()
        .rev()
        .find(|(_, m)| !m.sent_by_me && !m.is_draft)
        .map_or_else(|| last.category.clone(), |(_, m)| m.category.clone());
    let last_sender = messages
        .iter()
        .rev()
        .find(|(_, m)| !m.is_draft)
        .and_then(|(_, m)| m.from_addr.clone());
    let unread = i64::try_from(messages.iter().filter(|(_, m)| !m.is_read).count()).unwrap_or(0);
    let message_count = i64::try_from(messages.len()).unwrap_or(0);
    let starred = messages.iter().any(|(_, m)| m.is_starred);
    let has_draft = messages.iter().any(|(_, m)| m.is_draft);
    let ids: Vec<i64> = messages.iter().map(|(id, _)| *id).collect();
    let placeholders = vec!["?"; ids.len()].join(",");
    let mut previews: Vec<AttachmentPreview> = Vec::new();
    let mut attachment_count = 0i64;
    {
        let mut stmt = tx.prepare(&format!(
            "SELECT COALESCE(filename, ''), kind, COALESCE(size_bytes, 0) FROM attachments
             WHERE is_inline = 0 AND message_id IN ({placeholders}) ORDER BY message_id, id"
        ))?;
        let rows = stmt.query_map(rusqlite::params_from_iter(&ids), |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
            ))
        })?;
        for row in rows {
            let (name, kind, size) = row?;
            attachment_count += 1;
            if previews.len() < 2 {
                previews.push(AttachmentPreview {
                    name,
                    kind: AttachmentKind::parse(&kind).unwrap_or(AttachmentKind::Other),
                    size,
                });
            }
        }
    }
    let subject = if first.subject.is_empty() {
        last.subject.clone()
    } else {
        first.subject.clone()
    };
    tx.execute(
        "UPDATE threads SET subject = ?2, snippet = ?3, participants = ?4, last_message_at = ?5,
            message_count = ?6, unread_count = ?7, starred = ?8, has_attachments = ?9,
            has_draft = ?10, category = ?11, attachment_count = ?12, attachment_preview = ?13,
            last_sender_addr = ?14
         WHERE id = ?1",
        params![
            thread,
            subject,
            last.snippet,
            serde_json::to_string(&participants)?,
            last.received_at,
            message_count,
            unread,
            starred,
            attachment_count > 0,
            has_draft,
            category,
            attachment_count,
            serde_json::to_string(&previews)?,
            last_sender,
        ],
    )?;
    crate::snooze::follow_sent(tx, thread)?;
    let mut snooze = crate::snooze::get(tx, thread)?;
    if let Some(s) = snooze
        && messages.iter().any(|(_, m)| {
            // "I am out of the office" is not the answer the user is waiting for.
            let counts = !s.waiting_reply || !m.is_automated;
            m.received_at > s.last_message_at && !m.sent_by_me && !m.is_draft && counts
        })
    {
        // Someone wrote again: there is nothing left to wait for.
        tx.execute("DELETE FROM snoozes WHERE thread_id = ?1", [thread])?;
        snooze = None;
    }
    let hidden = snooze.is_some_and(|s| !s.returned && !s.waiting_reply);
    // A reminder comes back on top of the list.
    let listed_at = snooze
        .filter(|s| s.returned)
        .map_or(last.received_at, |s| s.until.max(last.received_at));
    tx.execute("DELETE FROM thread_folders WHERE thread_id = ?1", [thread])?;
    // A message in the trash (or spam) is nowhere else, whatever other labels it keeps: Gmail
    // leaves SENT and DRAFT on what is thrown away.
    tx.execute(
        &format!(
            "INSERT OR IGNORE INTO thread_folders (thread_id, folder_id, last_message_at, unread, category)
             SELECT DISTINCT ?, mf.folder_id, ?, ?, ?
             FROM message_folders mf JOIN folders f ON f.id = mf.folder_id
             WHERE NOT (? AND COALESCE(f.role, '') = 'inbox')
               AND (COALESCE(f.role, '') IN ('trash', 'spam') OR NOT EXISTS (
                 SELECT 1 FROM message_folders o JOIN folders g ON g.id = o.folder_id
                 WHERE o.message_id = mf.message_id AND g.role IN ('trash', 'spam')))
               AND mf.message_id IN ({placeholders})"
        ),
        rusqlite::params_from_iter(
            [
                rusqlite::types::Value::from(thread),
                rusqlite::types::Value::from(listed_at),
                rusqlite::types::Value::from(i64::from(unread > 0)),
                rusqlite::types::Value::from(category),
                rusqlite::types::Value::from(i64::from(hidden)),
            ]
            .into_iter()
            .chain(ids.iter().map(|&i| rusqlite::types::Value::from(i))),
        ),
    )?;
    if snooze.is_some_and(|s| s.returned && s.waiting_reply) {
        // Nobody answered: it is shown in the inbox even if it only has what the user sent. On
        // Gmail that gets the label; on IMAP it cannot leave the folder of the sent messages.
        tx.execute(
            "INSERT OR IGNORE INTO thread_folders (thread_id, folder_id, last_message_at, unread, category)
             SELECT t.id, f.id, ?2, ?3, t.category FROM threads t
             JOIN folders f ON f.account_id = t.account_id AND f.role = 'inbox'
             JOIN accounts a ON a.id = t.account_id AND a.provider <> 'gmail'
             WHERE t.id = ?1 AND NOT EXISTS (
               SELECT 1 FROM thread_folders tf JOIN folders g ON g.id = tf.folder_id
               WHERE tf.thread_id = t.id AND g.role IN ('trash', 'spam'))",
            params![thread, listed_at, unread > 0],
        )?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Full-text index

/// (Re)writes the FTS row of a message from its columns, attachments and body text.
pub fn index_message(tx: &Transaction<'_>, id: i64) -> Result<()> {
    type IndexRow = (
        String,
        Option<String>,
        Option<String>,
        String,
        String,
        Option<String>,
    );
    let row: Option<IndexRow> = tx
        .query_row(
            "SELECT m.subject, m.from_name, m.from_addr, m.to_list, m.cc_list, b.text_plain
             FROM messages m LEFT JOIN message_bodies b ON b.message_id = m.id WHERE m.id = ?1",
            [id],
            |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                ))
            },
        )
        .optional()?;
    let Some((subject, from_name, from_addr, to, cc, body)) = row else {
        return Ok(());
    };
    let people = |list: &str| {
        parse_addresses(list)
            .into_iter()
            .map(|a| format!("{} {}", a.name.unwrap_or_default(), a.email))
            .collect::<Vec<_>>()
            .join(" ")
    };
    let from_text = format!(
        "{} {}",
        from_name.unwrap_or_default(),
        from_addr.unwrap_or_default()
    );
    let to_text = format!("{} {}", people(&to), people(&cc));
    let names: Vec<String> = {
        let mut stmt = tx.prepare(
            "SELECT filename FROM attachments WHERE message_id = ?1 AND filename IS NOT NULL",
        )?;
        stmt.query_map([id], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?
    };
    tx.execute("DELETE FROM messages_fts WHERE rowid = ?1", [id])?;
    tx.execute(
        "INSERT INTO messages_fts (rowid, subject, from_text, to_text, body, attachments)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![
            id,
            subject,
            from_text,
            to_text,
            body.unwrap_or_default(),
            names.join(" ")
        ],
    )?;
    Ok(())
}

/// Indexes again some messages, in order from `after`. Returns the last one and how many they
/// were, or `None` at the end.
pub fn reindex(tx: &Transaction<'_>, after: i64, count: u32) -> Result<Option<(i64, u32)>> {
    let ids: Vec<i64> = tx
        .prepare_cached("SELECT id FROM messages WHERE id > ?1 ORDER BY id LIMIT ?2")?
        .query_map(params![after, count], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    for id in &ids {
        index_message(tx, *id)?;
    }
    Ok(ids
        .last()
        .map(|last| (*last, u32::try_from(ids.len()).unwrap_or(u32::MAX))))
}

// ---------------------------------------------------------------------------------------------
// Bodies

#[derive(Debug, Clone)]
pub struct BodyRecord {
    pub text_plain: Option<String>,
    pub html_safe: Option<String>,
    pub remote_images: Vec<String>,
    pub trackers_blocked: i64,
    pub sanitizer_version: i64,
}

pub fn save_body(tx: &Transaction<'_>, message: i64, body: &BodyRecord) -> Result<()> {
    tx.execute(
        "INSERT INTO message_bodies (message_id, text_plain, html_safe, remote_images,
                                     trackers_blocked, sanitizer_version)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT (message_id) DO UPDATE SET text_plain = ?2, html_safe = ?3,
           remote_images = ?4, trackers_blocked = ?5, sanitizer_version = ?6",
        params![
            message,
            body.text_plain,
            body.html_safe,
            serde_json::to_string(&body.remote_images)?,
            body.trackers_blocked,
            body.sanitizer_version
        ],
    )?;
    tx.execute(
        "UPDATE messages SET body_state = 'full' WHERE id = ?1",
        [message],
    )?;
    index_message(tx, message)
}

pub fn set_body_state(tx: &Transaction<'_>, message: i64, state: &str) -> Result<()> {
    tx.execute(
        "UPDATE messages SET body_state = ?2 WHERE id = ?1",
        params![message, state],
    )?;
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Reading: thread lists

#[derive(Debug, Clone, Default)]
pub struct ThreadQuery {
    /// Folders to list; several folders (one per account) make the unified view.
    pub folders: Vec<i64>,
    pub category: Option<Category>,
    pub unread_only: bool,
    pub read_only: bool,
    pub attachments_only: bool,
    /// Keyset cursor: `(last_message_at, thread id)` of the last row already shown.
    pub before: Option<(i64, i64)>,
    pub limit: u32,
}

#[derive(Debug, Clone, Serialize)]
pub struct ThreadRow {
    pub id: i64,
    pub account_id: i64,
    pub subject: String,
    pub snippet: String,
    pub participants: Vec<Address>,
    pub last_message_at: i64,
    pub message_count: i64,
    pub unread_count: i64,
    pub starred: bool,
    pub has_attachments: bool,
    pub has_invite: bool,
    pub attachment_count: i64,
    pub attachment_preview: Vec<AttachmentPreview>,
    pub category: Category,
    pub last_sender: Option<String>,
    /// "Ricorda dopo": when it comes (or came) back to the inbox.
    pub snoozed_until: Option<i64>,
    pub snooze_returned: bool,
    /// That reminder is about an answer that did not come (or has not come yet).
    pub waiting_reply: bool,
}

const THREAD_COLUMNS: &str = "t.id, t.account_id, t.subject, t.snippet, t.participants,
    t.last_message_at, t.message_count, t.unread_count, t.starred, t.has_attachments,
    EXISTS(SELECT 1 FROM messages mi WHERE mi.thread_id = t.id AND mi.has_calendar_invite = 1),
    t.attachment_count, t.attachment_preview, t.category, t.last_sender_addr,
    (SELECT s.until FROM snoozes s WHERE s.thread_id = t.id),
    COALESCE((SELECT s.returned FROM snoozes s WHERE s.thread_id = t.id), 0),
    COALESCE((SELECT s.waiting_reply FROM snoozes s WHERE s.thread_id = t.id), 0)";

fn thread_from_row(r: &Row<'_>) -> rusqlite::Result<ThreadRow> {
    let participants: String = r.get(4)?;
    let preview: String = r.get(12)?;
    let category: String = r.get(13)?;
    Ok(ThreadRow {
        id: r.get(0)?,
        account_id: r.get(1)?,
        subject: r.get(2)?,
        snippet: r.get(3)?,
        participants: parse_addresses(&participants),
        last_message_at: r.get(5)?,
        message_count: r.get(6)?,
        unread_count: r.get(7)?,
        starred: r.get(8)?,
        has_attachments: r.get(9)?,
        has_invite: r.get(10)?,
        attachment_count: r.get(11)?,
        attachment_preview: serde_json::from_str(&preview).unwrap_or_default(),
        category: Category::parse(&category).unwrap_or(Category::People),
        last_sender: r.get(14)?,
        snoozed_until: r.get(15)?,
        snooze_returned: r.get(16)?,
        waiting_reply: r.get(17)?,
    })
}

/// One page of a folder (or of several, for the unified view), newest first, by keyset.
///
/// Each folder gives its own first `limit` threads straight from its index; the pages are then
/// merged here. One `IN (…)` query would have to read and sort every thread of the folders.
pub fn list_threads(conn: &Connection, q: &ThreadQuery) -> Result<Vec<ThreadRow>> {
    let mut sql = String::from(
        "SELECT tf.last_message_at, tf.thread_id FROM thread_folders tf WHERE tf.folder_id = ?",
    );
    let mut args: Vec<rusqlite::types::Value> = vec![0.into()];
    if let Some(c) = q.category {
        sql.push_str(" AND tf.category = ?");
        args.push(c.as_str().to_owned().into());
    }
    if q.unread_only {
        sql.push_str(" AND tf.unread = 1");
    }
    if q.read_only {
        sql.push_str(" AND tf.unread = 0");
    }
    if q.attachments_only {
        sql.push_str(
            " AND (SELECT t.has_attachments FROM threads t WHERE t.id = tf.thread_id) = 1",
        );
    }
    if let Some((at, id)) = q.before {
        // The first condition is implied by the second, but it lets SQLite seek in the index.
        sql.push_str(
            " AND tf.last_message_at <= ? AND (tf.last_message_at, tf.thread_id) < (?, ?)",
        );
        args.push(at.into());
        args.push(at.into());
        args.push(id.into());
    }
    sql.push_str(" ORDER BY tf.last_message_at DESC, tf.thread_id DESC LIMIT ?");
    let limit = q.limit.clamp(1, 500);
    args.push(i64::from(limit).into());

    let mut stmt = conn.prepare_cached(&sql)?;
    // A thread in two of the listed folders (unified view of several labels) appears once.
    let mut page: BTreeSet<(i64, i64)> = BTreeSet::new();
    for &folder in &q.folders {
        args[0] = folder.into();
        let rows = stmt.query_map(rusqlite::params_from_iter(&args), |r| {
            Ok((r.get(0)?, r.get(1)?))
        })?;
        for row in rows {
            page.insert(row?);
        }
    }
    let ids: Vec<i64> = page
        .into_iter()
        .rev()
        .take(limit as usize)
        .map(|(_, id)| id)
        .collect();
    threads_by_id(conn, &ids)
}

/// Threads by id, in the order of `ids`.
pub fn threads_by_id(conn: &Connection, ids: &[i64]) -> Result<Vec<ThreadRow>> {
    let mut stmt = conn.prepare_cached(&format!(
        "SELECT {THREAD_COLUMNS} FROM threads t WHERE t.id = ?1"
    ))?;
    let mut out = Vec::with_capacity(ids.len());
    for id in ids {
        out.extend(stmt.query_row([id], thread_from_row).optional()?);
    }
    Ok(out)
}

/// The unread threads of some folders, or only those of a category.
pub fn unread_threads(
    conn: &Connection,
    folders: &[i64],
    category: Option<Category>,
) -> Result<Vec<i64>> {
    let rows = conn
        .prepare_cached(
            "SELECT DISTINCT thread_id FROM thread_folders
             WHERE unread = 1 AND folder_id IN (SELECT value FROM json_each(?1))
               AND (?2 IS NULL OR category = ?2)",
        )?
        .query_map(
            params![
                serde_json::to_string(folders)?,
                category.map(Category::as_str)
            ],
            |r| r.get(0),
        )?
        .collect::<rusqlite::Result<_>>()?;
    Ok(rows)
}

/// Number of threads per category in the given folders (Smart Inbox headers and tabs).
pub fn category_counts(conn: &Connection, folders: &[i64]) -> Result<Vec<(Category, i64, i64)>> {
    if folders.is_empty() {
        return Ok(Vec::new());
    }
    let sql = format!(
        "SELECT category, COUNT(DISTINCT thread_id), COUNT(DISTINCT CASE WHEN unread THEN thread_id END)
         FROM thread_folders WHERE folder_id IN ({}) GROUP BY category",
        vec!["?"; folders.len()].join(",")
    );
    let mut stmt = conn.prepare_cached(&sql)?;
    let rows = stmt.query_map(rusqlite::params_from_iter(folders), |r| {
        Ok((r.get::<_, String>(0)?, r.get(1)?, r.get(2)?))
    })?;
    let mut out = Vec::new();
    for row in rows {
        let (c, total, unread) = row?;
        if let Some(c) = Category::parse(&c) {
            out.push((c, total, unread));
        }
    }
    Ok(out)
}

// ---------------------------------------------------------------------------------------------
// Reading: one thread

#[derive(Debug, Clone, Serialize)]
pub struct AttachmentRow {
    pub id: i64,
    pub message_id: i64,
    pub part_id: String,
    pub remote_id: Option<String>,
    pub filename: Option<String>,
    pub mime_type: String,
    pub size_bytes: Option<i64>,
    pub content_id: Option<String>,
    pub is_inline: bool,
    pub kind: AttachmentKind,
    pub has_thumbnail: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct MessageRow {
    pub id: i64,
    pub account_id: i64,
    pub thread_id: i64,
    pub remote_id: Option<String>,
    pub subject: String,
    pub from: Option<Address>,
    pub to: Vec<Address>,
    pub cc: Vec<Address>,
    pub reply_to: Vec<Address>,
    pub sent_at: Option<i64>,
    pub received_at: i64,
    pub snippet: String,
    pub is_read: bool,
    pub is_starred: bool,
    pub is_draft: bool,
    pub has_calendar_invite: bool,
    pub list_unsubscribe: Option<String>,
    /// A request to the address of `list_unsubscribe` is enough (RFC 8058).
    pub one_click_unsubscribe: bool,
    pub category: Category,
    pub category_source: CategorySource,
    pub category_reason: Option<String>,
    pub body_state: String,
    pub attachments: Vec<AttachmentRow>,
}

#[derive(Debug, Clone)]
pub struct StoredBody {
    pub text_plain: Option<String>,
    pub html_safe: Option<String>,
    pub remote_images: Vec<String>,
    pub trackers_blocked: i64,
    pub sanitizer_version: i64,
}

const MESSAGE_COLUMNS: &str = "id, account_id, thread_id, remote_id, subject, from_name,
    from_addr, to_list, cc_list, reply_to, sent_at, received_at, snippet, is_read, is_starred,
    is_draft, has_calendar_invite, list_unsubscribe, category, category_source,
    category_reason, body_state, one_click_unsubscribe";

fn message_from_row(r: &Row<'_>) -> rusqlite::Result<MessageRow> {
    let from_addr: Option<String> = r.get(6)?;
    let to: String = r.get(7)?;
    let cc: String = r.get(8)?;
    let reply_to: String = r.get(9)?;
    let category: String = r.get(18)?;
    let source: String = r.get(19)?;
    Ok(MessageRow {
        id: r.get(0)?,
        account_id: r.get(1)?,
        thread_id: r.get(2)?,
        remote_id: r.get(3)?,
        subject: r.get(4)?,
        from: from_addr.map(|email| Address {
            name: r.get(5).ok().flatten(),
            email,
        }),
        to: parse_addresses(&to),
        cc: parse_addresses(&cc),
        reply_to: parse_addresses(&reply_to),
        sent_at: r.get(10)?,
        received_at: r.get(11)?,
        snippet: r.get(12)?,
        is_read: r.get(13)?,
        is_starred: r.get(14)?,
        is_draft: r.get(15)?,
        has_calendar_invite: r.get(16)?,
        list_unsubscribe: r.get(17)?,
        category: Category::parse(&category).unwrap_or(Category::People),
        category_source: CategorySource::parse(&source).unwrap_or(CategorySource::Heuristic),
        category_reason: r.get(20)?,
        body_state: r.get(21)?,
        one_click_unsubscribe: r.get(22)?,
        attachments: Vec::new(),
    })
}

pub fn get_thread(conn: &Connection, thread: i64) -> Result<Option<(ThreadRow, Vec<MessageRow>)>> {
    let Some(row) = conn
        .query_row(
            &format!("SELECT {THREAD_COLUMNS} FROM threads t WHERE t.id = ?1"),
            [thread],
            thread_from_row,
        )
        .optional()?
    else {
        return Ok(None);
    };
    let mut messages: Vec<MessageRow> = {
        let mut stmt = conn.prepare_cached(&format!(
            "SELECT {MESSAGE_COLUMNS} FROM messages WHERE thread_id = ?1 ORDER BY received_at, id"
        ))?;
        stmt.query_map([thread], message_from_row)?
            .collect::<rusqlite::Result<_>>()?
    };
    for m in &mut messages {
        m.attachments = attachments_of(conn, m.id)?;
    }
    Ok(Some((row, messages)))
}

pub fn get_message(conn: &Connection, id: i64) -> Result<Option<MessageRow>> {
    let Some(mut m) = conn
        .query_row(
            &format!("SELECT {MESSAGE_COLUMNS} FROM messages WHERE id = ?1"),
            [id],
            message_from_row,
        )
        .optional()?
    else {
        return Ok(None);
    };
    m.attachments = attachments_of(conn, id)?;
    Ok(Some(m))
}

pub fn attachments_of(conn: &Connection, message: i64) -> Result<Vec<AttachmentRow>> {
    let mut stmt = conn.prepare_cached(
        "SELECT id, message_id, part_id, remote_id, filename, mime_type, size_bytes, content_id,
                is_inline, kind, thumbnail IS NOT NULL
         FROM attachments WHERE message_id = ?1 ORDER BY id",
    )?;
    let rows = stmt.query_map([message], |r| {
        let kind: String = r.get(9)?;
        Ok(AttachmentRow {
            id: r.get(0)?,
            message_id: r.get(1)?,
            part_id: r.get(2)?,
            remote_id: r.get(3)?,
            filename: r.get(4)?,
            mime_type: r.get(5)?,
            size_bytes: r.get(6)?,
            content_id: r.get(7)?,
            is_inline: r.get(8)?,
            kind: AttachmentKind::parse(&kind).unwrap_or(AttachmentKind::Other),
            has_thumbnail: r.get(10)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub fn get_attachment(conn: &Connection, id: i64) -> Result<Option<AttachmentRow>> {
    let Some(message) = conn
        .query_row(
            "SELECT message_id FROM attachments WHERE id = ?1",
            [id],
            |r| r.get::<_, i64>(0),
        )
        .optional()?
    else {
        return Ok(None);
    };
    Ok(attachments_of(conn, message)?
        .into_iter()
        .find(|a| a.id == id))
}

pub fn get_body(conn: &Connection, message: i64) -> Result<Option<StoredBody>> {
    Ok(conn
        .query_row(
            "SELECT text_plain, html_safe, remote_images, trackers_blocked, sanitizer_version
             FROM message_bodies WHERE message_id = ?1",
            [message],
            |r| {
                let images: String = r.get(2)?;
                Ok(StoredBody {
                    text_plain: r.get(0)?,
                    html_safe: r.get(1)?,
                    remote_images: serde_json::from_str(&images).unwrap_or_default(),
                    trackers_blocked: r.get(3)?,
                    sanitizer_version: r.get(4)?,
                })
            },
        )
        .optional()?)
}

/// Messages of the account whose body is not downloaded yet, newest first (prefetch).
pub fn messages_without_body(
    conn: &Connection,
    account: i64,
    limit: u32,
) -> Result<Vec<(i64, String)>> {
    let mut stmt = conn.prepare_cached(
        "SELECT id, remote_id FROM messages
         WHERE account_id = ?1 AND body_state IN ('none', 'error') AND remote_id IS NOT NULL
         ORDER BY received_at DESC LIMIT ?2",
    )?;
    let rows = stmt.query_map(params![account, limit], |r| Ok((r.get(0)?, r.get(1)?)))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

// ---------------------------------------------------------------------------------------------
// Classifier facts

/// What the classifier needs to know from the database about a sender.
#[derive(Debug, Clone, Default)]
pub struct SenderFacts {
    /// A rule set by the user for this sender, its domain or the list id.
    pub rule: Option<(Category, String)>,
    /// What the user's corrections say about this sender, the latest first.
    pub lessons: Vec<Lesson>,
    /// How many times the user wrote to this address.
    pub sent_count: i64,
}

pub fn sender_facts(conn: &Connection, email: &str, list_id: Option<&str>) -> Result<SenderFacts> {
    let email = email.to_lowercase();
    let domain = email.rsplit_once('@').map_or("", |(_, d)| d).to_owned();
    let mut rule = None;
    for (scope, value) in [
        ("sender", Some(email.clone())),
        ("domain", Some(domain)),
        ("list_id", list_id.map(str::to_lowercase)),
    ] {
        let Some(value) = value else { continue };
        let found: Option<String> = conn
            .query_row(
                "SELECT category FROM category_rules WHERE scope = ?1 AND value = ?2",
                params![scope, value],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(c) = found.as_deref().and_then(Category::parse) {
            rule = Some((c, format!("{scope}:{value}")));
            break;
        }
    }
    let sent_count = conn
        .query_row(
            "SELECT sent_count FROM known_addresses WHERE email = ?1",
            [&email],
            |r| r.get(0),
        )
        .optional()?
        .unwrap_or(0);
    Ok(SenderFacts {
        rule,
        lessons: lessons::of_sender(conn, &email)?,
        sent_count,
    })
}

/// Records the recipients of a message the user sent (People heuristic, autocomplete).
pub fn note_sent_to(tx: &Transaction<'_>, recipients: &[Address], at: i64) -> Result<()> {
    for a in recipients {
        tx.execute(
            "INSERT INTO known_addresses (email, name, sent_count, last_used_at) VALUES (?1, ?2, 1, ?3)
             ON CONFLICT (email) DO UPDATE SET sent_count = sent_count + 1,
               name = COALESCE(?2, name), last_used_at = MAX(last_used_at, ?3)",
            params![a.email.to_lowercase(), a.name, at],
        )?;
    }
    Ok(())
}

pub fn note_received_from(tx: &Transaction<'_>, from: &Address, at: i64) -> Result<()> {
    tx.execute(
        "INSERT INTO known_addresses (email, name, received_count, last_used_at) VALUES (?1, ?2, 1, ?3)
         ON CONFLICT (email) DO UPDATE SET received_count = received_count + 1,
           name = COALESCE(name, ?2), last_used_at = MAX(last_used_at, ?3)",
        params![from.email.to_lowercase(), from.name, at],
    )?;
    Ok(())
}

/// The message with this `Message-ID` was sent by the user (it is in the Sent folder).
pub fn is_my_message(conn: &Connection, account: i64, message_id_hdr: &str) -> Result<bool> {
    Ok(conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM messages m
           JOIN message_folders mf ON mf.message_id = m.id
           JOIN folders f ON f.id = mf.folder_id
           WHERE m.account_id = ?1 AND m.message_id_hdr = ?2 AND f.role = 'sent')",
        params![account, message_id_hdr],
        |r| r.get(0),
    )?)
}

/// Which of `ids` are cached.
pub fn cached_ids(conn: &Connection, account: i64, ids: &[String]) -> Result<BTreeSet<String>> {
    let mut stmt = conn.prepare_cached(
        "SELECT remote_id FROM messages
         WHERE account_id = ?1 AND remote_id IN (SELECT value FROM json_each(?2))",
    )?;
    let rows = stmt.query_map(params![account, serde_json::to_string(ids)?], |r| r.get(0))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Among `ids`, the cached messages whose body is missing: remote id → message id.
pub fn cached_without_body(
    conn: &Connection,
    account: i64,
    ids: &[String],
) -> Result<HashMap<String, i64>> {
    let mut stmt = conn.prepare_cached(
        "SELECT remote_id, id FROM messages
         WHERE account_id = ?1 AND body_state <> 'full'
           AND remote_id IN (SELECT value FROM json_each(?2))",
    )?;
    let rows = stmt.query_map(params![account, serde_json::to_string(ids)?], |r| {
        Ok((r.get(0)?, r.get(1)?))
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// When the oldest of `ids` was received.
pub fn oldest_received(conn: &Connection, account: i64, ids: &[String]) -> Result<Option<i64>> {
    Ok(conn.query_row(
        "SELECT MIN(received_at) FROM messages
         WHERE account_id = ?1 AND remote_id IN (SELECT value FROM json_each(?2))",
        params![account, serde_json::to_string(ids)?],
        |r| r.get(0),
    )?)
}

pub fn count_messages(conn: &Connection, account: i64) -> Result<i64> {
    Ok(conn.query_row(
        "SELECT COUNT(*) FROM messages WHERE account_id = ?1",
        [account],
        |r| r.get(0),
    )?)
}

/// The labels created by the user: name → remote id.
pub fn user_labels(conn: &Connection, account: i64) -> Result<HashMap<String, String>> {
    let mut stmt = conn.prepare(
        "SELECT name, remote_id FROM folders
         WHERE account_id = ?1 AND role = 'custom' AND remote_id NOT LIKE 'CATEGORY_%'",
    )?;
    let rows = stmt.query_map([account], |r| Ok((r.get(0)?, r.get(1)?)))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Gives a message without a preview the first words of its text. Returns the thread to
/// refresh if anything changed.
pub fn fill_snippet(tx: &Transaction<'_>, message: i64, snippet: &str) -> Result<Option<i64>> {
    if snippet.is_empty() {
        return Ok(None);
    }
    Ok(tx
        .query_row(
            "UPDATE messages SET snippet = ?2 WHERE id = ?1 AND snippet = '' RETURNING thread_id",
            params![message, snippet],
            |r| r.get(0),
        )
        .optional()?)
}

/// Remote id of a message and of its account (to download its body or attachments).
pub fn message_remote(conn: &Connection, id: i64) -> Result<Option<(i64, String)>> {
    Ok(conn
        .query_row(
            "SELECT account_id, remote_id FROM messages WHERE id = ?1 AND remote_id IS NOT NULL",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?)
}

// ---------------------------------------------------------------------------------------------
// Remote content

/// Remote images are allowed for this sender or its domain.
pub fn remote_content_allowed(conn: &Connection, sender: &str) -> Result<bool> {
    let sender = sender.to_lowercase();
    let domain = sender.rsplit_once('@').map_or("", |(_, d)| d).to_owned();
    Ok(conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM remote_content_allow
           WHERE (scope = 'sender' AND value = ?1) OR (scope = 'domain' AND value = ?2))",
        params![sender, domain],
        |r| r.get(0),
    )?)
}

/// `scope` is `sender` or `domain`; `value` is the address or the domain.
pub fn allow_remote_content(tx: &Transaction<'_>, scope: &str, value: &str) -> Result<()> {
    tx.execute(
        "INSERT OR IGNORE INTO remote_content_allow (scope, value, created_at) VALUES (?1, ?2, ?3)",
        params![scope, value.to_lowercase(), now_ms()],
    )?;
    Ok(())
}

/// The inline part of a message with this `Content-ID`.
pub fn attachment_by_content_id(
    conn: &Connection,
    message: i64,
    content_id: &str,
) -> Result<Option<AttachmentRow>> {
    Ok(attachments_of(conn, message)?.into_iter().find(|a| {
        a.content_id
            .as_deref()
            .is_some_and(|c| c.eq_ignore_ascii_case(content_id))
    }))
}

// ---------------------------------------------------------------------------------------------
// Smart Inbox corrections (`docs/UI_SPEC.md` §4.2)

/// A rule "always this category for this sender / domain".
#[derive(Debug, Clone, Serialize)]
pub struct CategoryRule {
    pub id: i64,
    /// `sender`, `domain` or `list_id`.
    pub scope: String,
    pub value: String,
    pub category: Category,
    pub created_at: i64,
}

/// `(id, sender, subject, category, where the category came from)`.
type Received = (i64, Option<String>, String, String, String);

/// The latest message of a thread that the user did not send.
fn latest_received(conn: &Connection, thread: i64) -> Result<Option<Received>> {
    Ok(conn
        .query_row(
            "SELECT m.id, lower(m.from_addr), COALESCE(m.subject, ''), m.category,
                    m.category_source FROM messages m
             WHERE m.thread_id = ?1 AND m.is_draft = 0
               AND NOT EXISTS (SELECT 1 FROM message_folders mf JOIN folders f ON f.id = mf.folder_id
                               WHERE mf.message_id = m.id AND f.role = 'sent')
             ORDER BY m.received_at DESC, m.id DESC LIMIT 1",
            [thread],
            |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, Option<String>>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                ))
            },
        )
        .optional()?)
}

/// What a change of category is about to touch, to take it back with [`restore_category`].
#[derive(Debug, Clone)]
pub struct CategoryBefore {
    /// `(id, category, category_source, category_reason)`.
    messages: Vec<(i64, String, String, Option<String>)>,
    /// `sender` or `domain`, and which one.
    about: Option<(&'static str, String)>,
    lessons: Vec<lessons::Lesson>,
    /// The category and the date of the rule there was.
    rule: Option<(String, i64)>,
}

/// Call it right before [`set_thread_category`], with the same arguments.
pub fn category_before(
    tx: &Transaction<'_>,
    thread: i64,
    scope: &str,
) -> Result<Option<CategoryBefore>> {
    const COLUMNS: &str = "SELECT id, category, category_source, category_reason FROM messages";

    let Some((message, from, ..)) = latest_received(tx, thread)? else {
        return Ok(None);
    };
    let about = from
        .filter(|f| !f.is_empty() && scope != "message")
        .map(|from| match from.rsplit_once('@') {
            Some((_, domain)) if scope == "domain" => ("domain", domain.to_owned()),
            _ => ("sender", from),
        });
    let read = |r: &Row<'_>| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?));
    let messages = match &about {
        // A rule touches everything that came from there.
        Some((kind, value)) if scope != "similar" => tx
            .prepare(&format!(
                "{COLUMNS} WHERE lower(from_addr) {}",
                if *kind == "domain" {
                    "LIKE '%@' || ?1"
                } else {
                    "= ?1"
                }
            ))?
            .query_map([value], read)?
            .collect::<rusqlite::Result<_>>()?,
        _ => tx
            .prepare(&format!("{COLUMNS} WHERE id = ?1"))?
            .query_map([message], read)?
            .collect::<rusqlite::Result<_>>()?,
    };
    let (lessons, rule) = match &about {
        Some((kind, value)) => (
            lessons::about(tx, kind, value)?,
            tx.query_row(
                "SELECT category, created_at FROM category_rules WHERE scope = ?1 AND value = ?2",
                params![kind, value],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?,
        ),
        None => (Vec::new(), None),
    };
    Ok(Some(CategoryBefore {
        messages,
        about,
        lessons,
        rule,
    }))
}

/// Takes back a change of category, with what it taught.
pub fn restore_category(tx: &Transaction<'_>, before: &CategoryBefore) -> Result<()> {
    let mut threads = BTreeSet::new();
    for (id, category, source, reason) in &before.messages {
        let thread: Option<i64> = tx
            .prepare_cached(
                "UPDATE messages SET category = ?2, category_source = ?3, category_reason = ?4
                 WHERE id = ?1 RETURNING thread_id",
            )?
            .query_row(params![id, category, source, reason], |r| r.get(0))
            .optional()?;
        threads.extend(thread);
    }
    if let Some((kind, value)) = &before.about {
        lessons::restore(tx, kind, value, &before.lessons)?;
        tx.execute(
            "DELETE FROM category_rules WHERE scope = ?1 AND value = ?2",
            params![kind, value],
        )?;
        if let Some((category, at)) = &before.rule {
            tx.execute(
                "INSERT INTO category_rules (scope, value, category, created_at)
                 VALUES (?1, ?2, ?3, ?4)",
                params![kind, value, category, at],
            )?;
        }
    }
    refresh_threads(tx, &threads)
}

/// Moves a thread to `category`, judged by its latest message from someone else.
///
/// `scope` is `message` (only that message), `similar` (that message, and the next ones like it:
/// see [`lessons`]), `sender` or `domain`: the latter two save a rule and apply it at once to
/// every cached message from that sender or domain. Returns how many threads changed.
pub fn set_thread_category(
    tx: &Transaction<'_>,
    thread: i64,
    category: Category,
    scope: &str,
) -> Result<usize> {
    let latest = latest_received(tx, thread)?;
    let Some((message, from, subject, current, source)) = latest else {
        return Ok(0);
    };
    if let (Some(from), "similar") = (from.as_deref().filter(|f| !f.is_empty()), scope) {
        let before = (
            Category::parse(&current).unwrap_or(Category::People),
            CategorySource::parse(&source).unwrap_or(CategorySource::Heuristic),
        );
        lessons::learn(tx, from, &subject, category, before)?;
    }
    let cat = category.as_str();
    let mut threads = BTreeSet::new();
    match from {
        Some(from) if matches!(scope, "sender" | "domain") => {
            let value = if scope == "domain" {
                from.rsplit_once('@')
                    .map_or(from.as_str(), |(_, d)| d)
                    .to_owned()
            } else {
                from.clone()
            };
            if value.is_empty() {
                return Ok(0);
            }
            tx.execute(
                "INSERT INTO category_rules (scope, value, category, created_at) VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT (scope, value) DO UPDATE SET category = ?3, created_at = ?4",
                params![scope, value, cat, now_ms()],
            )?;
            lessons::superseded(tx, scope, &value)?;
            // The rule holds for this one too, even if it was moved by hand before.
            tx.execute(
                "UPDATE messages SET category_source = 'heuristic' WHERE id = ?1",
                [message],
            )?;
            threads.extend(apply_rule(tx, scope, &value, category)?);
        }
        _ => {
            tx.execute(
                "UPDATE messages SET category = ?2, category_source = 'user', category_reason = 'user'
                 WHERE id = ?1",
                params![message, cat],
            )?;
            threads.insert(thread);
        }
    }
    refresh_threads(tx, &threads)?;
    Ok(threads.len())
}

/// Gives the category of a rule to the cached messages it is about, except those the user moved
/// by hand. Returns their threads.
pub(crate) fn apply_rule(
    tx: &Transaction<'_>,
    scope: &str,
    value: &str,
    category: Category,
) -> Result<Vec<i64>> {
    let filter = if scope == "domain" {
        "category_source <> 'user' AND lower(from_addr) LIKE '%@' || ?1"
    } else {
        "category_source <> 'user' AND lower(from_addr) = ?1"
    };
    let threads = tx
        .prepare(&format!(
            "SELECT DISTINCT thread_id FROM messages WHERE {filter}"
        ))?
        .query_map([value], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    tx.execute(
        &format!(
            "UPDATE messages SET category = ?2, category_source = 'rule', category_reason = ?3
             WHERE {filter}"
        ),
        params![value, category.as_str(), format!("rule:{scope}:{value}")],
    )?;
    Ok(threads)
}

pub fn list_category_rules(conn: &Connection) -> Result<Vec<CategoryRule>> {
    let mut stmt = conn.prepare(
        "SELECT id, scope, value, category, created_at FROM category_rules
         ORDER BY created_at DESC, id DESC",
    )?;
    let rows = stmt.query_map([], |r| {
        let category: String = r.get(3)?;
        Ok(CategoryRule {
            id: r.get(0)?,
            scope: r.get(1)?,
            value: r.get(2)?,
            category: Category::parse(&category).unwrap_or(Category::People),
            created_at: r.get(4)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Removes a rule. Messages keep their category; new ones are classified as usual.
pub fn delete_category_rule(tx: &Transaction<'_>, id: i64) -> Result<bool> {
    Ok(tx.execute("DELETE FROM category_rules WHERE id = ?1", [id])? == 1)
}

// ---------------------------------------------------------------------------------------------
// Privacy: senders whose images always load, and the avatar cache

/// A sender or domain whose remote images always load.
#[derive(Debug, Clone)]
pub struct RemoteAllowed {
    pub id: i64,
    /// `sender` or `domain`.
    pub scope: String,
    pub value: String,
}

pub fn list_remote_allowed(conn: &Connection) -> Result<Vec<RemoteAllowed>> {
    let mut stmt = conn.prepare(
        "SELECT id, scope, value FROM remote_content_allow ORDER BY created_at DESC, id DESC",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(RemoteAllowed {
            id: r.get(0)?,
            scope: r.get(1)?,
            value: r.get(2)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub fn remove_remote_allowed(tx: &Transaction<'_>, id: i64) -> Result<()> {
    tx.execute("DELETE FROM remote_content_allow WHERE id = ?1", [id])?;
    Ok(())
}

/// What the avatar service may do for an address.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SenderKind {
    /// Wrote at least one message that is not in spam or trash. Nothing is requested for the
    /// others: their domains must not learn that the message was seen.
    pub trusted: bool,
    /// Writes automatically (a company or a service): it may have a logo.
    pub automated: bool,
}

pub fn sender_kind(conn: &Connection, email: &str) -> Result<SenderKind> {
    Ok(conn
        .prepare_cached(
            "SELECT COUNT(*), COALESCE(MAX(is_automated = 1
                    OR category IN ('notifications', 'newsletters')), 0)
             FROM (SELECT m.is_automated, m.category FROM messages m
                   WHERE m.from_addr = ?1 AND NOT EXISTS (
                     SELECT 1 FROM message_folders mf JOIN folders f ON f.id = mf.folder_id
                     WHERE mf.message_id = m.id AND f.role IN ('spam', 'trash'))
                   LIMIT 50)",
        )?
        .query_row([email], |r| {
            Ok(SenderKind {
                trusted: r.get::<_, i64>(0)? > 0,
                automated: r.get(1)?,
            })
        })?)
}

/// Found pictures are asked again after a week, missing ones after a month.
const AVATAR_FOUND_MS: i64 = 7 * 86_400_000;
const AVATAR_MISSING_MS: i64 = 30 * 86_400_000;

/// A cached answer still valid at `now`: `Some(None)` means "known to have no picture".
#[allow(clippy::option_option, reason = "unknown and known-missing differ")]
pub fn cached_avatar(conn: &Connection, key: &str, now: i64) -> Result<Option<Option<Vec<u8>>>> {
    Ok(conn
        .prepare_cached("SELECT image FROM avatars WHERE key = ?1 AND expires_at > ?2")?
        .query_row(params![key, now], |r| r.get(0))
        .optional()?)
}

/// Remembers a picture (`source`, WebP) or that there is none.
pub fn save_avatar(
    tx: &Transaction<'_>,
    key: &str,
    found: Option<(&str, &[u8])>,
    now: i64,
) -> Result<()> {
    let shape = if key.starts_with("domain:") {
        "rounded"
    } else {
        "circle"
    };
    let ttl = if found.is_some() {
        AVATAR_FOUND_MS
    } else {
        AVATAR_MISSING_MS
    };
    tx.execute(
        "INSERT OR REPLACE INTO avatars (key, source, shape, image, fetched_at, expires_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![
            key,
            found.map_or("none", |f| f.0),
            shape,
            found.map(|f| f.1),
            now,
            now + ttl
        ],
    )?;
    Ok(())
}

/// Forgets every picture: the sources changed, so old answers no longer hold.
pub fn clear_avatars(tx: &Transaction<'_>) -> Result<()> {
    tx.execute("DELETE FROM avatars", [])?;
    Ok(())
}
