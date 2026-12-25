//! Profiles of the agents, approvals and activity (`docs/DATA_MODEL.md` §3.9).

use flymail_core::agents::{Area, Details, Grant, Level, ProfileSettings};
use rusqlite::{Connection, OptionalExtension, Row, Transaction, params};

use crate::mail::now_ms;
use crate::{StoreError, compose, ops};

type Result<T> = std::result::Result<T, StoreError>;

/// How long the activity is kept.
const KEEP: i64 = 365 * 24 * 3600 * 1000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfileRow {
    pub id: i64,
    pub settings: ProfileSettings,
    /// First characters of the token, to recognize it.
    pub token_prefix: String,
    pub suspended: bool,
    pub created_at: i64,
    pub last_used_at: Option<i64>,
    pub rotated_at: Option<i64>,
}

const PROFILE: &str = "id, name, default_level, allow_delete_permanently, rate_send_per_min,
    rate_destructive_per_min, bulk_threshold, token_prefix, suspended, created_at, last_used_at,
    rotated_at";

fn profile_from_row(r: &Row<'_>) -> rusqlite::Result<ProfileRow> {
    Ok(ProfileRow {
        id: r.get(0)?,
        settings: ProfileSettings {
            name: r.get(1)?,
            level: Level::parse(&r.get::<_, String>(2)?),
            grants: Vec::new(),
            delete_permanently: r.get(3)?,
            sends_per_minute: r.get(4)?,
            changes_per_minute: r.get(5)?,
            bulk: r.get(6)?,
        },
        token_prefix: r.get(7)?,
        suspended: r.get(8)?,
        created_at: r.get(9)?,
        last_used_at: r.get(10)?,
        rotated_at: r.get(11)?,
    })
}

fn with_grants(conn: &Connection, mut p: ProfileRow) -> Result<ProfileRow> {
    let mut stmt = conn.prepare_cached(
        "SELECT account_id, category, level FROM mcp_permissions
         WHERE profile_id = ?1 AND account_id IS NOT NULL ORDER BY account_id, category",
    )?;
    let rows = stmt.query_map([p.id], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
        ))
    })?;
    for row in rows {
        let (account_id, area, level) = row?;
        if let Some(area) = Area::parse(&area) {
            p.settings.grants.push(Grant {
                account_id,
                area,
                level: Level::parse(&level),
            });
        }
    }
    Ok(p)
}

/// The profiles whose token still works, or would after resuming them.
pub fn profiles(conn: &Connection) -> Result<Vec<ProfileRow>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {PROFILE} FROM mcp_profiles WHERE revoked_at IS NULL ORDER BY id"
    ))?;
    let rows = stmt
        .query_map([], profile_from_row)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    rows.into_iter().map(|p| with_grants(conn, p)).collect()
}

pub fn profile_by_token(conn: &Connection, hash: &str) -> Result<Option<ProfileRow>> {
    conn.query_row(
        &format!("SELECT {PROFILE} FROM mcp_profiles WHERE token_hash = ?1 AND revoked_at IS NULL"),
        [hash],
        profile_from_row,
    )
    .optional()?
    .map(|p| with_grants(conn, p))
    .transpose()
}

pub fn create_profile(
    tx: &Transaction<'_>,
    settings: &ProfileSettings,
    hash: &str,
    prefix: &str,
) -> Result<i64> {
    tx.execute(
        "INSERT INTO mcp_profiles (name, token_hash, token_prefix, default_level, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![
            settings.name,
            hash,
            prefix,
            settings.level.as_str(),
            now_ms()
        ],
    )?;
    let id = tx.last_insert_rowid();
    save_profile(tx, id, settings)?;
    Ok(id)
}

