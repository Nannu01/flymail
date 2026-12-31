//! What the AI found in the messages, and how the user's devices tell each other
//! (`docs/ARCHITECTURE.md` §4.9): a message is read by one of them, and the others know.

use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::mail::now_ms;
use crate::{StoreError, devices};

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

/// `sure`: the user said so, not a model.
pub fn save_events<T: Serialize>(
    tx: &Transaction<'_>,
    message: i64,
    all: &[T],
    sure: bool,
) -> Result<()> {
    let key = key_for(tx, message)?;
    tx.prepare_cached(
        "INSERT INTO message_events (message_id, found, looked_at, key, sure)
         VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(message_id) DO UPDATE SET found = excluded.found, key = excluded.key,
           looked_at = max(excluded.looked_at, looked_at + 1), sure = max(sure, excluded.sure),
           device = NULL, told = 0",
    )?
    .execute(params![
        message,
        serde_json::to_string(all)?,
        now_ms(),
        key,
        sure
    ])?;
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

/// Messages in the inbox received between two moments that nobody has looked at, the newest first.
/// Read or not: they may have been read on another device. Newsletters only tell of what one
/// could do, and an invitation is already an event.
pub fn to_look_at(conn: &Connection, after: i64, before: i64) -> Result<Vec<i64>> {
    let mut stmt = conn.prepare_cached(
        "SELECT m.id
         FROM accounts a JOIN threads t ON t.account_id = a.id JOIN messages m ON m.thread_id = t.id
         WHERE a.use_mail AND t.last_message_at > ?1 AND m.received_at > ?1
           AND m.received_at <= ?2
           AND NOT m.is_draft AND NOT m.has_calendar_invite AND m.category <> 'newsletters'
           AND lower(COALESCE(m.from_addr, '')) <> lower(a.email)
           AND EXISTS (SELECT 1 FROM message_folders mf JOIN folders f ON f.id = mf.folder_id
                       WHERE mf.message_id = m.id AND f.role = 'inbox')
           AND NOT EXISTS (SELECT 1 FROM message_events e WHERE e.message_id = m.id)
         ORDER BY m.received_at DESC LIMIT 500",
    )?;
    let ids = stmt
        .query_map([after, before], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(ids)
}

/// Messages of these accounts nobody has looked at, whatever their age, the newest first.
pub fn unread_by_ai(conn: &Connection, accounts: &[i64], most: u32) -> Result<Vec<i64>> {
    let ids = conn
        .prepare_cached(&format!(
            "SELECT m.id {ARCHIVE}
               AND NOT EXISTS (SELECT 1 FROM message_events e WHERE e.message_id = m.id)
               AND a.id IN (SELECT value FROM json_each(?1))
             ORDER BY m.received_at DESC LIMIT ?2"
        ))?
        .query_map(params![serde_json::to_string(accounts)?, most], |r| {
            r.get(0)
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(ids)
}

/// Keeps only the words of a message that was downloaded to be read once: it stays in the
/// search, and it is downloaded again if somebody opens it.
pub fn lighten(tx: &Transaction<'_>, message: i64, text: &str) -> Result<()> {
    tx.execute(
        "UPDATE message_bodies SET html_safe = NULL,
           text_plain = COALESCE(NULLIF(trim(text_plain), ''), ?2) WHERE message_id = ?1",
        params![message, text],
    )?;
    Ok(())
}

/// How many messages there are to look at in all, and at how many somebody looked.
pub fn progress(conn: &Connection) -> Result<(i64, i64)> {
    Ok(conn
        .prepare_cached(&format!(
            "SELECT count(*), count(e.message_id) FROM (SELECT m.id {ARCHIVE}) a
             LEFT JOIN message_events e ON e.message_id = a.id"
        ))?
        .query_row([], |r| Ok((r.get(0)?, r.get(1)?)))?)
}

/// Whether somebody looked at every message.
pub fn all_looked(conn: &Connection) -> Result<bool> {
    Ok(conn
        .prepare_cached(&format!(
            "SELECT NOT EXISTS (SELECT 1 {ARCHIVE}
               AND NOT EXISTS (SELECT 1 FROM message_events e WHERE e.message_id = m.id))"
        ))?
        .query_row([], |r| r.get(0))?)
}

/// What the user wrote, what they threw away and the invitations hold nothing to find.
const ARCHIVE: &str = "FROM messages m JOIN accounts a ON a.id = m.account_id
     WHERE a.use_mail AND NOT m.is_draft AND NOT m.has_calendar_invite
       AND lower(COALESCE(m.from_addr, '')) <> lower(a.email)
       AND EXISTS (SELECT 1 FROM message_folders mf WHERE mf.message_id = m.id)
       AND NOT EXISTS (SELECT 1 FROM message_folders mf JOIN folders f ON f.id = mf.folder_id
                       WHERE mf.message_id = m.id
                         AND f.role IN ('trash', 'spam', 'sent', 'drafts'))";

// ---------------------------------------------------------------------------------------------
// The other devices

/// What was found in a message, as it travels.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Shared {
    /// Not the `Message-ID`: only who has the message can tell which one it is.
    #[serde(rename = "k")]
    pub key: String,
    #[serde(rename = "t")]
    pub at: i64,
    #[serde(rename = "s", default, skip_serializing_if = "std::ops::Not::not")]
    pub sure: bool,
    #[serde(rename = "f", default, skip_serializing_if = "Vec::is_empty")]
    pub found: Vec<Value>,
}

fn key_of(provider: &str, email: &str, header: &str) -> String {
    if header.is_empty() {
        return String::new();
    }
    let name = format!("{provider}\n{}\n{header}", email.to_lowercase());
    devices::hex(&Sha256::digest(name.as_bytes())[..12])
}

fn key_for(conn: &Connection, message: i64) -> Result<String> {
    let key = conn
        .prepare_cached(
            "SELECT a.provider, a.email, m.message_id_hdr
             FROM messages m JOIN accounts a ON a.id = m.account_id WHERE m.id = ?1",
        )?
        .query_row([message], |r| {
            Ok(key_of(
                &r.get::<_, String>(0)?,
                &r.get::<_, String>(1)?,
                &r.get::<_, Option<String>>(2)?.unwrap_or_default(),
            ))
        })
        .optional()?;
    Ok(key.unwrap_or_default())
}

/// Gives a key to what older versions wrote.
fn name_all(tx: &Transaction<'_>) -> Result<()> {
    let nameless: Vec<i64> = tx
        .prepare_cached("SELECT message_id FROM message_events WHERE key IS NULL")?
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    for id in nameless {
        let key = key_for(tx, id)?;
        tx.execute(
            "UPDATE message_events SET key = ?2 WHERE message_id = ?1",
            params![id, key],
        )?;
    }
    Ok(())
}

/// Up to which message [`absorb`] has looked.
const ABSORBED: &str = "absorbed";

/// Takes what another device found. What the user said wins, then the latest look. Returns
/// how many changed something here.
pub fn merge(tx: &Transaction<'_>, device: &str, all: &[Shared]) -> Result<usize> {
    name_all(tx)?;
    let mut changed = 0;
    let mut more = false;
    for s in all.iter().filter(|s| !s.key.is_empty()) {
        let here: Option<(bool, i64)> = tx
            .prepare_cached("SELECT sure, looked_at FROM message_events WHERE key = ?1 LIMIT 1")?
            .query_row([&s.key], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?;
        let found = serde_json::to_string(&s.found)?;
        match here {
            Some(old) if (s.sure, s.at) > old => {
                changed += tx
                    .prepare_cached(
                        "UPDATE message_events SET found = ?2, looked_at = ?3, sure = ?4,
                           device = ?5, told = 1 WHERE key = ?1",
                    )?
                    .execute(params![s.key, found, s.at, s.sure, device])?;
            }
            // They know it already.
            Some(old) if (s.sure, s.at) == old => {
                tx.prepare_cached(
                    "UPDATE message_events SET device = ?2, told = 1 WHERE key = ?1",
                )?
                .execute([&s.key, device])?;
            }
            Some(_) => {}
            None => {
                more |= tx
                    .prepare_cached(
                        "INSERT INTO waiting_events (key, found, looked_at, sure, device)
                         VALUES (?1, ?2, ?3, ?4, ?5)
                         ON CONFLICT (key) DO UPDATE SET found = ?2, looked_at = ?3, sure = ?4,
                           device = ?5, told = 1
                         WHERE (excluded.sure, excluded.looked_at) >= (sure, looked_at)",
                    )?
                    .execute(params![s.key, found, s.at, s.sure, device])?
                    > 0;
            }
        }
    }
    if more {
        devices::set_state(tx, ABSORBED, None)?;
    }
    Ok(changed + absorb(tx)?)
}

/// Gives to the messages that have arrived what the other devices said of them.
pub fn absorb(tx: &Transaction<'_>) -> Result<usize> {
    let after: i64 = devices::state(tx, ABSORBED)?
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    let last: i64 = tx.query_row("SELECT COALESCE(max(id), 0) FROM messages", [], |r| {
        r.get(0)
    })?;
    if last <= after {
        return Ok(0);
    }
    let some: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM waiting_events)", [], |r| {
        r.get(0)
    })?;
    let mut taken = 0;
    if some {
        let new: Vec<(i64, String)> = tx
            .prepare_cached(
                "SELECT m.id, a.provider, a.email, m.message_id_hdr
                 FROM messages m JOIN accounts a ON a.id = m.account_id
                 WHERE m.id > ?1 AND m.message_id_hdr <> ''
                   AND NOT EXISTS (SELECT 1 FROM message_events e WHERE e.message_id = m.id)",
            )?
            .query_map([after], |r| {
                let key = key_of(
                    &r.get::<_, String>(1)?,
                    &r.get::<_, String>(2)?,
                    &r.get::<_, String>(3)?,
                );
                Ok((r.get(0)?, key))
            })?
            .collect::<rusqlite::Result<_>>()?;
        let mut used = Vec::new();
        for (id, key) in new {
            let done = tx
                .prepare_cached(
                    "INSERT INTO message_events
                       (message_id, found, looked_at, key, sure, device, told)
                     SELECT ?1, found, looked_at, key, sure, device, told
                     FROM waiting_events WHERE key = ?2",
                )?
                .execute(params![id, key])?;
            if done > 0 {
                used.push(key);
                taken += done;
            }
        }
        for key in used {
            tx.prepare_cached("DELETE FROM waiting_events WHERE key = ?1")?
                .execute([key])?;
        }
    }
    devices::set_state(tx, ABSORBED, Some(&last.to_string()))?;
    Ok(taken)
}

