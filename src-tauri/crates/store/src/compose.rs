//! Drafts, their attachments, signatures, templates and address suggestions.

use flymail_core::mail::Address;
use rusqlite::{Connection, OptionalExtension, Row, Transaction, params};
use serde::{Deserialize, Serialize};

use crate::StoreError;
use crate::mail::now_ms;

type Result<T> = std::result::Result<T, StoreError>;

/// A file attached to a draft or a template.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct File {
    /// Key in `blobs`, or empty when the file is an attachment of a received message.
    #[serde(default)]
    pub key: String,
    /// Attachment of a received message (forwarding), downloaded when the message is sent.
    #[serde(default)]
    pub attachment_id: Option<i64>,
    pub filename: String,
    pub mime: String,
    pub size: i64,
}

#[derive(Debug, Clone, Default)]
pub struct DraftRow {
    pub id: i64,
    pub account_id: i64,
    /// `new`, `reply`, `reply_all` or `forward`.
    pub mode: String,
    /// The message being answered or forwarded.
    pub source_message_id: Option<i64>,
    pub to: Vec<Address>,
    pub cc: Vec<Address>,
    pub bcc: Vec<Address>,
    pub subject: String,
    pub body_html: String,
    pub quote_html: String,
    pub attachments: Vec<File>,
    pub signature_id: Option<i64>,
    /// Tell the user if nobody answers within these days.
    pub follow_up_days: Option<u32>,
    /// `editing`, `queued`, `sending` or `failed`.
    pub state: String,
    pub send_at: Option<i64>,
    pub updated_at: i64,
    pub last_error: Option<String>,
    pub remote_draft_id: Option<String>,
    pub remote_message_id: Option<String>,
}

const COLUMNS: &str = "id, account_id, mode, source_message_id, to_list, cc_list, bcc_list,
    subject, body_html, quote_html, attachments, signature_id, state, send_at, updated_at,
    last_error, remote_draft_id, remote_message_id, follow_up_days";

fn draft_from_row(r: &Row<'_>) -> rusqlite::Result<DraftRow> {
    let list = |i: usize| -> rusqlite::Result<Vec<Address>> {
        Ok(serde_json::from_str(&r.get::<_, String>(i)?).unwrap_or_default())
    };
    Ok(DraftRow {
        id: r.get(0)?,
        account_id: r.get(1)?,
        mode: r.get(2)?,
        source_message_id: r.get(3)?,
        to: list(4)?,
        cc: list(5)?,
        bcc: list(6)?,
        subject: r.get(7)?,
        body_html: r.get(8)?,
        quote_html: r.get(9)?,
        attachments: serde_json::from_str(&r.get::<_, String>(10)?).unwrap_or_default(),
        signature_id: r.get(11)?,
        state: r.get(12)?,
        send_at: r.get(13)?,
        updated_at: r.get(14)?,
        last_error: r.get(15)?,
        remote_draft_id: r.get(16)?,
        remote_message_id: r.get(17)?,
        follow_up_days: r.get(18)?,
    })
}

/// Inserts a draft (its `id`, `state` and remote ids are ignored). Returns its id.
pub fn insert_draft(tx: &Transaction<'_>, d: &DraftRow) -> Result<i64> {
    tx.execute(
        "INSERT INTO drafts (account_id, mode, source_message_id, to_list, cc_list, bcc_list,
            subject, body_html, quote_html, attachments, signature_id, updated_at,
            follow_up_days)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
        params![
            d.account_id,
            d.mode,
            d.source_message_id,
            serde_json::to_string(&d.to)?,
            serde_json::to_string(&d.cc)?,
            serde_json::to_string(&d.bcc)?,
            d.subject,
            d.body_html,
            d.quote_html,
            serde_json::to_string(&d.attachments)?,
            d.signature_id,
            now_ms(),
            d.follow_up_days
        ],
    )?;
    Ok(tx.last_insert_rowid())
}

