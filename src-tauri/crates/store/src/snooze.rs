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
    /// It is about an answer: the conversation stays where it is, and `until` matters only if
    /// nobody answers before.
    pub waiting_reply: bool,
}

/// What the user did with a conversation that has a reminder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Dealt {
    /// Archived, or put somewhere: an answer still to come matters all the same.
    Away,
    /// In the trash or in the spam: nothing matters any more.
    Gone,
}

pub(crate) fn get(conn: &Connection, thread: i64) -> Result<Option<Snooze>> {
    Ok(conn
        .prepare_cached(
            "SELECT until, last_message_at, returned, waiting_reply FROM snoozes
             WHERE thread_id = ?1",
        )?
        .query_row([thread], |r| {
            Ok(Snooze {
                until: r.get(0)?,
                last_message_at: r.get(1)?,
                returned: r.get(2)?,
                waiting_reply: r.get(3)?,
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
               waiting_reply = 0, last_message_at = excluded.last_message_at",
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

/// The conversations have been dealt with: their reminders end, but for those about an answer
/// that may still come.
pub(crate) fn dealt_with(tx: &Transaction<'_>, thread: i64, how: Dealt) -> Result<()> {
    let waiting = get(tx, thread)?.is_some_and(|s| s.waiting_reply && !s.returned);
    if how == Dealt::Gone || !waiting {
        unsnooze(tx, &[thread])?;
    }
    Ok(())
}

/// A message has left: tell the user at `until` if nobody has answered. Its conversation may
/// not be here yet.
pub fn follow_up(tx: &Transaction<'_>, account: i64, message_id: &str, until: i64) -> Result<()> {
    tx.execute(
        "INSERT OR REPLACE INTO follow_ups (account_id, message_id, until) VALUES (?1, ?2, ?3)",
        params![account, message_id, until],
    )?;
    // Those of messages that never showed up among the sent ones.
    tx.execute(
        "DELETE FROM follow_ups WHERE until < ?1",
        [now_ms() - 30 * 24 * 3600 * 1000],
    )?;
    let here: BTreeSet<i64> = tx
        .prepare_cached(
            "SELECT thread_id FROM messages WHERE account_id = ?1 AND message_id_hdr = ?2",
        )?
        .query_map(params![account, message_id], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    mail::refresh_threads(tx, &here)
}

/// Turns the requests about the messages of a thread into its reminder.
pub(crate) fn follow_sent(tx: &Transaction<'_>, thread: i64) -> Result<()> {
    let found: Vec<(i64, String, i64, i64)> = tx
        .prepare_cached(
            "SELECT f.account_id, f.message_id, f.until, m.received_at FROM follow_ups f
             JOIN messages m ON m.account_id = f.account_id AND m.message_id_hdr = f.message_id
             WHERE m.thread_id = ?1 AND NOT m.is_draft ORDER BY m.received_at",
        )?
        .query_map([thread], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
        })?
        .collect::<rusqlite::Result<_>>()?;
    for (account, message, until, sent_at) in found {
        wait_reply(tx, thread, until, sent_at)?;
        tx.execute(
            "DELETE FROM follow_ups WHERE account_id = ?1 AND message_id = ?2",
            params![account, message],
        )?;
    }
    Ok(())
}

/// Waits until `until` for an answer to what was sent at `sent_at`. The thread has to be
/// refreshed.
pub(crate) fn wait_reply(
    tx: &Transaction<'_>,
    thread: i64,
    until: i64,
    sent_at: i64,
) -> Result<()> {
    tx.execute(
        "INSERT INTO snoozes (thread_id, until, last_message_at, created_at, waiting_reply)
         VALUES (?1, ?2, ?3, ?4, 1)
         ON CONFLICT (thread_id) DO UPDATE SET until = ?2, last_message_at = ?3, created_at = ?4,
           waiting_reply = 1, returned = 0",
        params![thread, until, sent_at, now_ms()],
    )?;
    Ok(())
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
