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
