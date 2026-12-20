//! Integration tests for the encrypted store. Each test uses its own temporary directory and
//! an in-memory secret store, so nothing touches the real keychain or app data.

use std::collections::HashMap;
use std::sync::Mutex;

use flymail_core::settings::ThemePreference;
use flymail_core::{SecretError, SecretKey, SecretStore, Settings};
use flymail_store::{DbKey, KeyStatus, LATEST_VERSION, Store, StoreError, provision_key};

#[derive(Debug, Default)]
struct MemorySecrets(Mutex<HashMap<String, Vec<u8>>>);

impl SecretStore for MemorySecrets {
    fn get(&self, key: &SecretKey) -> Result<Vec<u8>, SecretError> {
        self.0
            .lock()
            .expect("secrets lock poisoned")
            .get(key.as_str())
            .cloned()
            .ok_or(SecretError::NotFound)
    }
    fn set(&self, key: &SecretKey, value: &[u8]) -> Result<(), SecretError> {
        self.0
            .lock()
            .expect("secrets lock poisoned")
            .insert(key.as_str().to_owned(), value.to_vec());
        Ok(())
    }
    fn delete(&self, key: &SecretKey) -> Result<(), SecretError> {
        self.0
            .lock()
            .expect("secrets lock poisoned")
            .remove(key.as_str());
        Ok(())
    }
}

fn key(byte: u8) -> DbKey {
    DbKey::from_bytes([byte; 32])
}

#[tokio::test]
async fn creates_encrypted_database_with_full_schema() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("flymail.db");
    let store = Store::open(&path, &key(7)).unwrap();

    assert!(!store.info().cipher_version.is_empty());
    let (version, tables) = store
        .read(|c| {
            let v: i64 = c.query_row("PRAGMA user_version", [], |r| r.get(0))?;
            let mut stmt = c.prepare("SELECT name FROM sqlite_master WHERE type='table'")?;
            let names = stmt
                .query_map([], |r| r.get::<_, String>(0))?
                .collect::<Result<Vec<_>, _>>()?;
            Ok((v, names))
        })
        .await
        .unwrap();
    assert_eq!(version, LATEST_VERSION);
    for t in [
        "accounts",
        "messages",
        "messages_fts",
        "thread_folders",
        "templates",
        "avatars",
        "category_rules",
        "events",
        "contacts",
        "mcp_profiles",
        "audit_log",
        "settings",
    ] {
        assert!(tables.iter().any(|n| n == t), "missing table {t}");
    }
    drop(store);

    // On disk the file must not look like plain SQLite.
    let header = std::fs::read(&path).unwrap();
    assert!(
        !header.starts_with(b"SQLite format 3"),
        "database is not encrypted"
    );
}

#[tokio::test]
async fn wrong_key_is_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("flymail.db");
    drop(Store::open(&path, &key(1)).unwrap());
    let err = Store::open(&path, &key(2)).unwrap_err();
    assert!(matches!(err, StoreError::WrongKey), "got {err:?}");
}

#[tokio::test]
async fn migrations_are_idempotent() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("flymail.db");
    let first = Store::open(&path, &key(3)).unwrap();
    assert_eq!(first.info().schema_version_before, 0);
    drop(first);
    let second = Store::open(&path, &key(3)).unwrap();
    assert_eq!(second.info().schema_version_before, LATEST_VERSION);
}

#[tokio::test]
async fn newer_schema_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("flymail.db");
    let store = Store::open(&path, &key(4)).unwrap();
    store
        .write(|tx| {
            tx.execute_batch(&format!("PRAGMA user_version = {}", LATEST_VERSION + 1))?;
            Ok(())
        })
        .await
        .unwrap();
    drop(store);
    let err = Store::open(&path, &key(4)).unwrap_err();
    assert!(matches!(err, StoreError::TooNew { .. }), "got {err:?}");
}

#[tokio::test]
async fn settings_round_trip_and_store_only_overrides() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("flymail.db"), &key(5)).unwrap();

    let mut s = Settings::default();
    s.appearance.theme = ThemePreference::Dark;
    s.appearance.sidebar_collapsed = true;
    store
        .write(move |tx| flymail_store::settings::save(tx, s))
        .await
        .unwrap();

    let (loaded, rows) = store
        .read(|c| {
            let rows: i64 = c.query_row("SELECT count(*) FROM settings", [], |r| r.get(0))?;
            Ok((flymail_store::settings::load(c)?, rows))
        })
        .await
        .unwrap();
    assert_eq!(rows, 2);
    assert_eq!(loaded.appearance.theme, ThemePreference::Dark);
    assert!(loaded.appearance.sidebar_collapsed);
}

#[tokio::test]
async fn fts5_search_works() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("flymail.db"), &key(6)).unwrap();
    let hits = store
        .write(|tx| {
            tx.execute(
                "INSERT INTO messages_fts(rowid, subject, from_text, to_text, body, attachments)
                 VALUES (1, 'Esame di Reti', 'Mario Rossi', 'me', 'Le date dell''appello', '')",
                [],
            )?;
            let n: i64 = tx.query_row(
                "SELECT count(*) FROM messages_fts WHERE messages_fts MATCH 'appel*'",
                [],
                |r| r.get(0),
            )?;
            Ok(n)
        })
        .await
        .unwrap();
    assert_eq!(hits, 1);
}

#[test]
fn key_is_created_once_and_missing_key_is_detected() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("flymail.db");
    let secrets = MemorySecrets::default();

    let (_, status) = provision_key(&secrets, &path).unwrap();
    assert_eq!(status, KeyStatus::Created);
    let (_, status) = provision_key(&secrets, &path).unwrap();
    assert_eq!(status, KeyStatus::Existing);

    // Database present but key gone: must not silently create a new key.
    std::fs::write(&path, b"x").unwrap();
    secrets.delete(&SecretKey::database_key()).unwrap();
    assert!(matches!(
        provision_key(&secrets, &path),
        Err(StoreError::KeyMissing)
    ));
}
