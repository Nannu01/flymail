//! Work on a phone when nobody is looking: Android starts it now and then, for a few minutes,
//! often without the app (`docs/ANDROID.md`).
//!
//! If the app is alive it does everything by itself and here it is only waited for. If not,
//! each account gets one round: send what is waiting, read the news, tell the user. The two
//! never work together: [`make_way`] ends a round when the app starts.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use flymail_mail::sync::{SyncError, SyncEvent};
use flymail_store::mail::{self as repo, AccountRow};
use flymail_store::notify::{latest_received, new_messages};
use flymail_store::ops::{self, Action};
use flymail_store::{Store, StoreError, compose, devices as records, snooze};
use tauri::Manager;
use tokio::sync::{Mutex, Notify};
use tokio::time::Instant;

use crate::commands::calendar::{Reminder, next_reminder, reminders_between};
use crate::notify::{Notice, about_events, about_mail, about_reminders, about_sign_in, present};
use crate::state::{self, AppState};
use crate::{devices, phone, sync};

const MINUTE: i64 = 60 * 1000;
/// Android stops a job after ten minutes.
const PATIENCE: Duration = Duration::from_secs(8 * 60);
/// And who is woken by an alarm after one: a look reads the mail for this long at most, and
/// has a little more to tell what it found.
const LOOK: Duration = Duration::from_secs(40);
const TELL: Duration = Duration::from_secs(10);
/// What the app alive gets to finish a round.
const LIVE_WAIT: Duration = Duration::from_secs(6);
/// Longest time to undo a send, and a little more.
const LEAVE_WAIT: Duration = Duration::from_secs(75);
/// Messages do not always arrive in the order they were received.
const OUT_OF_ORDER: i64 = 10 * MINUTE;
const PREFETCH: u32 = 10;
/// Alarms are set for what is due up to here: each pass looks further.
const HORIZON: i64 = 36 * 60 * MINUTE;
/// Reminders older than this are no use any more.
const TOO_LATE: i64 = 12 * 60 * MINUTE;
const ALERTS: &str = "alerts";

/// How much to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Round {
    /// Only whether there is new mail, in a few seconds.
    Look,
    /// Mail, calendars and devices; sends what is waiting.
    News,
    /// And goes on downloading the old messages.
    History,
}

/// Held by who is working: one at a time.
static TURN: Mutex<()> = Mutex::const_new(());
static STOP: AtomicBool = AtomicBool::new(false);
static STOPPED: Notify = Notify::const_new();

/// The database, opened once for the app and for who works without it.
fn open() -> Option<Store> {
    let dir = state::data_dir(std::env::temp_dir());
    crate::logs::init(&dir);
    state::open_database(&dir).ok()
}

fn store_of(app: &tauri::AppHandle) -> Option<Store> {
    app.try_state::<AppState>()?.db.as_ref().ok().cloned()
}

fn store() -> Option<Store> {
    phone::live().map_or_else(open, |app| store_of(&app))
}

/// The app starts: ends the round in progress, if any, and waits for it.
pub async fn make_way() {
    STOP.store(true, Ordering::Release);
    STOPPED.notify_waiters();
    if tokio::time::timeout(Duration::from_secs(20), TURN.lock())
        .await
        .is_err()
    {
        tracing::warn!("the round in the background does not end");
    }
}

/// What can be left halfway: it goes on next time.
async fn unless_stopped<T>(work: impl Future<Output = T>) -> Option<T> {
    let stopped = STOPPED.notified();
    if STOP.load(Ordering::Acquire) {
        return None;
    }
    tokio::select! {
        out = work => Some(out),
        () = stopped => None,
    }
}

/// Looks for news.
pub async fn pass(what: Round) {
    if let Some(app) = phone::live() {
        let Some(state) = app.try_state::<AppState>() else {
            return;
        };
        if let Some(mail) = state.mail.get() {
            mail.flush();
            if what != Round::Look {
                mail.pim().wake(None, None);
            }
            // The news come by themselves even if this does not wait for the end.
            let _ = tokio::time::timeout(LOOK, mail.refresh(None)).await;
        }
        if let Some(devices) = state.devices.get() {
            devices.wake();
        }
        // The notifications come a moment after the news.
        tokio::time::sleep(LIVE_WAIT).await;
        set_alarm().await;
        return;
    }
    let Ok(_turn) = TURN.try_lock() else {
        return;
    };
    STOP.store(false, Ordering::Release);
    let Some(store) = open() else {
        return;
    };
    let accounts = match store.read(repo::list_accounts).await {
        Ok(a) => a,
        Err(e) => {
            tracing::warn!(error = %e, "cannot list accounts");
            return;
        }
    };
    tracing::info!(accounts = accounts.len(), ?what, "round in the background");
    let rounds = accounts.iter().map(|a| round(&store, a, what));
    let all = futures_util::future::join_all(rounds);
    let patience = if what == Round::Look {
        LOOK + TELL
    } else {
        PATIENCE
    };
    if tokio::time::timeout(patience, all).await.is_err() {
        tracing::info!("round in the background not finished");
    }
    tell(due(&store).await);
    set_alarm_in(&store).await;
}

