//! Sync supervisor: one background task per account (`docs/ARCHITECTURE.md` §4.5).
//!
//! Each task runs a sync step, then waits for the next poll (60 s) or a wake-up (new account,
//! "sync now", reconnect). Network errors back off exponentially up to 5 minutes; a revoked
//! grant puts the account in `auth_required` and the task waits until it is reconnected.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use flymail_auth::google::{ClientCredentials, Endpoints, TokenManager};
use flymail_core::{SecretKey, SecretStore};
use flymail_mail::gmail::{GmailClient, GmailSync, SyncEvent};
use flymail_store::Store;
use flymail_store::mail::{self as repo, AccountRow};
use serde::Serialize;
use specta::Type;
use tauri::{AppHandle, Emitter};
use tokio::sync::Notify;
use zeroize::Zeroizing;

use crate::error::{CommandError, ErrorKind};
use crate::state;

/// Poll interval while the app runs (criterion: new mail within 90 s).
const POLL: Duration = Duration::from_secs(60);
const MAX_BACKOFF: Duration = Duration::from_secs(300);
/// Recent messages whose bodies are downloaded ahead of time after each sync.
const PREFETCH: u32 = 40;

/// Event payloads (frontend: `listen("mail-changed", …)`).
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SyncProgress {
    #[specta(type = specta_typescript::Number)]
    pub account_id: i64,
    pub done: u32,
    pub total: u32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct AccountEvent {
    account_id: i64,
}

struct Worker {
    sync: GmailSync,
    wake: Arc<Notify>,
    task: tauri::async_runtime::JoinHandle<()>,
}

pub struct Supervisor {
    app: AppHandle,
    store: Store,
    workers: Mutex<HashMap<i64, Worker>>,
    progress: Arc<Mutex<HashMap<i64, SyncProgress>>>,
}

impl std::fmt::Debug for Supervisor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Supervisor").finish_non_exhaustive()
    }
}

/// The Google OAuth client saved by the wizard.
pub fn load_google_client() -> Result<Option<ClientCredentials>, CommandError> {
    match state::keychain().get(&SecretKey::google_client()) {
        Ok(raw) => {
            let raw = Zeroizing::new(raw);
            serde_json::from_slice(&raw).map(Some).map_err(|_| {
                CommandError::new(ErrorKind::Keychain, "saved Google client unreadable")
            })
        }
        Err(flymail_core::SecretError::NotFound) => Ok(None),
        Err(e) => Err(CommandError::new(ErrorKind::Keychain, e.to_string())),
    }
}

impl Supervisor {
    pub fn new(app: AppHandle, store: Store) -> Arc<Self> {
        Arc::new(Self {
            app,
            store,
            workers: Mutex::default(),
            progress: Arc::default(),
        })
    }

    /// Starts every enabled account (at launch).
    pub async fn start_all(self: &Arc<Self>) {
        let accounts = match self.store.read(repo::list_accounts).await {
            Ok(a) => a,
            Err(e) => {
                tracing::error!(error = %e, "cannot list accounts");
                return;
            }
        };
        for account in accounts {
            if let Err(e) = self.start(&account).await {
                tracing::warn!(account = account.id, error = %e, "account not started");
            }
        }
    }

    async fn set_status(&self, account: i64, status: &'static str, detail: Option<String>) {
        let result = self
            .store
            .write(move |tx| repo::set_account_status(tx, account, status, detail.as_deref()))
            .await;
        if let Err(e) = result {
            tracing::warn!(account, error = %e, "cannot save the account status");
        }
        let _ = self.app.emit(
            "accounts-changed",
            AccountEvent {
                account_id: account,
            },
        );
    }

