//! Minimal migration runner based on `PRAGMA user_version`.
//!
//! `rusqlite_migration` does not support rusqlite 0.44 yet, and the job is small: apply each
//! pending script in its own transaction and bump the version. Released migrations are never
//! edited; fixes go into a new one.

use rusqlite::Connection;

use crate::StoreError;

/// `(version, sql)` in ascending order.
pub const MIGRATIONS: &[(i64, &str)] = &[(1, include_str!("../migrations/0001_init.sql"))];

pub const LATEST_VERSION: i64 = MIGRATIONS[MIGRATIONS.len() - 1].0;

/// Brings the schema to [`LATEST_VERSION`]. Returns the version found before migrating.
pub(crate) fn migrate(conn: &mut Connection) -> Result<i64, StoreError> {
    let current: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    if current > LATEST_VERSION {
        return Err(StoreError::TooNew {
            found: current,
            supported: LATEST_VERSION,
        });
    }
    for &(version, sql) in MIGRATIONS.iter().filter(|(v, _)| *v > current) {
        let tx = conn.transaction()?;
        tx.execute_batch(sql)?;
        // PRAGMA does not accept bound parameters; `version` is a compile-time constant.
        tx.execute_batch(&format!("PRAGMA user_version = {version}"))?;
        tx.commit()?;
        tracing::info!(version, "applied database migration");
    }
    Ok(current)
}