fn tell(notices: impl IntoIterator<Item = Notice>) {
    for n in notices {
        phone::notify(&n);
    }
}

async fn round(store: &Store, account: &AccountRow, what: Round) {
    let id = account.id;
    let shared = Arc::new(AtomicBool::new(false));
    let events: flymail_mail::sync::EventSink = {
        let shared = shared.clone();
        Arc::new(move |event| {
            if matches!(event, SyncEvent::Devices { .. }) {
                shared.store(true, Ordering::Release);
            }
        })
    };
    let (mail, pim) = match sync::build(store, account, events).await {
        Ok(Some(found)) => found,
        Ok(None) => return,
        Err(e) => {
            tracing::warn!(account = id, error = %e, "account not started");
            return;
        }
    };
    if account.services.mail {
        // A look may be stopped at any moment: a message could leave twice.
        if what != Round::Look {
            send(store, &mail.interactive()).await;
        }
        match news(store, id, &mail, what).await {
            Ok(found) => {
                tell(phone::with_pictures(store, about_mail(store, id, found).await).await);
            }
            Err(e) if e.needs_reconnect() => {
                tracing::warn!(account = id, error = %e, "sign-in refused");
                signed_out(store, account, &e).await;
                return;
            }
            Err(e) => tracing::info!(account = id, error = %e, "news not read"),
        }
        if what == Round::Look {
            return;
        }
        if let Some(Err(e)) = unless_stopped(devices::once(store, &mail)).await {
            tracing::info!(error = %e.message, "the devices could not talk");
        }
        let _ = unless_stopped(mail.prefetch_bodies(PREFETCH)).await;
    }
    if what == Round::Look {
        return;
    }
    let _ = unless_stopped(pim.calendars_once()).await;
    if what == Round::History
        && account.services.mail
        && let Some(Err(e)) = unless_stopped(mail.backfill(false)).await
    {
        tracing::info!(account = id, error = %e, "history download interrupted");
    }
}

/// Sends what is waiting. Never stopped halfway: a message could leave twice.
async fn send(store: &Store, mail: &flymail_mail::Provider) {
    if STOP.load(Ordering::Acquire) {
        return;
    }
    let account = mail.account();
    let ready = store
        .write(move |tx| {
            ops::recover(tx, account)?;
            compose::collect_blobs(tx)
        })
        .await;
    if ready.is_err() {
        return;
    }
    if let Err(e) = mail.drain().await {
        tracing::info!(account, error = %e, "changes not sent yet");
    }
}

/// Reads the mail; returns what was not there before.
async fn news(
    store: &Store,
    account: i64,
    mail: &flymail_mail::Provider,
    what: Round,
) -> Result<Vec<flymail_store::notify::NewMessage>, SyncError> {
    let everything = store
        .read(flymail_store::settings::load)
        .await?
        .notifications
        .everything;
    let (floor, known) = store
        .read(move |c| {
            let floor = latest_received(c)?
                .get(&account)
                .map(|at| (*at).min(repo::now_ms()) - OUT_OF_ORDER);
            let known = match floor {
                Some(at) => new_messages(c, account, at, everything)?,
                None => Vec::new(),
            };
            Ok((floor, known))
        })
        .await?;
    let time = if what == Round::Look { LOOK } else { PATIENCE };
    match unless_stopped(tokio::time::timeout(time, mail.run_once())).await {
        None => return Ok(Vec::new()),
        Some(Ok(result)) => {
            result?;
        }
        // What arrived in time is told now: next time it would not be new.
        Some(Err(_)) => tracing::info!(account, "the look took too long"),
    }
    // An account just added brings years of messages: none of them is news.
    let Some(floor) = floor else {
        return Ok(Vec::new());
    };
    let found = store
        .read(move |c| new_messages(c, account, floor, everything))
        .await?;
    Ok(found
        .into_iter()
        .filter(|m| !known.iter().any(|k| k.id == m.id))
        .collect())
}