    /// Builds the account's Gmail client from the keychain. `None` if it must be reconnected.
    async fn build(&self, account: &AccountRow) -> Result<Option<GmailSync>, CommandError> {
        let id = account.id;
        let (client, refresh) = tokio::task::spawn_blocking(move || {
            let client = load_google_client()?;
            let refresh = match state::keychain().get(&SecretKey::for_account(id, "oauth-refresh"))
            {
                Ok(v) => Some(Zeroizing::new(String::from_utf8_lossy(&v).into_owned())),
                Err(flymail_core::SecretError::NotFound) => None,
                Err(e) => return Err(CommandError::new(ErrorKind::Keychain, e.to_string())),
            };
            Ok((client, refresh))
        })
        .await
        .map_err(|e| CommandError::new(ErrorKind::Keychain, e.to_string()))??;
        let (Some(client), Some(refresh)) = (client, refresh) else {
            return Ok(None);
        };
        let http = flymail_net::http_client();
        let tokens = TokenManager::new(http.clone(), Endpoints::default(), client, refresh, None);
        let app = self.app.clone();
        let progress = self.progress.clone();
        let events = Arc::new(move |event: SyncEvent| match event {
            SyncEvent::Progress {
                account,
                done,
                total,
            } => {
                let p = SyncProgress {
                    account_id: account,
                    done: u32::try_from(done).unwrap_or(u32::MAX),
                    total: u32::try_from(total).unwrap_or(u32::MAX),
                };
                if let Ok(mut map) = progress.lock() {
                    if done >= total {
                        map.remove(&account);
                    } else {
                        map.insert(account, p.clone());
                    }
                }
                let _ = app.emit("sync-progress", p);
            }
            SyncEvent::Changed { account } => {
                let _ = app.emit(
                    "mail-changed",
                    AccountEvent {
                        account_id: account,
                    },
                );
            }
        });
        Ok(Some(GmailSync {
            store: self.store.clone(),
            client: GmailClient::new(http, GmailClient::default_base(), Arc::new(tokens)),
            account: account.id,
            account_email: account.email.clone(),
            window_days: 90,
            events,
        }))
    }

    /// Starts (or restarts) the sync task of an account.
    pub async fn start(self: &Arc<Self>, account: &AccountRow) -> Result<(), CommandError> {
        self.stop(account.id);
        if account.provider != "gmail" {
            return Ok(());
        }
        let Some(sync) = self.build(account).await? else {
            self.set_status(
                account.id,
                "auth_required",
                Some("missing credentials".into()),
            )
            .await;
            return Ok(());
        };
        let wake = Arc::new(Notify::new());
        let me = Arc::clone(self);
        let task = tauri::async_runtime::spawn(me.clone().run(sync.clone(), wake.clone()));
        if let Ok(mut workers) = self.workers.lock() {
            workers.insert(account.id, Worker { sync, wake, task });
        }
        Ok(())
    }

    pub fn stop(&self, account: i64) {
        if let Some(w) = self
            .workers
            .lock()
            .ok()
            .and_then(|mut m| m.remove(&account))
        {
            w.task.abort();
        }
        if let Ok(mut p) = self.progress.lock() {
            p.remove(&account);
        }
    }

    /// Wakes one account (or all) for an immediate sync.
    pub fn wake(&self, account: Option<i64>) {
        if let Ok(workers) = self.workers.lock() {
            for (id, w) in workers.iter() {
                if account.is_none_or(|a| a == *id) {
                    w.wake.notify_one();
                }
            }
        }
    }

    pub fn gmail(&self, account: i64) -> Option<GmailSync> {
        self.workers
            .lock()
            .ok()
            .and_then(|w| w.get(&account).map(|w| w.sync.clone()))
    }

    pub fn progress(&self) -> Vec<SyncProgress> {
        self.progress
            .lock()
            .map(|p| p.values().cloned().collect())
            .unwrap_or_default()
    }

    async fn run(self: Arc<Self>, sync: GmailSync, wake: Arc<Notify>) {
        let account = sync.account;
        let mut failures: u32 = 0;
        loop {
            let delay = match sync.run_once().await {
                Ok(_) => {
                    if failures > 0 {
                        self.set_status(account, "ok", None).await;
                    }
                    failures = 0;
                    if let Err(e) = sync.prefetch_bodies(PREFETCH).await {
                        tracing::debug!(account, error = %e, "prefetch failed");
                    }
                    Some(POLL)
                }
                Err(e) if e.needs_reconnect() => {
                    tracing::warn!(account, error = %e, "Google access revoked");
                    self.set_status(account, "auth_required", Some(e.to_string()))
                        .await;
                    // Nothing to do until the user reconnects (which restarts this task).
                    None
                }
                Err(e) => {
                    failures += 1;
                    let wait =
                        (Duration::from_secs(2) * 2u32.pow(failures.min(8))).min(MAX_BACKOFF);
                    let status = if e.is_transient() { "offline" } else { "error" };
                    tracing::warn!(account, error = %e, retry_in = ?wait, "sync failed");
                    self.set_status(account, status, Some(e.to_string())).await;
                    Some(wait)
                }
            };
            match delay {
                Some(d) => {
                    tokio::select! {
                        () = wake.notified() => {}
                        () = tokio::time::sleep(d) => {}
                    }
                }
                None => wake.notified().await,
            }
        }
    }
}