/// Saves what the user can change. Drafts being sent are left alone; returns whether it saved.
pub fn update_draft(tx: &Transaction<'_>, d: &DraftRow) -> Result<bool> {
    Ok(tx.execute(
        "UPDATE drafts SET account_id = ?2, to_list = ?3, cc_list = ?4, bcc_list = ?5,
            subject = ?6, body_html = ?7, quote_html = ?8, attachments = ?9, signature_id = ?10,
            updated_at = ?11, state = 'editing', last_error = NULL, follow_up_days = ?12
         WHERE id = ?1 AND state IN ('editing', 'failed')",
        params![
            d.id,
            d.account_id,
            serde_json::to_string(&d.to)?,
            serde_json::to_string(&d.cc)?,
            serde_json::to_string(&d.bcc)?,
            d.subject,
            d.body_html,
            d.quote_html,
            serde_json::to_string(&d.attachments)?,
            d.signature_id,
            now_ms(),
            d.follow_up_days
        ],
    )? > 0)
}

pub fn get_draft(conn: &Connection, id: i64) -> Result<Option<DraftRow>> {
    Ok(conn
        .query_row(
            &format!("SELECT {COLUMNS} FROM drafts WHERE id = ?1"),
            [id],
            draft_from_row,
        )
        .optional()?)
}

/// Drafts to show in the interface: everything not sent, latest first.
pub fn list_drafts(conn: &Connection) -> Result<Vec<DraftRow>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {COLUMNS} FROM drafts
         WHERE state <> 'sent' AND account_id IN (SELECT id FROM accounts WHERE use_mail)
         ORDER BY updated_at DESC, id DESC"
    ))?;
    let rows = stmt.query_map([], draft_from_row)?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub fn draft_of_message(
    conn: &Connection,
    account: i64,
    remote_message: &str,
) -> Result<Option<DraftRow>> {
    Ok(conn
        .query_row(
            &format!(
                "SELECT {COLUMNS} FROM drafts WHERE account_id = ?1 AND remote_message_id = ?2"
            ),
            params![account, remote_message],
            draft_from_row,
        )
        .optional()?)
}

pub fn draft_by_remote(
    conn: &Connection,
    account: i64,
    remote_draft: &str,
) -> Result<Option<DraftRow>> {
    Ok(conn
        .query_row(
            &format!("SELECT {COLUMNS} FROM drafts WHERE account_id = ?1 AND remote_draft_id = ?2"),
            params![account, remote_draft],
            draft_from_row,
        )
        .optional()?)
}

/// Drafts being edited whose Gmail message is one of `ids` (which Gmail has just deleted or
/// replaced).
pub fn drafts_of_messages(
    conn: &Connection,
    account: i64,
    ids: &[String],
) -> Result<Vec<DraftRow>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {COLUMNS} FROM drafts WHERE account_id = ?1 AND state = 'editing'
           AND remote_message_id IN (SELECT value FROM json_each(?2))"
    ))?;
    let rows = stmt.query_map(
        params![account, serde_json::to_string(ids)?],
        draft_from_row,
    )?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// What a reply needs to stay in its conversation.
#[derive(Debug, Clone)]
pub struct Threading {
    pub account_id: i64,
    pub message_id: Option<String>,
    pub references: Vec<String>,
    pub remote_thread: Option<String>,
}

pub fn threading(conn: &Connection, message: i64) -> Result<Option<Threading>> {
    Ok(conn
        .query_row(
            "SELECT m.account_id, m.message_id_hdr, m.references_hdr, t.remote_thread_id
             FROM messages m JOIN threads t ON t.id = m.thread_id WHERE m.id = ?1",
            [message],
            |r| {
                Ok(Threading {
                    account_id: r.get(0)?,
                    message_id: r.get(1)?,
                    references: r
                        .get::<_, Option<String>>(2)?
                        .and_then(|j| serde_json::from_str(&j).ok())
                        .unwrap_or_default(),
                    remote_thread: r.get(3)?,
                })
            },
        )
        .optional()?)
}

pub fn message_by_header(conn: &Connection, account: i64, message_id: &str) -> Result<Option<i64>> {
    Ok(conn
        .query_row(
            "SELECT id FROM messages WHERE account_id = ?1 AND message_id_hdr = ?2",
            params![account, message_id],
            |r| r.get(0),
        )
        .optional()?)
}

pub fn set_draft_remote(
    tx: &Transaction<'_>,
    id: i64,
    remote_draft: Option<&str>,
    remote_message: Option<&str>,
) -> Result<()> {
    tx.execute(
        "UPDATE drafts SET remote_draft_id = ?2, remote_message_id = ?3, synced_at = ?4
         WHERE id = ?1",
        params![id, remote_draft, remote_message, now_ms()],
    )?;
    Ok(())
}