async fn signed_out(store: &Store, account: &AccountRow, why: &SyncError) {
    let (id, detail) = (account.id, crate::error::explain(why));
    let saved = store
        .write(move |tx| repo::set_account_status(tx, id, "auth_required", Some(&detail)))
        .await;
    if saved.is_ok() && account.status != "auth_required" {
        tell([about_sign_in(store, &account.label).await]);
    }
}

/// The reminders of events due since the last look, whoever looked.
pub async fn events_due(store: &Store) -> Result<Vec<Reminder>, StoreError> {
    store
        .write(|tx| {
            let now = repo::now_ms();
            let last = records::state(tx, ALERTS)?
                .and_then(|at| at.parse().ok())
                .unwrap_or(now);
            records::set_state(tx, ALERTS, Some(&now.to_string()))?;
            reminders_between(tx, last.max(now - TOO_LATE), now)
        })
        .await
}

/// Events and conversations whose moment has come.
async fn due(store: &Store) -> Vec<Notice> {
    let mut out = Vec::new();
    match events_due(store).await {
        Ok(found) => out.extend(about_events(store, &found).await),
        Err(e) => tracing::warn!(error = %e, "cannot look for the reminders of events"),
    }
    let woken = store
        .write(|tx| {
            let threads = snooze::wake_due(tx)?;
            ops::act(tx, &threads, &Action::Remind)?;
            Ok(threads)
        })
        .await;
    match woken {
        Ok(threads) if !threads.is_empty() => out.extend(about_reminders(store, threads).await),
        Ok(_) => {}
        Err(e) => tracing::warn!(error = %e, "cannot check the reminders"),
    }
    out
}

/// An alarm rang: tells what is due and sets the next one. What has to be sent leaves with a
/// round.
pub async fn alerts() {
    let Some(store) = store() else {
        return;
    };
    let notices = due(&store).await;
    if let Some(app) = phone::live() {
        for n in &notices {
            present(&app, n);
        }
        let _ = tauri::Emitter::emit(&app, "mail-changed", sync::AccountEvent { account_id: 0 });
        if let Some(mail) = app.state::<AppState>().mail.get() {
            mail.flush();
        }
    } else {
        tell(notices);
        let to_send = store.read(|c| ops::sends_due(c, 0)).await;
        if to_send.is_ok_and(|s| !s.is_empty()) {
            phone::work();
        }
    }
    set_alarm_in(&store).await;
}

/// The user leaves the app: what was just sent must go, and the alarms must be right.
pub async fn leave() {
    let Some(app) = phone::live() else {
        return;
    };
    let Some(store) = store_of(&app) else {
        return;
    };
    set_alarm_in(&store).await;
    let end = Instant::now() + LEAVE_WAIT;
    let mail = app.state::<AppState>().mail.get().cloned();
    if let Some(mail) = mail {
        mail.flush();
        while Instant::now() < end && !phone::in_front() {
            let waiting = store.read(|c| ops::sends_due(c, 2 * MINUTE)).await;
            if waiting.is_ok_and(|w| w.is_empty()) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
    }
    if let Some(devices) = app.state::<AppState>().devices.get() {
        devices.finish().await;
    }
    set_alarm_in(&store).await;
}

async fn set_alarm() {
    if let Some(store) = store() {
        set_alarm_in(&store).await;
    }
}

/// Asks to be woken up for the next thing due: an event, "Ricorda dopo", a message to send.
async fn set_alarm_in(store: &Store) {
    let next = store
        .read(|c| {
            let now = repo::now_ms();
            let mut next = vec![snooze::next_due(c)?, next_reminder(c, now, now + HORIZON)?];
            for account in repo::list_accounts(c)? {
                // What is late waits for the network, not for a clock.
                next.push(ops::next_due(c, account.id)?.filter(|at| *at > now));
            }
            Ok(next.into_iter().flatten().min())
        })
        .await;
    match next {
        Ok(at) => phone::alarm(at),
        Err(e) => tracing::warn!(error = %e, "cannot set the alarms"),
    }
}

/// A button of a notification. The server hears of it in the round that follows.
pub async fn act(thread: i64, action: &str) {
    let action = match action {
        "read" => Action::Read,
        "archive" => Action::Archive,
        "trash" => Action::Trash,
        _ => return,
    };
    let Some(store) = store() else {
        return;
    };
    if let Err(e) = store
        .write(move |tx| ops::act(tx, &[thread], &action))
        .await
    {
        tracing::warn!(error = %e, "action not done");
        return;
    }
    if let Some(app) = phone::live() {
        let _ = tauri::Emitter::emit(&app, "mail-changed", sync::AccountEvent { account_id: 0 });
        if let Some(mail) = app.state::<AppState>().mail.get() {
            mail.flush();
        }
    }
    phone::work();
}
