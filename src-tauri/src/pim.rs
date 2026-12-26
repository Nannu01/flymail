//! Calendars and contacts in the background: two more tasks per account
//! (`docs/ARCHITECTURE.md` §4.6).
//!
//! Each round sends the user's changes and then reads what changed on the server. A problem
//! here (an API to turn on, a permission not given) never touches the mail of the account.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use flymail_auth::api::{ApiError, GoogleApi};
use flymail_auth::google::TokenManager;
use flymail_calendar::google::GoogleCalendar;
use flymail_calendar::sync::{CalendarSync, DavCalendars, Source as Calendars};
use flymail_calendar::{PimError, Round};
use flymail_contacts::people::People;
use flymail_contacts::sync::{ContactSync, DavBooks, Source as Contacts};
use flymail_core::mail::Address;
use flymail_net::dav::{Dav, DavError};
use flymail_store::mail::{self as repo, AccountRow};
use flymail_store::{Store, servers};
use serde::Serialize;
use specta::Type;
use tauri::{AppHandle, Emitter};
use tokio::sync::Notify;
use tokio::time::Instant;
use url::Url;
use zeroize::Zeroizing;

use crate::sync::{AccountEvent, RefusedEvent, window_active};

/// Between two looks at the server, with the window in front and without.
const CALENDAR_ACTIVE: Duration = Duration::from_secs(60);
const CALENDAR_IDLE: Duration = Duration::from_secs(5 * 60);
const CONTACTS_EVERY: Duration = Duration::from_secs(10 * 60);
/// Coming back to the window looks again, but not at every click on it.
const FOCUS_PAUSE: Duration = Duration::from_secs(20);
const MAX_BACKOFF: Duration = Duration::from_secs(5 * 60);
/// When only the user can fix it.
const BLOCKED: Duration = Duration::from_secs(15 * 60);
const OWN_PHOTO_EVERY: Duration = Duration::from_secs(12 * 3600);

/// Why calendars or contacts are not up to date.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum PimProblem {
    /// The API is off in the user's Google Cloud project.
    Disabled,
    /// The user did not give this permission to Flymail.
    MissingScope,
    /// User name or password refused.
    Auth,
    Offline,
    Other,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PimStatus {
    #[specta(type = specta_typescript::Number)]
    pub account_id: i64,
    /// `false` for an account that has none (IMAP without a `CalDAV` address).
    pub has_calendars: bool,
    pub has_contacts: bool,
    pub calendars: Option<PimProblem>,
    pub contacts: Option<PimProblem>,
}

fn problem(e: &PimError) -> PimProblem {
    match e {
        PimError::Google(ApiError::Disabled) => PimProblem::Disabled,
        PimError::Google(ApiError::MissingScope) => PimProblem::MissingScope,
        PimError::Google(ApiError::Auth(_)) | PimError::Dav(DavError::Auth) => PimProblem::Auth,
        e if e.is_transient() => PimProblem::Offline,
        _ => PimProblem::Other,
    }
}

/// What to synchronize for an account.
#[derive(Debug, Default)]
pub struct Sources {
    calendar: Option<CalendarSync>,
    contacts: Option<ContactSync>,
}

fn me(account: &AccountRow) -> Address {
    Address {
        name: Some(account.display_name.clone()).filter(|n| !n.contains('@')),
        email: account.email.clone(),
    }
}

pub fn icloud_urls() -> servers::DavUrls {
    servers::DavUrls {
        calendars: Some("https://caldav.icloud.com/".into()),
        contacts: Some("https://contacts.icloud.com/".into()),
    }
}

impl Sources {
    pub fn google(store: &Store, account: &AccountRow, tokens: Arc<TokenManager>) -> Self {
        let api = GoogleApi::new(flymail_net::http_client(), tokens);
        Self::new(
            store,
            account,
            Some(Calendars::Google(GoogleCalendar::new(api.clone()))),
            Some(Contacts::Google(People::new(api))),
        )
    }

    /// iCloud's servers are known; for the others the user gives the addresses.
    pub fn dav(
        store: &Store,
        account: &AccountRow,
        urls: servers::DavUrls,
        username: &str,
        password: &Zeroizing<String>,
    ) -> Self {
        let icloud = account.provider == "icloud";
        let (user, urls) = if icloud {
            (account.email.as_str(), icloud_urls())
        } else {
            (username, urls)
        };
        let source = |url: Option<String>| {
            let url = Url::parse(&url?).ok()?;
            Some((Dav::new(user, password.clone()), url))
        };
        Self::new(
            store,
            account,
            source(urls.calendars).map(|(d, u)| Calendars::Dav(DavCalendars::new(d, u))),
            source(urls.contacts).map(|(d, u)| Contacts::Dav(DavBooks::new(d, u))),
        )
    }

