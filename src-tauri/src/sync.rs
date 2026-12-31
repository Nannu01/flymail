//! Sync supervisor: one background task per account (`docs/ARCHITECTURE.md` §4.5).
//!
//! Each task runs a sync step, then waits for news (a poll, or `IDLE`) or a wake-up (new account,
//! "sync now", reconnect). Network errors back off exponentially up to 5 minutes; a revoked
//! grant puts the account in `auth_required` and the task waits until it is reconnected.
//! A second task per account downloads the history (backfill) without delaying new mail.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use flymail_auth::google::{ClientCredentials, Endpoints, TokenManager};
use flymail_core::server::Protocol;
use flymail_core::{SecretKey, SecretStore};
use flymail_mail::Provider;
use flymail_mail::gmail::{GmailClient, GmailError, GmailSync};
use flymail_mail::imap::Target;
use flymail_mail::imap::sync::{ImapSync, Setup};
use flymail_mail::sync::{EventSink, Stage, SyncError, SyncEvent};
use flymail_store::Store;
use flymail_store::mail::{self as repo, AccountRow};
use flymail_store::ops;
use flymail_store::servers;
use flymail_store::snooze;
use serde::Serialize;
use specta::Type;
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::{Notify, watch};
use zeroize::Zeroizing;

use crate::error::{self, CommandError, ErrorKind};
use crate::pim::{Pim, Sources};
use crate::state::{self, AppState};

/// Names of the passwords in the keychain.
pub const IMAP_PASSWORD: &str = "imap-password";
pub const SMTP_PASSWORD: &str = "smtp-password";
/// Longest pause between two looks at the queue: the computer may sleep.
const QUEUE_CHECK: Duration = Duration::from_secs(60);
const MAX_BACKOFF: Duration = Duration::from_secs(300);
/// Recent messages whose bodies are downloaded ahead of time after each sync.
const PREFETCH: u32 = 20;
/// How long the list shows it is being updated.
const REFRESH_WAIT: Duration = Duration::from_secs(30);
/// How long closing the app may wait for the messages just sent.
#[cfg(desktop)]
const CLOSE_WAIT: Duration = Duration::from_secs(15);
/// Failures in a row before the user hears about it: a dropped connection or a computer that
/// just woke up fixes itself in seconds.
const QUIET_FAILURES: u32 = 3;
/// Interrupted history downloads in a row before giving up on IMAP for this run.
const IMAP_ATTEMPTS: u32 = 4;
/// Longest pause between two looks at the reminders: the computer may sleep, and new ones come.
const REMINDER_CHECK: Duration = Duration::from_secs(20);

/// Event payloads (frontend: `listen("mail-changed", …)`).
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SyncProgress {
    #[specta(type = specta_typescript::Number)]
    pub account_id: i64,
    /// Downloading message texts, after the list of all messages is complete.
    pub bodies: bool,
    pub done: u32,
    pub total: u32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountEvent {
    pub account_id: i64,
}

/// Something of a draft changed, or a message left.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct SentEvent {
    account_id: i64,
    draft_id: i64,
}

/// The server refused a change, which was undone.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RefusedEvent {
    account_id: i64,
    draft_id: Option<i64>,
    detail: String,
}

impl RefusedEvent {
    pub fn about(account_id: i64, detail: String) -> Self {
        Self {
            account_id,
            draft_id: None,
            detail,
        }
    }
}

/// How far the sync of an account is, for who waits for it.
#[derive(Debug, Clone, Copy, Default)]
struct Rounds {
    started: u64,
    finished: u64,
    /// The last one finished without errors.
    ok: bool,
}

struct Worker {
    /// `None` if the user does not want the mail of this account.
    sync: Option<Provider>,
    wake: Arc<Notify>,
    rounds: watch::Receiver<Rounds>,
    /// New operations in the queue.
    outbox: Arc<Notify>,
    tasks: Vec<tauri::async_runtime::JoinHandle<()>>,
}

pub struct Supervisor {
    app: AppHandle,
    store: Store,
    workers: Mutex<HashMap<i64, Worker>>,
    progress: Arc<Mutex<HashMap<i64, SyncProgress>>>,
    pim: Arc<Pim>,
}

impl std::fmt::Debug for Supervisor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Supervisor").finish_non_exhaustive()
    }
}