pub fn save_profile(tx: &Transaction<'_>, id: i64, s: &ProfileSettings) -> Result<bool> {
    let found = tx.execute(
        "UPDATE mcp_profiles SET name = ?2, default_level = ?3, allow_delete_permanently = ?4,
             rate_send_per_min = ?5, rate_destructive_per_min = ?6, bulk_threshold = ?7
         WHERE id = ?1 AND revoked_at IS NULL",
        params![
            id,
            s.name,
            s.level.as_str(),
            s.delete_permanently,
            s.sends_per_minute,
            s.changes_per_minute,
            s.bulk
        ],
    )? > 0;
    if !found {
        return Ok(false);
    }
    tx.execute("DELETE FROM mcp_permissions WHERE profile_id = ?1", [id])?;
    for g in &s.grants {
        tx.execute(
            "INSERT OR REPLACE INTO mcp_permissions (profile_id, account_id, category, level)
             SELECT ?1, id, ?3, ?4 FROM accounts WHERE id = ?2",
            params![id, g.account_id, g.area.as_str(), g.level.as_str()],
        )?;
    }
    Ok(true)
}

/// A new token: the old one stops working at once.
pub fn set_token(tx: &Transaction<'_>, id: i64, hash: &str, prefix: &str) -> Result<bool> {
    Ok(tx.execute(
        "UPDATE mcp_profiles SET token_hash = ?2, token_prefix = ?3, rotated_at = ?4
         WHERE id = ?1 AND revoked_at IS NULL",
        params![id, hash, prefix, now_ms()],
    )? > 0)
}

pub fn revoke(tx: &Transaction<'_>, id: i64) -> Result<bool> {
    Ok(tx.execute(
        "UPDATE mcp_profiles SET revoked_at = ?2 WHERE id = ?1 AND revoked_at IS NULL",
        params![id, now_ms()],
    )? > 0)
}

pub fn set_suspended(tx: &Transaction<'_>, id: i64, suspended: bool) -> Result<bool> {
    Ok(tx.execute(
        "UPDATE mcp_profiles SET suspended = ?2 WHERE id = ?1 AND revoked_at IS NULL",
        params![id, suspended],
    )? > 0)
}

/// Remembers that a profile was used.
pub fn touch(tx: &Transaction<'_>, id: i64) -> Result<()> {
    tx.execute(
        "UPDATE mcp_profiles SET last_used_at = ?2 WHERE id = ?1",
        params![id, now_ms()],
    )?;
    Ok(())
}

