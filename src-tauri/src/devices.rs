//! Keeps the user's devices alike: settings, signatures, templates, reminders, rules and the
//! look of the accounts (`docs/ARCHITECTURE.md` §4.9). The exchange itself is in
//! `flymail_mail::devices`; here is when it happens, and what the interface knows about it.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use flymail_core::mail::Services;
use flymail_core::{SecretError, SecretKey, SecretStore};
use flymail_mail::Provider;
use flymail_mail::devices::{self as shared, DeviceError, Devices, JOINING, Key, Peer};
use flymail_mail::sync::SyncError;
use flymail_store::mail as repo;
use flymail_store::{Store, StoreError, devices as records};
use serde::Serialize;
use specta::Type;
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::Notify;
use tokio::time::Instant;

use crate::agents::compose::safe_html;
use crate::error::{CommandError, CommandResult, ErrorKind, explain};
use crate::state::{self, AppState};
use crate::sync::{AccountEvent, window_active};

/// How often to look for changes made here: the comparison takes a few milliseconds.
const HERE: Duration = Duration::from_secs(5);
const HERE_IDLE: Duration = Duration::from_secs(60);
/// How often to look at the folder, with the window in use and without.
const THERE: Duration = Duration::from_secs(60);
const THERE_IDLE: Duration = Duration::from_secs(300);
/// A round that takes longer is not going to end.
const PATIENCE: Duration = Duration::from_secs(300);
/// How long closing the app may wait.
const CLOSE_WAIT: Duration = Duration::from_secs(5);
/// Failures in a row before the user hears about it.
const QUIET_FAILURES: u32 = 3;

const ACCOUNT: &str = "account";
const DEVICE: &str = "device";
const NAME: &str = "name";

/// Why the devices are not talking.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum DeviceProblem {
    /// A new code was made on another device: it is needed here too.
    CodeChanged,
    /// The account that holds the folder is not connected.
    AccountUnavailable,
    /// The key is no longer in the keychain.
    KeyMissing,
    Failed,
}

/// What the interface shows.
#[derive(Debug, Clone, Default)]
struct Status {
    peers: Vec<Peer>,
    last: Option<i64>,
    problem: Option<(DeviceProblem, String)>,
}

/// Where the folder is, for this device.
#[derive(Debug, Clone)]
struct Place {
    account: i64,
    me: Peer,
}

/// What it takes to talk to the other devices through the folder (`ai::relay`).
#[derive(Clone)]
pub struct Ends {
    pub provider: Provider,
    pub key: Key,
    pub email: String,
    /// Id of this device.
    #[cfg_attr(mobile, allow(dead_code, reason = "a computer listens"))]
    pub me: String,
    /// Changes when the code, or the account, does.
    turn: u64,
}

impl Ends {
    pub fn same(&self, other: &Self) -> bool {
        self.turn == other.turn && self.provider.account() == other.provider.account()
    }
}

pub struct DeviceSync {
    app: AppHandle,
    store: Store,
    /// The work in progress; `None` until the first round, or after a change.
    side: tokio::sync::Mutex<Option<(i64, Devices)>>,
    status: Mutex<Status>,
    wake: Notify,
    /// Look at the folder now.
    look: AtomicBool,
    /// How many times the code or the account changed.
    turns: AtomicU64,
    /// The keychain is slow: asked once a turn.
    ends: tokio::sync::Mutex<Option<Ends>>,
}

impl std::fmt::Debug for DeviceSync {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DeviceSync").finish_non_exhaustive()
    }
}

/// A state of the sync, as the interface sees it.
#[derive(Debug, Clone)]
pub struct Overview {
    pub account: Option<i64>,
    pub name: String,
    pub peers: Vec<Peer>,
    pub last: Option<i64>,
    pub problem: Option<(DeviceProblem, String)>,
}

fn load_key() -> Result<Option<Key>, SecretError> {
    match state::keychain().get(&SecretKey::devices()) {
        Ok(bytes) => Ok(Key::from_bytes(&zeroize::Zeroizing::new(bytes))),
        Err(SecretError::NotFound) => Ok(None),
        Err(e) => Err(e),
    }
}

async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> Result<T, SecretError> + Send + 'static,
) -> CommandResult<T> {
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|e| CommandError::new(ErrorKind::Keychain, e.to_string()))?
        .map_err(Into::into)
}