/// A secret of an account. Blocking.
fn load_secret(account: i64, name: &str) -> Result<Option<Zeroizing<String>>, CommandError> {
    match state::keychain().get(&SecretKey::for_account(account, name)) {
        Ok(v) => Ok(Some(Zeroizing::new(
            String::from_utf8_lossy(&Zeroizing::new(v)).into_owned(),
        ))),
        Err(flymail_core::SecretError::NotFound) => Ok(None),
        Err(e) => Err(CommandError::new(ErrorKind::Keychain, e.to_string())),
    }
}

/// The passwords to read and to send; the second only if it is different.
pub async fn load_passwords(
    account: i64,
) -> Result<(Option<Zeroizing<String>>, Option<Zeroizing<String>>), CommandError> {
    tokio::task::spawn_blocking(move || {
        Ok((
            load_secret(account, IMAP_PASSWORD)?,
            load_secret(account, SMTP_PASSWORD)?,
        ))
    })
    .await
    .map_err(|e| CommandError::new(ErrorKind::Keychain, e.to_string()))?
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

/// Builds the clients of an account from the keychain. `None` if it must be reconnected.
pub async fn build(
    store: &Store,
    account: &AccountRow,
    events: EventSink,
) -> Result<Option<(Provider, Sources)>, CommandError> {
    if account.provider == "gmail" {
        build_gmail(store, account, events).await
    } else {
        build_imap(store, account, events).await
    }
}

async fn build_gmail(
    store: &Store,
    account: &AccountRow,
    events: EventSink,
) -> Result<Option<(Provider, Sources)>, CommandError> {
    let id = account.id;
    let (client, refresh) = tokio::task::spawn_blocking(move || {
        let client = load_google_client()?;
        Ok::<_, CommandError>((client, load_secret(id, "oauth-refresh")?))
    })
    .await
    .map_err(|e| CommandError::new(ErrorKind::Keychain, e.to_string()))??;
    let (Some(client), Some(refresh)) = (client, refresh) else {
        return Ok(None);
    };
    let http = flymail_net::http_client();
    let tokens = Arc::new(TokenManager::new(
        http.clone(),
        Endpoints::default(),
        client,
        refresh,
        None,
    ));
    let pim = Sources::google(store, account, tokens.clone());
    let mail = Provider::Gmail(Box::new(GmailSync {
        store: store.clone(),
        client: GmailClient::new(http, GmailClient::default_base(), tokens),
        account: account.id,
        account_email: account.email.clone(),
        imap: Some(Target::tls("imap.gmail.com", 993)),
        events,
    }));
    Ok(Some((mail, pim)))
}

async fn build_imap(
    store: &Store,
    account: &AccountRow,
    events: EventSink,
) -> Result<Option<(Provider, Sources)>, CommandError> {
    let id = account.id;
    let (imap, smtp, dav) = store
        .read(move |c| {
            Ok((
                servers::get(c, id, Protocol::Imap)?,
                servers::get(c, id, Protocol::Smtp)?,
                servers::dav_urls(c, id)?,
            ))
        })
        .await?;
    let (imap_password, smtp_password) = load_passwords(id).await?;
    let (Some(imap), Some(smtp), Some(imap_password)) = (imap, smtp, imap_password) else {
        return Ok(None);
    };
    let username = &imap.config.username;
    let pim = Sources::dav(store, account, dav, username, &imap_password);
    let mail = Provider::Imap(ImapSync::new(Setup {
        store: store.clone(),
        account: id,
        account_email: account.email.clone(),
        imap: imap.config,
        smtp: smtp.config,
        smtp_password: smtp_password.unwrap_or_else(|| imap_password.clone()),
        imap_password,
        events,
    }));
    Ok(Some((mail, pim)))
}

impl Supervisor {
    pub fn new(app: AppHandle, store: Store) -> Arc<Self> {
        Arc::new(Self {
            pim: Pim::new(app.clone()),
            app,
            store,
            workers: Mutex::default(),
            progress: Arc::default(),
        })
    }

    /// Calendars and contacts.
    pub fn pim(&self) -> &Arc<Pim> {
        &self.pim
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
            .write(move |tx| {
                let before = repo::get_account(tx, account)?;
                repo::set_account_status(tx, account, status, detail.as_deref())?;
                Ok(before)
            })
            .await;
        match result {
            Ok(Some(before)) if status == "auth_required" && before.status != status => {
                if let Some(notifier) = self.app.state::<AppState>().notifier.get() {
                    notifier.needs_sign_in(&before.label).await;
                }
            }
            Ok(_) => {}
            Err(e) => tracing::warn!(account, error = %e, "cannot save the account status"),
        }
        let _ = self.app.emit(
            "accounts-changed",
            AccountEvent {
                account_id: account,
            },
        );
    }

    /// Turns what the sync tells into events for the frontend.
    fn events(&self) -> EventSink {
        let app = self.app.clone();
        let progress = self.progress.clone();
        Arc::new(move |event: SyncEvent| match event {
            SyncEvent::Progress {
                account,
                stage,
                done,
                total,
            } => {
                let p = SyncProgress {
                    account_id: account,
                    bodies: stage == Stage::Bodies,
                    done: u32::try_from(done).unwrap_or(u32::MAX),
                    total: u32::try_from(total).unwrap_or(u32::MAX),
                };
                if let Ok(mut map) = progress.lock() {
                    map.insert(account, p.clone());
                }
                let _ = app.emit("sync-progress", p);
            }
            SyncEvent::Idle { account } => {
                if let Ok(mut map) = progress.lock() {
                    map.remove(&account);
                }
                let idle = SyncProgress {
                    account_id: account,
                    bodies: false,
                    done: 0,
                    total: 0,
                };
                let _ = app.emit("sync-progress", idle);
            }
            SyncEvent::Devices { account } => {
                if let Some(devices) = app.state::<AppState>().devices.get() {
                    devices.heard(account);
                }
            }
            SyncEvent::Drafts { account } => {
                let _ = app.emit(
                    "drafts-changed",
                    AccountEvent {
                        account_id: account,
                    },
                );
            }
            SyncEvent::Sent { account, draft } => {
                let _ = app.emit(
                    "message-sent",
                    SentEvent {
                        account_id: account,
                        draft_id: draft,
                    },
                );
            }
            SyncEvent::Refused {
                account,
                draft,
                detail,
            } => {
                let _ = app.emit(
                    "change-refused",
                    RefusedEvent {
                        account_id: account,
                        draft_id: draft,
                        detail,
                    },
                );
            }
            SyncEvent::Changed { account } => {
                if let Some(notifier) = app.state::<AppState>().notifier.get() {
                    notifier.mail_changed(account);
                }
                let _ = app.emit(
                    "mail-changed",
                    AccountEvent {
                        account_id: account,
                    },
                );
            }
        })
    }

    /// Starts (or restarts) the sync task of an account.
    pub async fn start(self: &Arc<Self>, account: &AccountRow) -> Result<(), CommandError> {
        self.stop(account.id);
        let Some((sync, pim)) = build(&self.store, account, self.events()).await? else {
            self.set_status(
                account.id,
                "auth_required",
                Some("missing credentials".into()),
            )
            .await;
            return Ok(());
        };
        let wake = Arc::new(Notify::new());
        let outbox = Arc::new(Notify::new());
        let (told, rounds) = watch::channel(Rounds::default());
        let (sync, mut tasks) = if account.services.mail {
            let healthy = account.status == "ok";
            let tasks = self.mail_tasks(&sync, &wake, &outbox, told, healthy);
            (Some(sync), tasks)
        } else {
            // Problems of calendars and contacts have their own place.
            self.set_status(account.id, "ok", None).await;
            (None, Vec::new())
        };
        tasks.extend(self.pim.start(pim));
        if let Ok(mut workers) = self.workers.lock() {
            workers.insert(
                account.id,
                Worker {
                    sync,
                    wake,
                    rounds,
                    outbox,
                    tasks,
                },
            );
        }
        Ok(())
    }

    fn mail_tasks(
        self: &Arc<Self>,
        sync: &Provider,
        wake: &Arc<Notify>,
        outbox: &Arc<Notify>,
        rounds: watch::Sender<Rounds>,
        healthy: bool,
    ) -> Vec<tauri::async_runtime::JoinHandle<()>> {
        let me = Arc::clone(self);
        // The backfill needs the labels, which the first sync step downloads.
        let ready = Arc::new(Notify::new());
        vec![
            tauri::async_runtime::spawn(me.run(
                sync.clone(),
                wake.clone(),
                ready.clone(),
                outbox.clone(),
                rounds,
                healthy,
            )),
            tauri::async_runtime::spawn(run_backfill(sync.clone(), ready)),
            tauri::async_runtime::spawn(run_outbox(
                sync.interactive(),
                outbox.clone(),
                wake.clone(),
            )),
        ]
    }

    pub fn stop(&self, account: i64) {
        if let Some(w) = self
            .workers
            .lock()
            .ok()
            .and_then(|mut m| m.remove(&account))
        {
            for task in w.tasks {
                task.abort();
            }
        }
        self.pim.stop(account);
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

    /// Syncs one account (or all) and waits for it. Returns the accounts it did not work for.
    pub async fn refresh(&self, account: Option<i64>) -> Vec<i64> {
        let mut waiting = Vec::new();
        if let Ok(workers) = self.workers.lock() {
            for (id, w) in workers.iter() {
                if w.sync.is_none() || account.is_some_and(|a| a != *id) {
                    continue;
                }
                let rounds = w.rounds.clone();
                // One already going may have looked before the news came.
                let wanted = rounds.borrow().started + 1;
                waiting.push((*id, rounds, wanted));
                w.wake.notify_one();
            }
        }
        let end = tokio::time::Instant::now() + REFRESH_WAIT;
        let mut failed = Vec::new();
        for (id, mut rounds, wanted) in waiting {
            let done = rounds.wait_for(|r| r.finished >= wanted);
            // One that takes longer (the first download) goes on by itself.
            if let Ok(Ok(r)) = tokio::time::timeout_at(end, done).await
                && !r.ok
            {
                failed.push(id);
            }
        }
        failed
    }

    /// Tells every account there may be something new to send to the server.
    pub fn flush(&self) {
        if let Ok(workers) = self.workers.lock() {
            for w in workers.values() {
                w.outbox.notify_one();
            }
        }
    }

    /// Before the app closes: sends what the user has just sent instead of waiting for the end
    /// of the time to undo. What does not make it leaves at the next start.
    #[cfg(desktop)]
    pub async fn finish_sending(&self) {
        let horizon = 60_000;
        let due = match self
            .store
            .write(move |tx| {
                let ids = ops::sends_due(tx, horizon)?;
                ops::hurry(tx, &ids)?;
                Ok(ids.len())
            })
            .await
        {
            Ok(n) => n,
            Err(e) => {
                tracing::warn!(error = %e, "cannot check the outgoing messages");
                return;
            }
        };
        if due == 0 {
            return;
        }
        self.flush();
        let end = tokio::time::Instant::now() + CLOSE_WAIT;
        while tokio::time::Instant::now() < end {
            tokio::time::sleep(Duration::from_millis(200)).await;
            if let Ok(left) = self.store.read(move |c| ops::sends_due(c, horizon)).await
                && left.is_empty()
            {
                return;
            }
        }
        tracing::info!("closing with messages still to send");
    }

    /// Brings the conversations put off with "Ricorda dopo" back to the inbox at their time.
    pub async fn run_reminders(self: Arc<Self>) {
        loop {
            let woken = self
                .store
                .write(|tx| {
                    let threads = snooze::wake_due(tx)?;
                    // Among the read ones a reminder would go unnoticed.
                    ops::act(tx, &threads, &ops::Action::Remind)?;
                    Ok(threads)
                })
                .await;
            match woken {
                Ok(threads) if !threads.is_empty() => {
                    self.flush();
                    let _ = self.app.emit("reminders", threads.clone());
                    if let Some(notifier) = self.app.state::<AppState>().notifier.get() {
                        notifier.came_back(threads).await;
                    }
                }
                Ok(_) => {}
                Err(e) => tracing::warn!(error = %e, "cannot check the reminders"),
            }
            let next = self.store.read(snooze::next_due).await.ok().flatten();
            let wait = next.map_or(REMINDER_CHECK, |at| {
                Duration::from_millis(u64::try_from(at - repo::now_ms()).unwrap_or(0))
                    .clamp(Duration::from_secs(1), REMINDER_CHECK)
            });
            tokio::time::sleep(wait).await;
        }
    }

    pub fn provider(&self, account: i64) -> Option<Provider> {
        self.workers
            .lock()
            .ok()
            .and_then(|w| w.get(&account).and_then(|w| w.sync.clone()))
    }

    pub fn progress(&self) -> Vec<SyncProgress> {
        self.progress
            .lock()
            .map(|p| p.values().cloned().collect())
            .unwrap_or_default()
    }

    async fn run(
        self: Arc<Self>,
        sync: Provider,
        wake: Arc<Notify>,
        ready: Arc<Notify>,
        outbox: Arc<Notify>,
        rounds: watch::Sender<Rounds>,
        mut healthy: bool,
    ) {
        let account = sync.account();
        let mut failures: u32 = 0;
        loop {
            rounds.send_modify(|r| r.started += 1);
            let result = sync.run_once().await;
            rounds.send_modify(|r| {
                r.finished = r.started;
                r.ok = result.is_ok();
            });
            let next = match result {
                Ok(news) => {
                    if !healthy {
                        self.set_status(account, "ok", None).await;
                        healthy = true;
                    }
                    if failures > 0 || news {
                        // The network is back: send what was waiting for it. Or new messages
                        // went where the user taught, in or out of the spam.
                        outbox.notify_one();
                    }
                    failures = 0;
                    ready.notify_one();
                    if let Err(e) = sync.prefetch_bodies(PREFETCH).await {
                        tracing::debug!(account, error = %e, "prefetch failed");
                    }
                    Next::News
                }
                Err(e) if e.needs_reconnect() => {
                    tracing::warn!(account, error = %e, "sign-in refused");
                    self.set_status(account, "auth_required", Some(error::explain(&e)))
                        .await;
                    // Nothing to do until the user reconnects (which restarts this task).
                    Next::Reconnect
                }
                Err(e) => {
                    failures += 1;
                    let wait =
                        (Duration::from_secs(2) * 2u32.pow(failures.min(8))).min(MAX_BACKOFF);
                    tracing::warn!(account, error = %e, failures, retry_in = ?wait, "sync failed");
                    // Being asked to slow down is not a problem the user can solve.
                    let limited = matches!(e, SyncError::Gmail(GmailError::RateLimited(_)));
                    // Android takes the network away from the apps nobody is looking at.
                    let asleep = cfg!(mobile) && !window_active(&self.app);
                    if failures >= QUIET_FAILURES && !limited && !asleep {
                        let status = if e.is_transient() { "offline" } else { "error" };
                        self.set_status(account, status, Some(error::explain(&e)))
                            .await;
                        healthy = false;
                    }
                    Next::Retry(wait)
                }
            };
            match next {
                Next::News => sync.wait(window_active(&self.app), &wake).await,
                Next::Retry(d) => {
                    tokio::select! {
                        () = wake.notified() => {}
                        () = tokio::time::sleep(d) => {}
                    }
                }
                Next::Reconnect => wake.notified().await,
            }
        }
    }
}

/// The user is looking at Flymail.
#[cfg(mobile)]
pub fn window_active(_app: &AppHandle) -> bool {
    crate::phone::in_front()
}

/// The user is looking at Flymail.
#[cfg(desktop)]
pub fn window_active(app: &AppHandle) -> bool {
    app.get_webview_window("main")
        .and_then(|w| w.is_focused().ok())
        .unwrap_or(false)
}

/// What a sync task does after a step.
enum Next {
    News,
    Retry(Duration),
    Reconnect,
}

/// Downloads the history whenever the sync says it is `ready`, resuming after interruptions.
/// Its errors are not shown: new mail keeps arriving, and the download goes on by itself.
async fn run_backfill(sync: Provider, ready: Arc<Notify>) {
    let account = sync.account();
    loop {
        ready.notified().await;
        let mut failures: u32 = 0;
        while let Err(e) = sync.backfill(failures >= IMAP_ATTEMPTS).await {
            if e.needs_reconnect() {
                break;
            }
            failures += 1;
            let wait = (Duration::from_secs(5) * 2u32.pow(failures.min(6))).min(MAX_BACKOFF);
            tracing::warn!(account, error = %e, failures, retry_in = ?wait, "history download interrupted");
            tokio::time::sleep(wait).await;
        }
    }
}

/// Sends the queued changes to the server as they come, in order; without network it tries
/// again later. After each round the sync reads back what changed.
async fn run_outbox(sync: Provider, outbox: Arc<Notify>, wake: Arc<Notify>) {
    let account = sync.account();
    if let Err(e) = sync
        .store()
        .write(move |tx| {
            ops::recover(tx, account)?;
            flymail_store::compose::collect_blobs(tx)
        })
        .await
    {
        tracing::warn!(account, error = %e, "cannot recover the queue");
    }
    let mut failures: u32 = 0;
    loop {
        let wait = match sync.drain().await {
            Ok(round) => {
                failures = 0;
                if round.ran > 0 {
                    wake.notify_one();
                }
                round.next.map(|at| {
                    Duration::from_millis(u64::try_from(at - repo::now_ms()).unwrap_or(0))
                        // The computer may sleep: look at the clock from time to time.
                        .min(QUEUE_CHECK)
                })
            }
            Err(e) => {
                failures += 1;
                tracing::warn!(account, error = %e, failures, "changes not sent yet");
                Some((Duration::from_secs(1) * 2u32.pow(failures.min(8))).min(MAX_BACKOFF))
            }
        };
        match wait {
            Some(d) => {
                tokio::select! {
                    () = outbox.notified() => {}
                    () = tokio::time::sleep(d) => {}
                }
            }
            None => outbox.notified().await,
        }
    }
}