/// The emergency stop: every profile is suspended, what waits for an answer is cancelled and
/// what agents did that has not reached the servers yet is taken back.
pub fn stop_all(tx: &Transaction<'_>) -> Result<()> {
    tx.execute(
        "UPDATE mcp_profiles SET suspended = 1 WHERE revoked_at IS NULL",
        [],
    )?;
    tx.execute(
        "UPDATE approvals SET state = 'cancelled', decided_at = ?1 WHERE state = 'pending'",
        [now_ms()],
    )?;
    let waiting: Vec<i64> = tx
        .prepare(
            "SELECT id FROM pending_ops WHERE origin = 'mcp' AND state = 'queued' ORDER BY id",
        )?
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    for id in waiting.iter().rev() {
        let Some(op) = ops::get(tx, *id)? else {
            continue;
        };
        match op.payload {
            ops::Payload::Send { draft, .. } => {
                if ops::cancel_send(tx, draft)? {
                    compose::set_draft_state(tx, draft, "editing", None, None)?;
                }
            }
            ops::Payload::SetLabels { .. } => ops::undo(tx, &[*id])?,
            ops::Payload::Erase { .. } if op.attempts == 0 => {
                ops::set_state(tx, *id, "cancelled", None)?;
            }
            _ => {}
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Approvals

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApprovalRow {
    pub id: i64,
    pub profile: String,
    pub tool: String,
    pub summary: String,
    pub details: Details,
    pub created_at: i64,
    pub expires_at: i64,
}

pub fn ask(
    tx: &Transaction<'_>,
    profile: i64,
    tool: &str,
    summary: &str,
    details: &Details,
    expires_at: i64,
) -> Result<i64> {
    tx.execute(
        "INSERT INTO approvals (profile_id, tool, summary, args, created_at, expires_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![
            profile,
            tool,
            summary,
            serde_json::to_string(details)?,
            now_ms(),
            expires_at
        ],
    )?;
    Ok(tx.last_insert_rowid())
}

/// Answers a request. False if it had an answer already.
pub fn decide(tx: &Transaction<'_>, id: i64, state: &str) -> Result<bool> {
    Ok(tx.execute(
        "UPDATE approvals SET state = ?2, decided_at = ?3 WHERE id = ?1 AND state = 'pending'",
        params![id, state, now_ms()],
    )? > 0)
}

/// The requests waiting for the user, the oldest first.
pub fn pending(conn: &Connection) -> Result<Vec<ApprovalRow>> {
    let mut stmt = conn.prepare(
        "SELECT a.id, p.name, a.tool, a.summary, a.args, a.created_at, a.expires_at
         FROM approvals a JOIN mcp_profiles p ON p.id = a.profile_id
         WHERE a.state = 'pending' ORDER BY a.id",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(ApprovalRow {
            id: r.get(0)?,
            profile: r.get(1)?,
            tool: r.get(2)?,
            summary: r.get(3)?,
            details: serde_json::from_str(&r.get::<_, String>(4)?).unwrap_or_default(),
            created_at: r.get(5)?,
            expires_at: r.get(6)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// When the app starts: nobody waits any more for the requests left without an answer, and
/// the oldest activity is forgotten.
pub fn tidy(tx: &Transaction<'_>) -> Result<()> {
    let now = now_ms();
    tx.execute(
        "UPDATE approvals SET state = 'expired', decided_at = ?1 WHERE state = 'pending'",
        [now],
    )?;
    tx.execute(
        "UPDATE audit_log SET outcome = 'expired' WHERE outcome = 'pending_approval'",
        [],
    )?;
    tx.execute(
        "UPDATE pending_ops SET audit_id = NULL
         WHERE audit_id IN (SELECT id FROM audit_log WHERE ts < ?1)",
        [now - KEEP],
    )?;
    tx.execute("DELETE FROM audit_log WHERE ts < ?1", [now - KEEP])?;
    tx.execute(
        "DELETE FROM approvals WHERE created_at < ?1
         AND id NOT IN (SELECT approval_id FROM audit_log WHERE approval_id IS NOT NULL)",
        [now - KEEP],
    )?;
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Activity

/// A call of a tool, as it is written down.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AuditRow {
    pub id: i64,
    pub at: i64,
    pub profile_id: Option<i64>,
    pub profile: String,
    /// `stdio` or `http`.
    pub transport: String,
    pub client: Option<String>,
    pub tool: String,
    pub account_id: Option<i64>,
    pub area: Option<String>,
    /// JSON, long texts cut.
    pub args: String,
    /// Ids of what it touched.
    pub targets: Vec<String>,
    /// `ok`, `error`, `denied`, `rate_limited`, `pending_approval`, `approved`, `rejected` or
    /// `expired`.
    pub outcome: String,
    pub error: Option<String>,
    pub approval_id: Option<i64>,
    pub duration_ms: Option<i64>,
    /// Operations that can be taken back.
    pub undo: Vec<i64>,
    pub undone_at: Option<i64>,
}

const AUDIT: &str = "id, ts, profile_id, profile_name, transport, client_info, tool, account_id,
    category, args, targets, outcome, error, approval_id, duration_ms, undo, undone_at";

fn audit_from_row(r: &Row<'_>) -> rusqlite::Result<AuditRow> {
    Ok(AuditRow {
        id: r.get(0)?,
        at: r.get(1)?,
        profile_id: r.get(2)?,
        profile: r.get(3)?,
        transport: r.get(4)?,
        client: r.get(5)?,
        tool: r.get(6)?,
        account_id: r.get(7)?,
        area: r.get(8)?,
        args: r.get(9)?,
        targets: serde_json::from_str(&r.get::<_, String>(10)?).unwrap_or_default(),
        outcome: r.get(11)?,
        error: r.get(12)?,
        approval_id: r.get(13)?,
        duration_ms: r.get(14)?,
        undo: r
            .get::<_, Option<String>>(15)?
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default(),
        undone_at: r.get(16)?,
    })
}

/// Writes a call down: a new line, or the end of one that waited for approval (`id`).
pub fn log(tx: &Transaction<'_>, a: &AuditRow) -> Result<i64> {
    let undo = if a.undo.is_empty() {
        None
    } else {
        Some(serde_json::to_string(&a.undo)?)
    };
    let id = if a.id == 0 {
        tx.execute(
            "INSERT INTO audit_log (ts, profile_id, profile_name, transport, client_info, tool,
                 account_id, category, args, targets, outcome, error, approval_id, duration_ms, undo)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
            params![
                a.at,
                a.profile_id,
                a.profile,
                a.transport,
                a.client,
                a.tool,
                a.account_id,
                a.area,
                a.args,
                serde_json::to_string(&a.targets)?,
                a.outcome,
                a.error,
                a.approval_id,
                a.duration_ms,
                undo
            ],
        )?;
        tx.last_insert_rowid()
    } else {
        tx.execute(
            "UPDATE audit_log SET targets = ?2, outcome = ?3, error = ?4, duration_ms = ?5,
                 undo = ?6 WHERE id = ?1",
            params![
                a.id,
                serde_json::to_string(&a.targets)?,
                a.outcome,
                a.error,
                a.duration_ms,
                undo
            ],
        )?;
        a.id
    };
    Ok(id)
}

#[derive(Debug, Clone, Default)]
pub struct AuditQuery {
    pub profile: Option<i64>,
    /// One of the outcomes; `None` for all.
    pub outcome: Option<String>,
    /// Leaves out the calls that only read.
    pub changes_only: bool,
    /// Tools that only read.
    pub reads: Vec<String>,
    /// Lines older than this one.
    pub before: Option<i64>,
    pub limit: u32,
}

pub fn activity(conn: &Connection, q: &AuditQuery) -> Result<Vec<AuditRow>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {AUDIT} FROM audit_log
         WHERE (?1 IS NULL OR profile_id = ?1) AND (?2 IS NULL OR outcome = ?2)
           AND (?3 IS NULL OR id < ?3)
           AND NOT (?4 AND tool IN (SELECT value FROM json_each(?5)))
         ORDER BY id DESC LIMIT ?6"
    ))?;
    let rows = stmt.query_map(
        params![
            q.profile,
            q.outcome,
            q.before,
            q.changes_only,
            serde_json::to_string(&q.reads)?,
            q.limit.clamp(1, 500)
        ],
        audit_from_row,
    )?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Takes back what a call did. False if it cannot be done (any more).
pub fn undo(tx: &Transaction<'_>, id: i64) -> Result<bool> {
    let row = tx
        .query_row(
            &format!("SELECT {AUDIT} FROM audit_log WHERE id = ?1"),
            [id],
            audit_from_row,
        )
        .optional()?;
    let Some(row) = row.filter(|r| r.undone_at.is_none() && !r.undo.is_empty()) else {
        return Ok(false);
    };
    // Finished operations are forgotten after a week.
    for op in &row.undo {
        if ops::get(tx, *op)?.is_none_or(|o| matches!(o.state.as_str(), "failed" | "cancelled")) {
            return Ok(false);
        }
    }
    ops::undo(tx, &row.undo)?;
    tx.execute(
        "UPDATE audit_log SET undone_at = ?2 WHERE id = ?1",
        params![id, now_ms()],
    )?;
    Ok(true)
}