pub fn set_draft_state(
    tx: &Transaction<'_>,
    id: i64,
    state: &str,
    send_at: Option<i64>,
    error: Option<&str>,
) -> Result<()> {
    tx.execute(
        "UPDATE drafts SET state = ?2, send_at = ?3, last_error = ?4 WHERE id = ?1",
        params![id, state, send_at, error],
    )?;
    Ok(())
}

/// Who wrote it, when it is not the user: `mcp:<profile>`.
pub fn set_draft_author(tx: &Transaction<'_>, id: i64, author: &str) -> Result<()> {
    tx.execute(
        "UPDATE drafts SET created_by = ?2 WHERE id = ?1",
        params![id, author],
    )?;
    Ok(())
}

pub fn delete_draft(tx: &Transaction<'_>, id: i64) -> Result<()> {
    tx.execute("DELETE FROM drafts WHERE id = ?1", [id])?;
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Files

pub fn put_blob(tx: &Transaction<'_>, key: &str, data: &[u8]) -> Result<()> {
    tx.execute(
        "INSERT OR REPLACE INTO blobs (key, data, created_at) VALUES (?1, ?2, ?3)",
        params![key, data, now_ms()],
    )?;
    Ok(())
}

pub fn delete_blob(tx: &Transaction<'_>, key: &str) -> Result<()> {
    tx.execute("DELETE FROM blobs WHERE key = ?1", [key])?;
    Ok(())
}

pub fn get_blob(conn: &Connection, key: &str) -> Result<Option<Vec<u8>>> {
    Ok(conn
        .query_row("SELECT data FROM blobs WHERE key = ?1", [key], |r| r.get(0))
        .optional()?)
}

/// Deletes the files no draft or template uses any more. Recent ones stay: the draft they
/// belong to may not be saved yet.
pub fn collect_blobs(tx: &Transaction<'_>) -> Result<usize> {
    Ok(tx.execute(
        "DELETE FROM blobs WHERE created_at < ?1 AND key NOT IN (
           SELECT json_extract(value, '$.key') FROM drafts, json_each(drafts.attachments)
            WHERE json_extract(value, '$.key') IS NOT NULL
           UNION SELECT json_extract(value, '$.key') FROM templates, json_each(templates.attachments)
            WHERE json_extract(value, '$.key') IS NOT NULL
           UNION SELECT json_extract(payload, '$.key') FROM pending_ops
            WHERE kind = 'store_sent' AND state IN ('queued', 'running'))",
        [now_ms() - 24 * 3600 * 1000],
    )?)
}

// ---------------------------------------------------------------------------------------------
// Signatures and templates

#[derive(Debug, Clone)]
pub struct SignatureRow {
    pub id: i64,
    pub name: String,
    pub body_html: String,
    /// In replies: above the quoted text instead of below it.
    pub above_quote: bool,
}

