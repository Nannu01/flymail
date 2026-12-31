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
        "lessons",
        "spam_lessons",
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

/// An update that adds a migration backs up the old database first, keeping the 3 newest.
#[tokio::test]
async fn backs_up_before_migrating_and_keeps_three() {
    const V1: &[(i64, &str)] = &[(1, "CREATE TABLE a (x INTEGER);")];
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("flymail.db");
    let k = key(9);
    let v = |n: i64| -> Vec<(i64, &'static str)> {
        let mut list = V1.to_vec();
        for version in 2..=n {
            list.push((version, "SELECT 1;"));
        }
        list
    };

    // Fresh database: nothing to back up.
    let store = Store::open_with_migrations(&path, &k, V1).unwrap();
    store
        .write(|tx| {
            tx.execute("INSERT INTO a VALUES (42)", [])?;
            Ok(())
        })
        .await
        .unwrap();
    drop(store);
    let backups = flymail_store::backup::backup_dir(&path);
    assert!(!backups.exists());

    // Same schema again: still nothing.
    drop(Store::open_with_migrations(&path, &k, V1).unwrap());
    assert!(!backups.exists());

    // Schema 1 → 2: one backup, readable with the same key and holding the data.
    drop(Store::open_with_migrations(&path, &k, &v(2)).unwrap());
    let entries: Vec<_> = std::fs::read_dir(&backups).unwrap().collect();
    assert_eq!(entries.len(), 1);
    let copy = entries[0].as_ref().unwrap().path();
    assert!(
        copy.file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with("flymail-v1-")
    );
    let restored = Store::open_with_migrations(&copy, &k, V1).unwrap();
    let x: i64 = restored
        .read(|c| Ok(c.query_row("SELECT x FROM a", [], |r| r.get(0))?))
        .await
        .unwrap();
    assert_eq!(x, 42);
    drop(restored);

    // Three more schema changes: only the three newest backups stay.
    for n in 3..=5 {
        std::thread::sleep(std::time::Duration::from_millis(5));
        drop(Store::open_with_migrations(&path, &k, &v(n)).unwrap());
    }
    let mut names: Vec<String> = std::fs::read_dir(&backups)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| {
            std::path::Path::new(n)
                .extension()
                .is_some_and(|e| e == "db")
        })
        .collect();
    names.sort();
    assert_eq!(names.len(), 3, "{names:?}");
    assert!(
        names.iter().all(|n| !n.starts_with("flymail-v1-")),
        "{names:?}"
    );
}

#[tokio::test]
async fn failed_migration_keeps_data_and_points_to_the_backup() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("flymail.db");
    let k = key(10);
    let v1: &[(i64, &str)] = &[(1, "CREATE TABLE a (x INTEGER); INSERT INTO a VALUES (7);")];
    drop(Store::open_with_migrations(&path, &k, v1).unwrap());

    let broken: &[(i64, &str)] = &[v1[0], (2, "ALTER TABLE missing ADD COLUMN y;")];
    let err = Store::open_with_migrations(&path, &k, broken).unwrap_err();
    let StoreError::Migration { backup, .. } = err else {
        panic!("expected a migration error, got {err:?}");
    };
    assert!(backup.exists());

    // The original database is untouched: still schema 1, data still there.
    let store = Store::open_with_migrations(&path, &k, v1).unwrap();
    let x: i64 = store
        .read(|c| Ok(c.query_row("SELECT x FROM a", [], |r| r.get(0))?))
        .await
        .unwrap();
    assert_eq!(x, 7);
}