async fn save_key(key: &Key) -> CommandResult<()> {
    let bytes = key.to_bytes();
    blocking(move || state::keychain().set(&SecretKey::devices(), &bytes)).await
}

/// The name of this computer or phone, as its owner knows it.
fn device_name() -> String {
    let given = {
        #[cfg(target_os = "macos")]
        {
            std::process::Command::new("/usr/sbin/scutil")
                .args(["--get", "ComputerName"])
                .output()
                .ok()
                .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
        }
        #[cfg(target_os = "android")]
        {
            flymail_android::call::<String>("device.name", &()).ok()
        }
        #[cfg(not(any(target_os = "macos", target_os = "android")))]
        {
            std::env::var("COMPUTERNAME").ok()
        }
    };
    given.filter(|n| !n.is_empty()).unwrap_or_else(|| {
        match std::env::consts::OS {
            "macos" => "Mac",
            "windows" => "PC Windows",
            "android" => "Telefono Android",
            _ => "Computer",
        }
        .to_owned()
    })
}

async fn place(store: &Store) -> Result<Option<Place>, StoreError> {
    store
        .read(|c| {
            let (Some(account), Some(id)) = (
                records::state(c, ACCOUNT)?.and_then(|a| a.parse().ok()),
                records::state(c, DEVICE)?,
            ) else {
                return Ok(None);
            };
            Ok(Some(Place {
                account,
                me: Peer {
                    id,
                    name: records::state(c, NAME)?.unwrap_or_default(),
                    platform: std::env::consts::OS.to_owned(),
                    at: 0,
                },
            }))
        })
        .await
}

/// `None` if the account or the key are missing.
async fn open(store: &Store, place: &Place) -> CommandResult<Option<Devices>> {
    let account = place.account;
    let row = store.read(move |c| repo::get_account(c, account)).await?;
    let (Some(row), Some(key)) = (row, blocking(load_key).await?) else {
        return Ok(None);
    };
    Ok(Some(Devices::new(
        store.clone(),
        key,
        place.me.clone(),
        row.email,
        safe_html,
    )))
}

/// One exchange without the app: what comes is in the database for when it opens.
#[cfg(mobile)]
pub async fn once(store: &Store, provider: &Provider) -> CommandResult<()> {
    let Some(place) = place(store).await? else {
        return Ok(());
    };
    if place.account != provider.account() {
        return Ok(());
    }
    if let Some(mut devices) = open(store, &place).await? {
        devices.round(provider).await.map_err(as_command)?;
    }
    Ok(())
}

fn random_id() -> String {
    flymail_mail::compose::random_id()
}

impl DeviceSync {
    pub fn new(app: AppHandle, store: Store) -> Arc<Self> {
        Arc::new(Self {
            app,
            store,
            side: tokio::sync::Mutex::default(),
            status: Mutex::default(),
            wake: Notify::new(),
            look: AtomicBool::new(true),
            turns: AtomicU64::new(0),
            ends: tokio::sync::Mutex::default(),
        })
    }

    /// Something may be new in the folder.
    pub fn wake(&self) {
        self.look.store(true, Ordering::Release);
        self.wake.notify_one();
    }

    /// The account said that another device wrote.
    pub fn heard(self: &Arc<Self>, account: i64) {
        let me = Arc::clone(self);
        tauri::async_runtime::spawn(async move {
            if let Ok(Some(place)) = me.place().await
                && place.account == account
            {
                me.wake();
            }
        });
    }

    async fn place(&self) -> Result<Option<Place>, StoreError> {
        place(&self.store).await
    }

    /// `None` if the sync is off or the account cannot be reached.
    pub async fn ends(&self) -> CommandResult<Option<Ends>> {
        let turn = self.turns.load(Ordering::Acquire);
        let mut held = self.ends.lock().await;
        if held.as_ref().is_none_or(|e| e.turn != turn) {
            *held = None;
            let Some(place) = self.place().await? else {
                return Ok(None);
            };
            let account = place.account;
            let row = self.store.read(move |c| repo::get_account(c, account));
            let (Some(row), Some(key), Some(provider)) = (
                row.await?,
                blocking(load_key).await?,
                self.provider(account),
            ) else {
                return Ok(None);
            };
            *held = Some(Ends {
                provider: provider.interactive(),
                key,
                email: row.email,
                me: place.me.id,
                turn,
            });
        }
        let Some(ends) = held.as_mut() else {
            return Ok(None);
        };
        // The account may have been restarted, or be gone.
        let Some(provider) = self.provider(ends.provider.account()) else {
            return Ok(None);
        };
        ends.provider = provider.interactive();
        Ok(Some(ends.clone()))
    }

