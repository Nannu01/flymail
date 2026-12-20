//! Persistence of [`Settings`]: only values that differ from the defaults are stored.

use flymail_core::Settings;
use rusqlite::{Connection, Transaction};

use crate::StoreError;

pub fn load(conn: &Connection) -> Result<Settings, StoreError> {
    let mut stmt = conn.prepare_cached("SELECT key, value FROM settings")?;
    let rows = stmt
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
        .collect::<Result<Vec<_>, _>>()?;
    let parsed: Vec<(String, serde_json::Value)> = rows
        .into_iter()
        .filter_map(|(k, v)| match serde_json::from_str(&v) {
            Ok(value) => Some((k, value)),
            Err(e) => {
                tracing::warn!(key = %k, error = %e, "ignoring unreadable setting");
                None
            }
        })
        .collect();
    Ok(Settings::from_overrides(
        parsed.iter().map(|(k, v)| (k.as_str(), v.clone())),
    ))
}

/// Replaces the stored settings with `settings` (validated first). Returns what was saved.
pub fn save(tx: &Transaction<'_>, settings: Settings) -> Result<Settings, StoreError> {
    let settings = settings.validated();
    tx.execute("DELETE FROM settings", [])?;
    let mut insert = tx.prepare_cached("INSERT INTO settings (key, value) VALUES (?1, ?2)")?;
    for (key, value) in settings.to_overrides()? {
        insert.execute((key, serde_json::to_string(&value)?))?;
    }
    Ok(settings)
}