    /// One look at the calendars, for when there is no window.
    #[cfg(mobile)]
    pub async fn calendars_once(&self) {
        if let Some(sync) = &self.calendar
            && let Err(e) = sync.run().await
        {
            tracing::info!(account = sync.account, error = %e, "calendars not read");
        }
    }

    fn new(
        store: &Store,
        account: &AccountRow,
        calendar: Option<Calendars>,
        contacts: Option<Contacts>,
    ) -> Self {
        let wanted = account.services;
        Self {
            calendar: calendar
                .filter(|_| wanted.calendar)
                .map(|source| CalendarSync {
                    store: store.clone(),
                    account: account.id,
                    me: me(account),
                    source,
                }),
            contacts: contacts
                .filter(|_| wanted.contacts)
                .map(|source| ContactSync {
                    store: store.clone(),
                    account: account.id,
                    email: account.email.clone(),
                    source,
                }),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Calendar,
    Contacts,
}

struct Waker {
    account: i64,
    kind: Kind,
    now: Arc<Notify>,
    last: Arc<Mutex<Instant>>,
}

/// The calendar and contact tasks of every account.
pub struct Pim {
    app: AppHandle,
    wakers: Mutex<Vec<Waker>>,
    problems: Mutex<HashMap<(i64, bool), PimProblem>>,
}

impl Pim {
    pub fn new(app: AppHandle) -> Arc<Self> {
        Arc::new(Self {
            app,
            wakers: Mutex::default(),
            problems: Mutex::default(),
        })
    }

    /// Starts the tasks of an account. They end when aborted.
    pub fn start(self: &Arc<Self>, sources: Sources) -> Vec<tauri::async_runtime::JoinHandle<()>> {
        let mut tasks = Vec::new();
        if let Some(sync) = sources.calendar {
            let (me, wake) = (Arc::clone(self), self.waker(sync.account, Kind::Calendar));
            tasks.push(tauri::async_runtime::spawn(async move {
                me.run(sync.account, Kind::Calendar, wake, || sync.run())
                    .await;
            }));
        }
        if let Some(sync) = sources.contacts {
            let sync = Arc::new(sync);
            let (me, wake) = (Arc::clone(self), self.waker(sync.account, Kind::Contacts));
            let photos = sync.clone();
            let app = Arc::clone(self);
            tasks.push(tauri::async_runtime::spawn(async move {
                me.run(sync.account, Kind::Contacts, wake, || sync.run())
                    .await;
            }));
            tasks.push(tauri::async_runtime::spawn(async move {
                app.watch_own_photo(&photos).await;
            }));
        }
        tasks
    }

    pub fn stop(&self, account: i64) {
        if let Ok(mut w) = self.wakers.lock() {
            w.retain(|w| w.account != account);
        }
        if let Ok(mut p) = self.problems.lock() {
            p.retain(|(a, _), _| *a != account);
        }
    }

    fn waker(&self, account: i64, kind: Kind) -> (Arc<Notify>, Arc<Mutex<Instant>>) {
        let now = Arc::new(Notify::new());
        let last = Arc::new(Mutex::new(Instant::now()));
        if let Ok(mut w) = self.wakers.lock() {
            w.push(Waker {
                account,
                kind,
                now: now.clone(),
                last: last.clone(),
            });
        }
        (now, last)
    }

    /// Looks at once: something to send, or the user asked.
    pub fn wake(&self, account: Option<i64>, kind: Option<Kind>) {
        self.wake_if(|w| {
            account.is_none_or(|a| a == w.account) && kind.is_none_or(|k| k == w.kind)
        });
    }

    /// The window came back to the front.
    pub fn focus(&self) {
        self.wake_if(|w| {
            w.kind == Kind::Calendar && w.last.lock().is_ok_and(|l| l.elapsed() > FOCUS_PAUSE)
        });
    }

    fn wake_if(&self, which: impl Fn(&Waker) -> bool) {
        if let Ok(wakers) = self.wakers.lock() {
            for w in wakers.iter().filter(|w| which(w)) {
                w.now.notify_one();
            }
        }
    }

    pub fn status(&self) -> Vec<PimStatus> {
        let mut out: Vec<PimStatus> = Vec::new();
        let Ok(problems) = self.problems.lock().map(|p| p.clone()) else {
            return out;
        };
        let Ok(wakers) = self.wakers.lock() else {
            return out;
        };
        for w in wakers.iter() {
            let i = out
                .iter()
                .position(|s| s.account_id == w.account)
                .unwrap_or_else(|| {
                    out.push(PimStatus {
                        account_id: w.account,
                        has_calendars: false,
                        has_contacts: false,
                        calendars: None,
                        contacts: None,
                    });
                    out.len() - 1
                });
            let found = problems
                .get(&(w.account, w.kind == Kind::Calendar))
                .copied();
            if w.kind == Kind::Calendar {
                out[i].has_calendars = true;
                out[i].calendars = found;
            } else {
                out[i].has_contacts = true;
                out[i].contacts = found;
            }
        }
        out
    }

    /// Tells the frontend to read calendars or contacts again.
    pub fn changed(&self, account: i64, kind: Kind) {
        let name = match kind {
            Kind::Calendar => "calendar-changed",
            Kind::Contacts => "contacts-changed",
        };
        let _ = self.app.emit(
            name,
            AccountEvent {
                account_id: account,
            },
        );
    }

    fn note(&self, account: i64, kind: Kind, found: Option<PimProblem>) {
        let key = (account, kind == Kind::Calendar);
        let Ok(mut map) = self.problems.lock() else {
            return;
        };
        let before = match found {
            Some(p) => map.insert(key, p),
            None => map.remove(&key),
        };
        drop(map);
        if before != found {
            let _ = self.app.emit(
                "pim-status",
                AccountEvent {
                    account_id: account,
                },
            );
        }
    }

    async fn run<F: Future<Output = Result<Round, PimError>>>(
        &self,
        account: i64,
        kind: Kind,
        (wake, last): (Arc<Notify>, Arc<Mutex<Instant>>),
        round: impl Fn() -> F,
    ) {
        let mut failures: u32 = 0;
        loop {
            let result = round().await;
            if let Ok(mut l) = last.lock() {
                *l = Instant::now();
            }
            let wait = match result {
                Ok(round) => {
                    failures = 0;
                    self.note(account, kind, None);
                    if round.changed {
                        self.changed(account, kind);
                    }
                    for detail in round.refused {
                        let refused = RefusedEvent::about(account, detail);
                        let _ = self.app.emit("change-refused", refused);
                    }
                    match kind {
                        Kind::Contacts => CONTACTS_EVERY,
                        Kind::Calendar if window_active(&self.app) => CALENDAR_ACTIVE,
                        Kind::Calendar => CALENDAR_IDLE,
                    }
                }
                Err(e) => {
                    failures += 1;
                    let found = problem(&e);
                    tracing::warn!(account, ?kind, error = %e, failures, "calendars or contacts not read");
                    // A dropped connection fixes itself: say nothing the first times.
                    if found != PimProblem::Offline || failures > 2 {
                        self.note(account, kind, Some(found));
                    }
                    // Some of it may have been read before the error.
                    self.changed(account, kind);
                    if e.blocks_account() {
                        BLOCKED
                    } else {
                        (Duration::from_secs(5) * 2u32.pow(failures.min(6))).min(MAX_BACKOFF)
                    }
                }
            };
            tokio::select! {
                () = wake.notified() => {}
                () = tokio::time::sleep(wait) => {}
            }
        }
    }

    /// Keeps the picture of the account the same as at the provider.
    async fn watch_own_photo(&self, sync: &ContactSync) {
        let account = sync.account;
        // iCloud's is among the contacts: let them arrive.
        tokio::time::sleep(Duration::from_secs(8)).await;
        loop {
            let known = sync
                .store
                .read(move |c| repo::provider_photo_url(c, account))
                .await
                .ok()
                .flatten();
            let wait = match sync.own_photo(known).await {
                Ok(None) => OWN_PHOTO_EVERY,
                Ok(Some(found)) => {
                    let missing = found.is_none();
                    let saved = sync
                        .store
                        .write(move |tx| {
                            let photo = found.as_ref().map(|(u, p)| (u.as_str(), p.as_slice()));
                            repo::set_provider_photo(tx, account, photo)
                        })
                        .await;
                    if saved.is_ok() && !missing {
                        let _ = self.app.emit(
                            "accounts-changed",
                            AccountEvent {
                                account_id: account,
                            },
                        );
                    }
                    // The contact with it may still have to arrive.
                    if missing { BLOCKED } else { OWN_PHOTO_EVERY }
                }
                Err(e) => {
                    tracing::debug!(account, error = %e, "account picture not read");
                    BLOCKED
                }
            };
            tokio::time::sleep(wait).await;
        }
    }
}
