//! [`Store`]: one writer thread plus a pool of read-only connections.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;

use rusqlite::{Connection, OpenFlags, Transaction};
use tokio::sync::{Semaphore, oneshot};

use crate::backup;
use crate::migrations::{MIGRATIONS, current_version, migrate};
use crate::{DbKey, StoreError};

const READERS: usize = 4;

type WriteJob = Box<dyn FnOnce(&mut Connection) + Send>;

/// Handle to the database. Cheap to clone; all clones share the same connections.
#[derive(Clone, Debug)]
pub struct Store {
    inner: Arc<Inner>,
}

#[derive(Debug)]
struct Inner {
    path: PathBuf,
    writer: Mutex<mpsc::Sender<WriteJob>>,
    readers: Mutex<Vec<Connection>>,
    reader_slots: Semaphore,
    cipher_version: String,
    schema_version_before: i64,
}

/// Facts about the opened database, shown in diagnostics.
#[derive(Debug, Clone)]
pub struct OpenInfo {
    pub path: PathBuf,
    pub cipher_version: String,
    pub schema_version_before: i64,
}

impl Store {
    /// Opens (or creates) the encrypted database and applies pending migrations.
    pub fn open(path: &Path, key: &DbKey) -> Result<Self, StoreError> {
        Self::open_with_migrations(path, key, MIGRATIONS)
    }

    /// [`Store::open`] with an explicit migration list. Tests use it to simulate an app update
    /// that brings a newer schema.
    #[doc(hidden)]
    pub fn open_with_migrations(
        path: &Path,
        key: &DbKey,
        migrations: &[(i64, &str)],
    ) -> Result<Self, StoreError> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| {
                StoreError::Sqlite(rusqlite::Error::SqliteFailure(
                    rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_CANTOPEN),
                    Some(e.to_string()),
                ))
            })?;
        }

        let mut writer = open_connection(path, key, false)?;
        let cipher_version: String = writer
            .query_row("PRAGMA cipher_version", [], |r| r.get(0))
            .map_err(|_| StoreError::NoCipher)?;
        if cipher_version.is_empty() {
            return Err(StoreError::NoCipher);
        }
        let found = current_version(&writer)?;
        let latest = migrations.last().map_or(0, |m| m.0);
        // An existing database about to change schema is copied first: an update must never
        // be able to lose the user's data.
        let backup = if found > 0 && found < latest {
            Some(backup::create(&writer, path, found)?)
        } else {
            None
        };
        let schema_version_before = migrate(&mut writer, migrations).map_err(|e| match backup {
            Some(backup) => StoreError::Migration {
                source: Box::new(e),
                backup,
            },
            None => e,
        })?;

        let readers = (0..READERS)
            .map(|_| open_connection(path, key, true))
            .collect::<Result<Vec<_>, _>>()?;

        let (tx, rx) = mpsc::channel::<WriteJob>();
        thread::Builder::new()
            .name("flymail-db-writer".into())
            .spawn(move || {
                let mut conn = writer;
                while let Ok(job) = rx.recv() {
                    job(&mut conn);
                }
            })
            .map_err(|_| StoreError::WorkerGone)?;

        Ok(Self {
            inner: Arc::new(Inner {
                path: path.to_owned(),
                writer: Mutex::new(tx),
                readers: Mutex::new(readers),
                reader_slots: Semaphore::new(READERS),
                cipher_version,
                schema_version_before,
            }),
        })
    }

    #[must_use]
    pub fn info(&self) -> OpenInfo {
        OpenInfo {
            path: self.inner.path.clone(),
            cipher_version: self.inner.cipher_version.clone(),
            schema_version_before: self.inner.schema_version_before,
        }
    }

    /// Runs `f` in a write transaction on the writer thread. The transaction commits if `f`
    /// returns `Ok` and rolls back otherwise.
    pub async fn write<T, F>(&self, f: F) -> Result<T, StoreError>
    where
        T: Send + 'static,
        F: FnOnce(&Transaction<'_>) -> Result<T, StoreError> + Send + 'static,
    {
        let (done, result) = oneshot::channel();
        let job: WriteJob = Box::new(move |conn: &mut Connection| {
            let outcome = (|| {
                let tx = conn.transaction()?;
                let value = f(&tx)?;
                tx.commit()?;
                Ok(value)
            })();
            let _ = done.send(outcome);
        });
        self.inner
            .writer
            .lock()
            .map_err(|_| StoreError::WorkerGone)?
            .send(job)
            .map_err(|_| StoreError::WorkerGone)?;
        result.await.map_err(|_| StoreError::WorkerGone)?
    }

    /// Runs `f` on a read-only connection from the pool, on a blocking thread.
    pub async fn read<T, F>(&self, f: F) -> Result<T, StoreError>
    where
        T: Send + 'static,
        F: FnOnce(&Connection) -> Result<T, StoreError> + Send + 'static,
    {
        let _permit = self
            .inner
            .reader_slots
            .acquire()
            .await
            .map_err(|_| StoreError::WorkerGone)?;
        let inner = Arc::clone(&self.inner);
        tokio::task::spawn_blocking(move || {
            let conn = inner
                .readers
                .lock()
                .map_err(|_| StoreError::WorkerGone)?
                .pop()
                .ok_or(StoreError::WorkerGone)?;
            let outcome = f(&conn);
            if let Ok(mut pool) = inner.readers.lock() {
                pool.push(conn);
            }
            outcome
        })
        .await
        .map_err(|_| StoreError::WorkerGone)?
    }
}

fn open_connection(path: &Path, key: &DbKey, read_only: bool) -> Result<Connection, StoreError> {
    let flags = if read_only {
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX
    } else {
        OpenFlags::SQLITE_OPEN_READ_WRITE
            | OpenFlags::SQLITE_OPEN_CREATE
            | OpenFlags::SQLITE_OPEN_NO_MUTEX
    };
    let conn = Connection::open_with_flags(path, flags)?;
    // The key must be the very first statement on the connection.
    let statement =
        zeroize::Zeroizing::new(format!("PRAGMA key = \"{}\";", key.pragma_value().as_str()));
    conn.execute_batch(&statement)?;
    // Touching the schema is what actually decrypts page 1: a wrong key fails here.
    if conn
        .query_row("SELECT count(*) FROM sqlite_master", [], |r| {
            r.get::<_, i64>(0)
        })
        .is_err()
    {
        return Err(StoreError::WrongKey);
    }
    conn.execute_batch(
        "PRAGMA foreign_keys = ON;
         PRAGMA temp_store = MEMORY;
         PRAGMA cache_size = -65536;
         PRAGMA busy_timeout = 5000;",
    )?;
    if !read_only {
        conn.execute_batch("PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL;")?;
    }
    Ok(conn)
}
