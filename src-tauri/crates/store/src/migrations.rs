//! Minimal migration runner based on `PRAGMA user_version`.
//!
//! `rusqlite_migration` does not support rusqlite 0.44 yet, and the job is small: apply each
//! pending script in its own transaction and bump the version. Released migrations are never
//! edited; fixes go into a new one.

use rusqlite::Connection;

use crate::StoreError;

/// `(version, sql)` in ascending order.
pub const MIGRATIONS: &[(i64, &str)] = &[
    (1, include_str!("../migrations/0001_init.sql")),
    (2, include_str!("../migrations/0002_gmail.sql")),
    (3, include_str!("../migrations/0003_compose.sql")),
    (4, include_str!("../migrations/0004_snooze.sql")),
    (5, include_str!("../migrations/0005_imap.sql")),
    (6, include_str!("../migrations/0006_pim.sql")),
    (7, include_str!("../migrations/0007_agents.sql")),
    (8, include_str!("../migrations/0008_devices.sql")),
    (9, include_str!("../migrations/0009_lessons.sql")),
    (10, include_str!("../migrations/0010_answers.sql")),
    (11, include_str!("../migrations/0011_found.sql")),
    (12, include_str!("../migrations/0012_cards.sql")),
];

pub const LATEST_VERSION: i64 = MIGRATIONS[MIGRATIONS.len() - 1].0;

/// Schema version of an open database.
pub(crate) fn current_version(conn: &Connection) -> Result<i64, StoreError> {
    Ok(conn.query_row("PRAGMA user_version", [], |r| r.get(0))?)
}

/// Brings the schema to the last of `migrations`. Returns the version found before migrating.
pub(crate) fn migrate(
    conn: &mut Connection,
    migrations: &[(i64, &str)],
) -> Result<i64, StoreError> {
    let latest = migrations.last().map_or(0, |m| m.0);
    let current = current_version(conn)?;
    if current > latest {
        return Err(StoreError::TooNew {
            found: current,
            supported: latest,
        });
    }
    for &(version, sql) in migrations.iter().filter(|(v, _)| *v > current) {
        let tx = conn.transaction()?;
        tx.execute_batch(sql)?;
        // PRAGMA does not accept bound parameters; `version` is a compile-time constant.
        tx.execute_batch(&format!("PRAGMA user_version = {version}"))?;
        tx.commit()?;
        tracing::info!(version, "applied database migration");
    }
    Ok(current)
}
