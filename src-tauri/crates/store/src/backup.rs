//! Copies of the database taken before a schema migration (`docs/DATA_MODEL.md` §3.10).
//!
//! An update that migrates the schema first copies the database file, still encrypted with the
//! same key, into `backups/` next to it. Only the newest [`KEEP`] copies are kept.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::Connection;

use crate::StoreError;

/// Number of pre-migration backups kept.
pub const KEEP: usize = 3;

const PREFIX: &str = "flymail-v";

/// Folder holding the backups of the database at `db_path`.
#[must_use]
pub fn backup_dir(db_path: &Path) -> PathBuf {
    db_path.parent().unwrap_or(Path::new(".")).join("backups")
}

/// Copies the database (schema `version`) into the backup folder and prunes old copies.
///
/// `conn` must be the only open connection: the WAL is checkpointed first so the main file
/// holds every committed transaction.
pub(crate) fn create(
    conn: &Connection,
    db_path: &Path,
    version: i64,
) -> Result<PathBuf, StoreError> {
    conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))?;
    let dir = backup_dir(db_path);
    std::fs::create_dir_all(&dir).map_err(io)?;
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis());
    let target = dir.join(format!("{PREFIX}{version}-{stamp}.db"));
    std::fs::copy(db_path, &target).map_err(io)?;
    prune(&dir, KEEP)?;
    tracing::info!(version, "backed up the database before migrating");
    Ok(target)
}

/// Deletes all but the `keep` newest backups (by the timestamp in their name).
pub(crate) fn prune(dir: &Path, keep: usize) -> Result<(), StoreError> {
    let mut backups: Vec<(u128, PathBuf)> = std::fs::read_dir(dir)
        .map_err(io)?
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            let stamp = name
                .strip_prefix(PREFIX)?
                .strip_suffix(".db")?
                .rsplit_once('-')?
                .1
                .parse()
                .ok()?;
            Some((stamp, entry.path()))
        })
        .collect();
    backups.sort_by(|a, b| b.0.cmp(&a.0));
    for (_, path) in backups.into_iter().skip(keep) {
        std::fs::remove_file(&path).map_err(io)?;
    }
    Ok(())
}

#[allow(clippy::needless_pass_by_value, reason = "used as `map_err(io)`")]
fn io(e: std::io::Error) -> StoreError {
    StoreError::Backup(e.to_string())
}
