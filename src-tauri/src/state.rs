//! Application state shared by commands.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, OnceLock};

use flymail_auth::SystemStore;
use flymail_store::mail::CategoryBefore;
use flymail_store::{KeyStatus, Store, StoreError, provision_key};
use serde::Serialize;
use specta::Type;

use crate::error::{CommandError, ErrorKind};

#[derive(Debug)]
pub struct AppState {
    pub db: Result<Store, DbFailure>,
    pub smoke_test: bool,
    /// Set by `frontend_ready`; the window-reveal fallback in `lib.rs` reads it.
    pub frontend_ready: AtomicBool,
    pub updates: tokio::sync::Mutex<UpdatesState>,
    /// No window: only the icon in the tray.
    pub hidden: AtomicBool,
    /// The server for the agents, started once the database is open.
    pub agents: OnceLock<Arc<crate::agents::Agents>>,
    /// Background sync, started once the database is open.
    pub mail: OnceLock<Arc<crate::sync::Supervisor>>,
    /// What the user's devices share, started once the database is open.
    pub devices: OnceLock<Arc<crate::devices::DeviceSync>>,
    /// Native notifications, started once the database is open.
    pub notifier: OnceLock<Arc<crate::notify::Notifier>>,
    /// Cancels the Google consent in progress, if any.
    pub pending_auth: Mutex<Option<tokio::sync::oneshot::Sender<()>>>,
    /// Events that came before the page was ready (`navigation::tell`).
    pub waiting: Mutex<Vec<(&'static str, serde_json::Value)>>,
    /// Messages whose remote images the user chose to load once (not remembered).
    pub images_once: Mutex<HashSet<i64>>,
    /// Recently downloaded attachments, so previews and saves do not download twice.
    pub attachments: Mutex<AttachmentCache>,
    pub avatars: crate::avatars::AvatarService,
    pub category_undo: Mutex<CategoryUndo>,
    /// The last command given to the AI, until the user leaves it.
    pub assistant: Mutex<Option<Arc<crate::ai::assistant::Session>>>,
}

/// The last changes of category, to take them back.
#[derive(Debug, Default)]
pub struct CategoryUndo {
    entries: VecDeque<(i64, Vec<CategoryBefore>)>,
    last: i64,
}

impl CategoryUndo {
    /// As many as the interface remembers.
    const LIMIT: usize = 20;

    pub fn push(&mut self, before: Vec<CategoryBefore>) -> i64 {
        self.last += 1;
        self.entries.push_back((self.last, before));
        if self.entries.len() > Self::LIMIT {
            self.entries.pop_front();
        }
        self.last
    }

    pub fn take(&mut self, id: i64) -> Option<Vec<CategoryBefore>> {
        let at = self.entries.iter().position(|(i, _)| *i == id)?;
        self.entries.remove(at).map(|(_, before)| before)
    }
}

/// Bytes of recently used attachments, in memory only (never written to disk in clear).
#[derive(Debug, Default)]
pub struct AttachmentCache {
    entries: HashMap<i64, Arc<Vec<u8>>>,
    order: VecDeque<i64>,
    bytes: usize,
}

impl AttachmentCache {
    const LIMIT: usize = 96 * 1024 * 1024;

    pub fn get(&self, id: i64) -> Option<Arc<Vec<u8>>> {
        self.entries.get(&id).cloned()
    }

    pub fn put(&mut self, id: i64, data: Arc<Vec<u8>>) {
        if data.len() > Self::LIMIT / 4 || self.entries.contains_key(&id) {
            return;
        }
        self.bytes += data.len();
        self.entries.insert(id, data);
        self.order.push_back(id);
        while self.bytes > Self::LIMIT {
            let Some(old) = self.order.pop_front() else {
                break;
            };
            if let Some(d) = self.entries.remove(&old) {
                self.bytes -= d.len();
            }
        }
    }
}

/// The update found by the last check, kept until it is installed.
#[derive(Default)]
pub struct UpdatesState {
    pub pending: Option<crate::updates::Found>,
    pub token_expires: Option<String>,
}

impl std::fmt::Debug for UpdatesState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("UpdatesState")
            .field("pending", &self.pending.as_ref().map(|u| &u.version))
            .field("token_expires", &self.token_expires)
            .finish()
    }
}

impl AppState {
    pub fn store(&self) -> Result<&Store, CommandError> {
        self.db
            .as_ref()
            .map_err(|f| CommandError::new(ErrorKind::DatabaseUnavailable, f.message.clone()))
    }

    pub fn mail(&self) -> Result<&Arc<crate::sync::Supervisor>, CommandError> {
        self.mail
            .get()
            .ok_or_else(|| CommandError::new(ErrorKind::DatabaseUnavailable, "mail not started"))
    }
}

/// Why the database could not be opened, in a form the UI can explain.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct DbFailure {
    pub reason: DbFailureReason,
    pub message: String,
}

#[derive(Debug, Clone, Copy, Serialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum DbFailureReason {
    KeyMissing,
    WrongKey,
    TooNew,
    KeychainUnavailable,
    Other,
}

/// Where Flymail keeps its data. `FLYMAIL_DATA_DIR` overrides it (tests, smoke test, profiles).
pub fn data_dir(default: PathBuf) -> PathBuf {
    std::env::var_os("FLYMAIL_DATA_DIR").map_or(default, PathBuf::from)
}

/// Keychain service: `FLYMAIL_KEYCHAIN_SERVICE` overrides it so test runs never touch real secrets.
pub fn keychain() -> SystemStore {
    match std::env::var("FLYMAIL_KEYCHAIN_SERVICE") {
        Ok(service) if !service.is_empty() => flymail_auth::system_store(&service),
        _ => flymail_auth::system_store(flymail_auth::SERVICE),
    }
}

pub fn open_database(dir: &Path) -> Result<Store, DbFailure> {
    // On a phone the work in the background may have opened it already.
    #[cfg(mobile)]
    static OPEN: Mutex<Option<Store>> = Mutex::new(None);
    #[cfg(mobile)]
    let mut already = OPEN
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    #[cfg(mobile)]
    if let Some(store) = already.as_ref() {
        return Ok(store.clone());
    }
    let path = dir.join("flymail.db");
    let secrets = keychain();
    let result = provision_key(&secrets, &path).and_then(|(key, status)| {
        if status == KeyStatus::Created {
            tracing::info!("created a new database key in the keychain");
        }
        Store::open(&path, &key)
    });
    #[cfg(mobile)]
    if let Ok(store) = &result {
        *already = Some(store.clone());
    }
    result.map_err(|e| {
        let reason = match &e {
            StoreError::KeyMissing => DbFailureReason::KeyMissing,
            StoreError::WrongKey => DbFailureReason::WrongKey,
            StoreError::TooNew { .. } => DbFailureReason::TooNew,
            StoreError::Secret(_) => DbFailureReason::KeychainUnavailable,
            _ => DbFailureReason::Other,
        };
        tracing::error!(?reason, error = %e, "could not open the database");
        DbFailure {
            reason,
            message: e.to_string(),
        }
    })
}
