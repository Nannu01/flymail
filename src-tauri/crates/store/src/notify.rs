//! What to tell the user about, outside the window (`docs/UI_SPEC.md` §18).

use std::collections::HashMap;

use flymail_core::mail::Category;
use rusqlite::{Connection, OptionalExtension, params};

use crate::StoreError;

type Result<T> = std::result::Result<T, StoreError>;

/// A message just arrived in the inbox.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewMessage {
    pub id: i64,
    pub thread: i64,
    pub received_at: i64,
    /// Name of who wrote, or the address.
    pub from: String,
    pub address: String,
    pub subject: String,
    pub snippet: String,
    pub category: Category,
}

const IN_INBOX: &str =
    "EXISTS (SELECT 1 FROM message_folders mf JOIN folders f ON f.id = mf.folder_id
                                WHERE mf.message_id = m.id AND f.role = 'inbox')";

/// Anywhere but where nobody expects news.
const ARRIVED: &str = "EXISTS (SELECT 1 FROM message_folders mf WHERE mf.message_id = m.id)
     AND NOT EXISTS (SELECT 1 FROM message_folders mf JOIN folders f ON f.id = mf.folder_id
                     WHERE mf.message_id = m.id AND f.role IN ('spam', 'trash', 'sent', 'drafts'))";

/// The date of the latest message in the inbox of each account: what comes after is new.
pub fn latest_received(conn: &Connection) -> Result<HashMap<i64, i64>> {
    let mut out = HashMap::new();
    let mut stmt = conn.prepare("SELECT id FROM accounts")?;
    let accounts: Vec<i64> = stmt
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    for account in accounts {
        let latest: Option<i64> = conn
            .query_row(
                &format!(
                    "SELECT m.received_at FROM threads t JOIN messages m ON m.thread_id = t.id
                     WHERE t.account_id = ?1 AND {IN_INBOX}
                     ORDER BY t.last_message_at DESC, m.received_at DESC LIMIT 1"
                ),
                [account],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(at) = latest {
            out.insert(account, at);
        }
    }
    Ok(out)
}

/// Unread messages from others that arrived after a moment, the oldest first: in the inbox, or
/// also in the other folders with `everywhere`.
pub fn new_messages(
    conn: &Connection,
    account: i64,
    after: i64,
    everywhere: bool,
) -> Result<Vec<NewMessage>> {
    let place = if everywhere { ARRIVED } else { IN_INBOX };
    let mut stmt = conn.prepare_cached(&format!(
        "SELECT m.id, m.thread_id, m.received_at, m.from_name, m.from_addr, m.subject, m.snippet,
                m.category
         FROM threads t JOIN messages m ON m.thread_id = t.id JOIN accounts a ON a.id = m.account_id
         WHERE t.account_id = ?1 AND t.last_message_at > ?2 AND m.received_at > ?2
           AND NOT m.is_read AND NOT m.is_draft AND a.use_mail
           AND lower(COALESCE(m.from_addr, '')) <> lower(a.email) AND {place}
         ORDER BY m.received_at LIMIT 200"
    ))?;
    let rows = stmt.query_map(params![account, after], |r| {
        let name: Option<String> = r.get(3)?;
        let address = r.get::<_, Option<String>>(4)?.unwrap_or_default();
        Ok(NewMessage {
            id: r.get(0)?,
            thread: r.get(1)?,
            received_at: r.get(2)?,
            from: name
                .filter(|n| !n.trim().is_empty())
                .unwrap_or_else(|| address.clone()),
            address,
            subject: r.get(5)?,
            snippet: r.get(6)?,
            category: Category::parse(&r.get::<_, String>(7)?).unwrap_or(Category::People),
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}