    pub async fn overview(&self) -> CommandResult<Overview> {
        let place = self.place().await?;
        let status = self.status.lock().map(|s| s.clone()).unwrap_or_default();
        Ok(Overview {
            account: place.as_ref().map(|p| p.account),
            name: place.map_or_else(device_name, |p| p.me.name),
            peers: status.peers,
            last: status.last,
            problem: status.problem,
        })
    }

    fn told(&self, change: impl FnOnce(&mut Status)) {
        if let Ok(mut s) = self.status.lock() {
            change(&mut s);
        }
        let _ = self.app.emit("devices-changed", ());
    }

    fn provider(&self, account: i64) -> Option<Provider> {
        self.app.state::<AppState>().mail.get()?.provider(account)
    }

    fn reachable(&self, account: i64) -> CommandResult<Provider> {
        self.provider(account).ok_or_else(|| {
            CommandError::new(
                ErrorKind::AccountUnavailable,
                "L'account non è collegato o non ha la posta attiva",
            )
        })
    }

    // -----------------------------------------------------------------------------------------
    // On and off

    /// Whether other devices already keep their data in this account.
    pub async fn in_use(&self, account: i64) -> CommandResult<bool> {
        Ok(shared::in_use(&self.reachable(account)?).await?)
    }

    /// Turns it on with a new code: this device is the first one. What was in the folder goes.
    pub async fn start(&self, account: i64) -> CommandResult<()> {
        self.reachable(account)?;
        self.set_up(account, Key::random(repo::now_ms()), false)
            .await
    }

    /// Joins the other devices with their code, looking for the folder in every account.
    pub async fn join(&self, code: &str) -> CommandResult<()> {
        let key = Key::from_code(code).ok_or_else(|| {
            CommandError::new(ErrorKind::Invalid, "Il codice non è scritto correttamente")
        })?;
        let accounts = self.store.read(repo::list_accounts).await?;
        let mut unreachable = None;
        for a in accounts.iter().filter(|a| a.services.mail) {
            let Some(provider) = self.provider(a.id) else {
                unreachable = Some(a.label.clone());
                continue;
            };
            match shared::find(&provider, &key).await {
                Ok(Some(key)) => return self.set_up(a.id, key, true).await,
                Ok(None) => {}
                Err(e) => {
                    tracing::warn!(account = a.id, error = %e, "cannot look for the devices");
                    unreachable = Some(a.label.clone());
                }
            }
        }
        Err(match unreachable {
            Some(label) => CommandError::new(
                ErrorKind::Network,
                format!("Non ho trovato i tuoi dispositivi, ma «{label}» non risponde: riprova"),
            ),
            None => CommandError::new(
                ErrorKind::NotFound,
                "Nessuno degli account collegati qui contiene i dati di questo codice",
            ),
        })
    }

    async fn set_up(&self, account: i64, key: Key, joining: bool) -> CommandResult<()> {
        let mut side = self.side.lock().await;
        save_key(&key).await?;
        let name = device_name();
        self.store
            .write(move |tx| {
                // The same device comes back as itself.
                let id = records::state(tx, DEVICE)?.unwrap_or_else(random_id);
                let name = records::state(tx, NAME)?.unwrap_or(name);
                records::forget(tx)?;
                records::set_state(tx, ACCOUNT, Some(&account.to_string()))?;
                records::set_state(tx, DEVICE, Some(&id))?;
                records::set_state(tx, NAME, Some(&name))?;
                records::set_state(tx, JOINING, joining.then_some("1"))
            })
            .await?;
        *side = None;
        self.turns.fetch_add(1, Ordering::AcqRel);
        drop(side);
        self.told(|s| *s = Status::default());
        self.now().await
    }

    /// Makes a new code: the other devices stay out until they get it.
    pub async fn renew(&self) -> CommandResult<()> {
        let Some(place) = self.place().await? else {
            return Err(CommandError::new(ErrorKind::Invalid, "sync is off"));
        };
        self.reachable(place.account)?;
        // What the others said so far must not be lost with their messages.
        self.now().await?;
        let mut side = self.side.lock().await;
        save_key(&Key::random(repo::now_ms())).await?;
        *side = None;
        self.turns.fetch_add(1, Ordering::AcqRel);
        drop(side);
        self.now().await
    }