pub fn list_signatures(conn: &Connection) -> Result<Vec<SignatureRow>> {
    let mut stmt = conn.prepare(
        "SELECT id, name, body_html, placement = 'above_quote' FROM signatures
         ORDER BY sort_order, name COLLATE NOCASE",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(SignatureRow {
            id: r.get(0)?,
            name: r.get(1)?,
            body_html: r.get(2)?,
            above_quote: r.get(3)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Creates (`id` 0) or updates a signature. Returns its id.
pub fn save_signature(tx: &Transaction<'_>, s: &SignatureRow) -> Result<i64> {
    let placement = if s.above_quote {
        "above_quote"
    } else {
        "below_reply"
    };
    if s.id == 0 {
        tx.execute(
            "INSERT INTO signatures (name, body_html, placement, updated_at) VALUES (?1, ?2, ?3, ?4)",
            params![s.name, s.body_html, placement, now_ms()],
        )?;
        return Ok(tx.last_insert_rowid());
    }
    tx.execute(
        "UPDATE signatures SET name = ?2, body_html = ?3, placement = ?4, updated_at = ?5
         WHERE id = ?1",
        params![s.id, s.name, s.body_html, placement, now_ms()],
    )?;
    Ok(s.id)
}

pub fn delete_signature(tx: &Transaction<'_>, id: i64) -> Result<()> {
    tx.execute("DELETE FROM signatures WHERE id = ?1", [id])?;
    Ok(())
}

/// The signatures an account uses for new messages and for replies.
pub fn set_account_signatures(
    tx: &Transaction<'_>,
    account: i64,
    new: Option<i64>,
    reply: Option<i64>,
) -> Result<()> {
    tx.execute(
        "UPDATE accounts SET default_signature_new_id = ?2, default_signature_reply_id = ?3
         WHERE id = ?1",
        params![account, new, reply],
    )?;
    Ok(())
}

#[derive(Debug, Clone)]
pub struct TemplateRow {
    pub id: i64,
    pub name: String,
    pub subject: String,
    pub body_html: String,
    pub attachments: Vec<File>,
    pub account_id: Option<i64>,
}

/// Templates, most used first.
pub fn list_templates(conn: &Connection) -> Result<Vec<TemplateRow>> {
    let mut stmt = conn.prepare(
        "SELECT id, name, subject, body_html, attachments, account_id FROM templates
         ORDER BY use_count DESC, name COLLATE NOCASE",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(TemplateRow {
            id: r.get(0)?,
            name: r.get(1)?,
            subject: r.get(2)?,
            body_html: r.get(3)?,
            attachments: serde_json::from_str(&r.get::<_, String>(4)?).unwrap_or_default(),
            account_id: r.get(5)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Creates (`id` 0) or updates a template. Returns its id.
pub fn save_template(tx: &Transaction<'_>, t: &TemplateRow) -> Result<i64> {
    let files = serde_json::to_string(&t.attachments)?;
    let now = now_ms();
    if t.id == 0 {
        tx.execute(
            "INSERT INTO templates (name, subject, body_html, attachments, account_id, created_at,
                                    updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)",
            params![t.name, t.subject, t.body_html, files, t.account_id, now],
        )?;
        return Ok(tx.last_insert_rowid());
    }
    tx.execute(
        "UPDATE templates SET name = ?2, subject = ?3, body_html = ?4, attachments = ?5,
             account_id = ?6, updated_at = ?7 WHERE id = ?1",
        params![
            t.id,
            t.name,
            t.subject,
            t.body_html,
            files,
            t.account_id,
            now
        ],
    )?;
    Ok(t.id)
}

pub fn delete_template(tx: &Transaction<'_>, id: i64) -> Result<()> {
    tx.execute("DELETE FROM templates WHERE id = ?1", [id])?;
    Ok(())
}

pub fn note_template_used(tx: &Transaction<'_>, id: i64) -> Result<()> {
    tx.execute(
        "UPDATE templates SET use_count = use_count + 1 WHERE id = ?1",
        [id],
    )?;
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Suggestions

/// Known addresses matching what the user typed: people they write to come first.
pub fn suggest_addresses(conn: &Connection, text: &str, limit: u32) -> Result<Vec<Address>> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(Vec::new());
    }
    let escaped = text
        .replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_");
    let mut stmt = conn.prepare_cached(
        // The user's own contacts have the names they chose; how often one writes to an address
        // decides the order.
        "WITH found AS (
           SELECT m.email AS email, k.display_name AS name, 1 AS contact
           FROM contact_emails m JOIN contacts k ON k.id = m.contact_id
             JOIN address_books b ON b.id = k.address_book_id
             JOIN accounts a ON a.id = b.account_id
           WHERE a.use_contacts AND (m.email LIKE ?1 ESCAPE '\\'
              OR k.display_name LIKE ?1 ESCAPE '\\' OR k.display_name LIKE ?2 ESCAPE '\\'
              OR k.nickname LIKE ?1 ESCAPE '\\')
           UNION ALL
           SELECT email, name, 0 FROM known_addresses
           WHERE (email LIKE ?1 ESCAPE '\\' OR name LIKE ?1 ESCAPE '\\' OR name LIKE ?2 ESCAPE '\\')
             AND NOT (sent_count = 0 AND (email LIKE '%noreply%' OR email LIKE '%no-reply%'
                                          OR email LIKE '%donotreply%')))
         SELECT f.email, f.name, MAX(f.contact) AS contact
         FROM found f LEFT JOIN known_addresses a ON a.email = f.email
         GROUP BY f.email COLLATE NOCASE
         ORDER BY COALESCE(a.sent_count, 0) DESC, contact DESC, a.received_count DESC,
                  a.last_used_at DESC, f.name
         LIMIT ?3",
    )?;
    let rows = stmt.query_map(
        params![format!("{escaped}%"), format!("% {escaped}%"), limit],
        |r| {
            Ok(Address {
                email: r.get(0)?,
                name: r.get(1)?,
            })
        },
    )?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}