/// Nothing of this device's own: the event of its calendar.
fn bare(found: &str) -> Vec<Value> {
    let mut all: Vec<Value> = serde_json::from_str(found).unwrap_or_default();
    for f in &mut all {
        f["event"] = Value::Null;
        if f["state"] == "added" {
            f["state"] = "proposed".into();
        }
    }
    all
}

/// What was looked at here. With `new` only what the others do not know.
pub fn mine(tx: &Transaction<'_>, new: bool) -> Result<Vec<Shared>> {
    name_all(tx)?;
    let all = tx
        .prepare_cached(
            "SELECT key, looked_at, sure, found FROM message_events
             WHERE device IS NULL AND key <> '' AND (NOT ?1 OR told = 0)
             UNION
             SELECT key, looked_at, sure, found FROM waiting_events
             WHERE device IS NULL AND (NOT ?1 OR told = 0)
             ORDER BY looked_at",
        )?
        .query_map([new], |r| {
            Ok(Shared {
                key: r.get(0)?,
                at: r.get(1)?,
                sure: r.get(2)?,
                found: bare(&r.get::<_, String>(3)?),
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(all)
}

/// What is waiting to be told: how much, and whether somebody may be looking for it now
/// (`after`: when a message is recent).
pub fn untold(conn: &Connection, after: i64) -> Result<(i64, bool)> {
    Ok(conn
        .prepare_cached(
            "SELECT count(*) + (SELECT count(*) FROM waiting_events WHERE told = 0),
                    COALESCE(max(e.sure OR m.received_at > ?1), 0)
             FROM message_events e JOIN messages m ON m.id = e.message_id
             WHERE e.told = 0 AND e.device IS NULL AND e.key IS NOT ''",
        )?
        .query_row([after], |r| Ok((r.get(0)?, r.get(1)?)))?)
}

/// Something found here was told to the others.
pub fn some_told(conn: &Connection) -> Result<bool> {
    Ok(conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM message_events
                       WHERE device IS NULL AND told = 1 AND key <> '')",
        [],
        |r| r.get(0),
    )?)
}

/// The others know these now, unless they changed in the meantime.
pub fn told(tx: &Transaction<'_>, all: &[Shared]) -> Result<()> {
    for table in ["message_events", "waiting_events"] {
        let mut stmt = tx.prepare_cached(&format!(
            "UPDATE {table} SET told = 1 WHERE key = ?1 AND looked_at = ?2"
        ))?;
        for s in all {
            stmt.execute(params![s.key, s.at])?;
        }
    }
    Ok(())
}

/// This device answers from now on for what `device` said, or for everything.
pub fn adopt(tx: &Transaction<'_>, device: Option<&str>) -> Result<()> {
    for table in ["message_events", "waiting_events"] {
        tx.execute(
            &format!("UPDATE {table} SET device = NULL, told = 0 WHERE ?1 IS NULL OR device = ?1"),
            [device],
        )?;
    }
    Ok(())
}

pub fn page_known(conn: &Connection, name: &str) -> Result<bool> {
    Ok(conn
        .prepare_cached("SELECT EXISTS(SELECT 1 FROM device_pages WHERE name = ?1)")?
        .query_row([name], |r| r.get(0))?)
}

pub fn know_page(tx: &Transaction<'_>, name: &str) -> Result<()> {
    tx.prepare_cached("INSERT OR IGNORE INTO device_pages (name) VALUES (?1)")?
        .execute([name])?;
    Ok(())
}

/// Every page is to be read again.
pub fn forget_pages(tx: &Transaction<'_>) -> Result<()> {
    tx.execute("DELETE FROM device_pages", [])?;
    Ok(())
}