    /// Turns it off on this device; `everything` empties the folder too. What is here stays.
    pub async fn stop(&self, everything: bool) -> CommandResult<()> {
        let place = self.place().await?;
        let mut side = self.side.lock().await;
        if let Some(place) = place
            && let Some(provider) = self.provider(place.account)
            && self.prepare(&mut side, &place).await?
            && let Some((_, devices)) = side.as_mut()
        {
            let left = devices.leave(&provider, everything);
            match tokio::time::timeout(Duration::from_secs(30), left).await {
                Ok(Ok(())) => {}
                // Without the network it can still be turned off here, but not emptied there.
                Ok(Err(e)) if everything => return Err(e.into()),
                Err(_) if everything => {
                    return Err(CommandError::new(ErrorKind::Network, "timeout"));
                }
                _ => tracing::info!("this device could not say goodbye to the others"),
            }
        }
        *side = None;
        self.turns.fetch_add(1, Ordering::AcqRel);
        self.store.write(records::forget).await?;
        blocking(|| match state::keychain().delete(&SecretKey::devices()) {
            Err(SecretError::NotFound) => Ok(()),
            other => other,
        })
        .await?;
        self.told(|s| *s = Status::default());
        Ok(())
    }

    /// The code to write on another device.
    pub async fn key(&self) -> CommandResult<Key> {
        blocking(load_key)
            .await?
            .ok_or_else(|| CommandError::new(ErrorKind::NotFound, "no code"))
    }

    pub async fn rename(&self, name: String) -> CommandResult<()> {
        self.store
            .write(move |tx| records::set_state(tx, NAME, Some(&name)))
            .await?;
        // The others learn it with the next message.
        let mut side = self.side.lock().await;
        *side = None;
        self.turns.fetch_add(1, Ordering::AcqRel);
        drop(side);
        self.store
            .write(|tx| records::set_state(tx, shared::TOLD, Some("-1")))
            .await?;
        self.wake();
        Ok(())
    }

    /// Forgets a device no longer in use.
    pub async fn dismiss(&self, id: &str) -> CommandResult<()> {
        let Some(place) = self.place().await? else {
            return Ok(());
        };
        let provider = self.reachable(place.account)?;
        {
            let mut side = self.side.lock().await;
            self.prepare(&mut side, &place).await?;
            if let Some((_, devices)) = side.as_mut() {
                devices.dismiss(&provider, id).await.map_err(as_command)?;
            }
        }
        self.now().await
    }

    // -----------------------------------------------------------------------------------------
    // Rounds

    /// Gets ready to work. `false` if there is no key.
    async fn prepare(
        &self,
        side: &mut Option<(i64, Devices)>,
        place: &Place,
    ) -> CommandResult<bool> {
        if side.as_ref().is_some_and(|(a, _)| *a == place.account) {
            return Ok(true);
        }
        let Some(devices) = open(&self.store, place).await? else {
            return Ok(false);
        };
        *side = Some((place.account, devices));
        Ok(true)
    }

    /// One round, now. Its problems are also in the status.
    pub async fn now(&self) -> CommandResult<()> {
        let Some(place) = self.place().await? else {
            return Ok(());
        };
        let result = tokio::time::timeout(PATIENCE, self.round(&place))
            .await
            .unwrap_or_else(|_| Err(CommandError::new(ErrorKind::Network, "timeout")));
        if let Err(e) = &result {
            let problem = match e.kind {
                ErrorKind::DevicesCodeChanged => DeviceProblem::CodeChanged,
                ErrorKind::AccountUnavailable => DeviceProblem::AccountUnavailable,
                ErrorKind::NotFound => DeviceProblem::KeyMissing,
                _ => DeviceProblem::Failed,
            };
            self.told(|s| s.problem = Some((problem, e.message.clone())));
        }
        result
    }

