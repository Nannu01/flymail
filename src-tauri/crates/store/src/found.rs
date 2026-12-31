//! What the AI found in the messages.

use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::StoreError;
use crate::mail::now_ms;

type Result<T> = std::result::Result<T, StoreError>;

/// The events of a message; `None` if nobody looked. What an older version wrote in another
/// way counts as not looked at.
pub fn events<T: DeserializeOwned>(conn: &Connection, message: i64) -> Result<Option<Vec<T>>> {
    let text: Option<String> = conn
        .query_row(
            "SELECT found FROM message_events WHERE message_id = ?1",
            [message],
            |r| r.get(0),
        )
        .optional()?;
    Ok(text.and_then(|t| serde_json::from_str(&t).ok()))
}

pub fn save_events<T: Serialize>(tx: &Transaction<'_>, message: i64, all: &[T]) -> Result<()> {
    tx.execute(
        "INSERT INTO message_events (message_id, found, looked_at) VALUES (?1, ?2, ?3)
         ON CONFLICT(message_id) DO UPDATE SET found = excluded.found, looked_at = excluded.looked_at",
        params![message, serde_json::to_string(all)?, now_ms()],
    )?;
    Ok(())
}

/// Which conversations hold each kind of thing, without the ones the user put away and those in
/// the trash or spam.
pub fn kinds(conn: &Connection) -> Result<Vec<(String, i64)>> {
    let mut stmt = conn.prepare_cached(
        "SELECT DISTINCT json_extract(f.value, '$.what.kind'), m.thread_id
         FROM message_events e JOIN messages m ON m.id = e.message_id, json_each(e.found) f
         WHERE json_extract(f.value, '$.state') <> 'dismissed'
           AND m.account_id IN (SELECT id FROM accounts WHERE use_mail)
           AND m.id NOT IN (SELECT mf.message_id FROM message_folders mf
                 JOIN folders d ON d.id = mf.folder_id WHERE d.role IN ('trash', 'spam'))",
    )?;
    let all = stmt
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(all)
}

/// Sender, subject and findings of the last messages where the user corrected a kind.
pub fn corrected<T: DeserializeOwned>(
    conn: &Connection,
    most: u32,
) -> Result<Vec<(String, String, Vec<T>)>> {
    let mut stmt = conn.prepare_cached(
        "SELECT COALESCE(NULLIF(m.from_name, ''), m.from_addr, ''), m.subject, e.found
         FROM message_events e JOIN messages m ON m.id = e.message_id
         WHERE EXISTS (SELECT 1 FROM json_each(e.found) f
                       WHERE json_extract(f.value, '$.was') IS NOT NULL)
         ORDER BY e.looked_at DESC LIMIT ?1",
    )?;
    let rows: Vec<(String, String, String)> = stmt
        .query_map([most], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(rows
        .into_iter()
        .filter_map(|(from, subject, all)| Some((from, subject, serde_json::from_str(&all).ok()?)))
        .collect())
}

/// When somebody looked at a message for the last time.
pub fn looked_at(conn: &Connection, message: i64) -> Result<Option<i64>> {
    Ok(conn
        .query_row(
            "SELECT looked_at FROM message_events WHERE message_id = ?1",
            [message],
            |r| r.get(0),
        )
        .optional()?)
}

/// Messages in the inbox received after a moment that nobody has looked at, the newest first.
/// Read or not: they may have been read on another device. Newsletters only tell of what one
/// could do, and an invitation is already an event.
pub fn to_look_at(conn: &Connection, after: i64) -> Result<Vec<i64>> {
    let mut stmt = conn.prepare_cached(
        "SELECT m.id
         FROM accounts a JOIN threads t ON t.account_id = a.id JOIN messages m ON m.thread_id = t.id
         WHERE a.use_mail AND t.last_message_at > ?1 AND m.received_at > ?1
           AND NOT m.is_draft AND NOT m.has_calendar_invite AND m.category <> 'newsletters'
           AND lower(COALESCE(m.from_addr, '')) <> lower(a.email)
           AND EXISTS (SELECT 1 FROM message_folders mf JOIN folders f ON f.id = mf.folder_id
                       WHERE mf.message_id = m.id AND f.role = 'inbox')
           AND NOT EXISTS (SELECT 1 FROM message_events e WHERE e.message_id = m.id)
         ORDER BY m.received_at DESC LIMIT 500",
    )?;
    let ids = stmt
        .query_map([after], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(ids)
}
