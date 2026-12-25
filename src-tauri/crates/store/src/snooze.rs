//! "Ricorda dopo" (`docs/UI_SPEC.md` §4.4): conversations that leave the inbox until a chosen
//! moment. It is a reminder of this computer: on the server they stay where they are.

use std::collections::BTreeSet;

use rusqlite::{Connection, OptionalExtension, Transaction, params};

use crate::StoreError;
use crate::mail::{self, ThreadRow, now_ms};

type Result<T> = std::result::Result<T, StoreError>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Snooze {
    pub until: i64,
    pub last_message_at: i64,
    /// The moment has come: the conversation is back in the inbox.
    pub returned: bool,
}

pub(crate) fn get(conn: &Connection, thread: i64) -> Result<Option<Snooze>> {
    Ok(conn
        .prepare_cached(
            "SELECT until, last_message_at, returned FROM snoozes WHERE thread_id = ?1",
        )?
        .query_row([thread], |r| {
            Ok(Snooze {
                until: r.get(0)?,
                last_message_at: r.get(1)?,
                returned: r.get(2)?,
            })
        })
        .optional()?)
}

/// Puts conversations off until `until` (milliseconds).
pub fn snooze(tx: &Transaction<'_>, threads: &[i64], until: i64) -> Result<()> {
    for &thread in threads {
        tx.execute(
            "INSERT INTO snoozes (thread_id, until, last_message_at, created_at)
             SELECT id, ?2, last_message_at, ?3 FROM threads WHERE id = ?1
             ON CONFLICT (thread_id) DO UPDATE SET until = ?2, returned = 0, created_at = ?3,
               last_message_at = excluded.last_message_at",
            params![thread, until, now_ms()],
        )?;
    }
    mail::refresh_threads(tx, &threads.iter().copied().collect())
}

/// Forgets the reminders. Returns the conversations that had one.
pub fn unsnooze(tx: &Transaction<'_>, threads: &[i64]) -> Result<BTreeSet<i64>> {
    let mut found = BTreeSet::new();
    for &thread in threads {
        if tx.execute("DELETE FROM snoozes WHERE thread_id = ?1", [thread])? > 0 {
            found.insert(thread);
        }
    }
    mail::refresh_threads(tx, &found)?;
    Ok(found)
}

/// Brings back the conversations whose moment has come, and returns them.
pub fn wake_due(tx: &Transaction<'_>) -> Result<Vec<i64>> {
    let due: Vec<i64> = tx
        .prepare_cached(
            "SELECT s.thread_id FROM snoozes s
             JOIN threads t ON t.id = s.thread_id JOIN accounts a ON a.id = t.account_id
             WHERE s.returned = 0 AND s.until <= ?1 AND a.use_mail ORDER BY s.until",
        )?
        .query_map([now_ms()], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    for thread in &due {
        tx.execute(
            "UPDATE snoozes SET returned = 1 WHERE thread_id = ?1",
            [thread],
        )?;
    }
    mail::refresh_threads(tx, &due.iter().copied().collect())?;
    Ok(due)
}

/// When the next conversation comes back.
pub fn next_due(conn: &Connection) -> Result<Option<i64>> {
    Ok(conn.query_row(
        "SELECT MIN(s.until) FROM snoozes s
         JOIN threads t ON t.id = s.thread_id JOIN accounts a ON a.id = t.account_id
         WHERE s.returned = 0 AND a.use_mail",
        [],
        |r| r.get(0),
    )?)
}

/// The conversations put off, the first to come back on top.
pub fn list(conn: &Connection) -> Result<Vec<ThreadRow>> {
    let ids: Vec<i64> = conn
        .prepare_cached(
            "SELECT s.thread_id FROM snoozes s
             JOIN threads t ON t.id = s.thread_id JOIN accounts a ON a.id = t.account_id
             WHERE s.returned = 0 AND a.enabled = 1 AND a.use_mail ORDER BY s.until, s.thread_id",
        )?
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    mail::threads_by_id(conn, &ids)
}