    async fn round(&self, place: &Place) -> CommandResult<()> {
        let provider = self.reachable(place.account)?;
        let mut side = self.side.lock().await;
        if !self.prepare(&mut side, place).await? {
            return Err(CommandError::new(ErrorKind::NotFound, "no key"));
        }
        let Some((_, devices)) = side.as_mut() else {
            return Ok(());
        };
        let before = self.services().await?;
        let round = devices.round(&provider).await.map_err(as_command)?;
        drop(side);
        if round.applied.any() {
            self.show(round.applied, &before).await?;
        }
        let changed = self
            .status
            .lock()
            .is_ok_and(|s| s.problem.is_some() || s.last.is_none() || s.peers != round.peers);
        if let Ok(mut s) = self.status.lock() {
            s.peers = round.peers;
            s.last = Some(repo::now_ms());
            s.problem = None;
        }
        if changed || round.applied.any() {
            let _ = self.app.emit("devices-changed", ());
        }
        Ok(())
    }

    async fn services(&self) -> Result<HashMap<i64, Services>, StoreError> {
        self.store
            .read(|c| {
                Ok(repo::list_accounts(c)?
                    .into_iter()
                    .map(|a| (a.id, a.services))
                    .collect())
            })
            .await
    }

    /// Brings in front of the user what came from the other devices.
    async fn show(
        &self,
        applied: records::Applied,
        before: &HashMap<i64, Services>,
    ) -> Result<(), StoreError> {
        if applied.accounts
            && let Some(mail) = self.app.state::<AppState>().mail.get()
        {
            for account in self.store.read(repo::list_accounts).await? {
                if before
                    .get(&account.id)
                    .is_some_and(|s| *s != account.services)
                    && let Err(e) = mail.start(&account).await
                {
                    tracing::warn!(account = account.id, error = %e, "account not restarted");
                }
            }
            let _ = self
                .app
                .emit("accounts-changed", AccountEvent { account_id: 0 });
        }
        // The interface reads it again.
        let _ = self.app.emit("devices-applied", applied);
        Ok(())
    }

    /// Looks at what changes here and there, as long as the app is open.
    pub async fn run(self: Arc<Self>) {
        let mut looked: Option<Instant> = None;
        let mut failures: u32 = 0;
        let mut resume = Instant::now();
        loop {
            let active = window_active(&self.app);
            let idle = if active { HERE } else { HERE_IDLE };
            tokio::select! {
                () = self.wake.notified() => {}
                () = tokio::time::sleep(idle) => {}
            }
            match self.place().await {
                Ok(Some(place)) => {
                    // The mail starts after us: it is not a problem yet.
                    if looked.is_none() && self.provider(place.account).is_none() && failures == 0 {
                        failures = 1;
                        continue;
                    }
                }
                _ => continue,
            }
            let there = if active { THERE } else { THERE_IDLE };
            let asked = self.look.swap(false, Ordering::AcqRel);
            if !asked && Instant::now() < resume {
                continue;
            }
            let due = asked || looked.is_none_or(|at| at.elapsed() >= there);
            if !due && !self.news_here().await {
                continue;
            }
            let problem = self.status.lock().ok().and_then(|s| s.problem.clone());
            match self.now().await {
                Ok(()) => failures = 0,
                Err(e) => {
                    failures += 1;
                    tracing::info!(error = %e.message, failures, "the devices could not talk");
                    // Something that passes by itself is not worth a message at once.
                    if failures < QUIET_FAILURES && e.kind == ErrorKind::Network {
                        self.told(|s| s.problem = problem);
                    }
                    resume = Instant::now() + HERE * 2u32.pow(failures.min(6));
                }
            }
            looked = Some(Instant::now());
        }
    }

    async fn news_here(&self) -> bool {
        let side = self.side.lock().await;
        match side.as_ref() {
            Some((_, devices)) => devices.note().await.unwrap_or_else(|e| {
                tracing::warn!(error = %e, "cannot look at what changed here");
                false
            }),
            None => true,
        }
    }

    /// Before the app closes: tells the others what has just changed.
    pub async fn finish(&self) {
        if self.news_here().await {
            let _ = tokio::time::timeout(CLOSE_WAIT, self.now()).await;
        }
    }
}

fn as_command(e: DeviceError) -> CommandError {
    match e {
        DeviceError::CodeChanged => CommandError::new(
            ErrorKind::DevicesCodeChanged,
            "Il codice è cambiato su un altro dispositivo",
        ),
        DeviceError::Sync(SyncError::Store(e)) => e.into(),
        DeviceError::Sync(e) => {
            let message = explain(&e);
            let kind = CommandError::from(e).kind;
            // `NotFound` means that the key is missing.
            let kind = if kind == ErrorKind::NotFound {
                ErrorKind::Network
            } else {
                kind
            };
            CommandError::new(kind, message)
        }
    }
}
