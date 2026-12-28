//! What only a phone does: the app comes and goes, other apps send it things, the system
//! shows files and notifications (`docs/ANDROID.md`). Kotlin is on the other side of
//! `flymail_android`.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{LazyLock, Mutex, PoisonError};
use std::time::Duration;

use flymail_android::call;
use flymail_store::Store;
use serde::{Deserialize, Serialize};
use serde_json::json;
use tauri::{AppHandle, Manager};
use tokio::sync::oneshot;

use crate::avatars::AvatarService;
use crate::background::{self, Round};
use crate::navigation;
use crate::notify::{Notice, Target};
use crate::state::AppState;

flymail_android::entry_points!(crate::phone::handle);

/// The app with its page, while there is one: without it only `background` works.
static APP: Mutex<Option<AppHandle>> = Mutex::new(None);
static IN_FRONT: AtomicBool = AtomicBool::new(false);
/// How long a notification waits for the picture of who wrote.
const PICTURE_WAIT: Duration = Duration::from_secs(4);
/// Who waits for the code in front of the camera.
static SCAN: Mutex<Option<oneshot::Sender<Option<String>>>> = Mutex::new(None);

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What was asked before the app had started.
static OPENED: Mutex<Vec<Opened>> = Mutex::new(Vec::new());

pub fn started(app: &AppHandle) {
    *lock(&APP) = Some(app.clone());
    let waiting = std::mem::take(&mut *lock(&OPENED));
    for what in waiting {
        open(what);
    }
}

pub fn ended() {
    *lock(&APP) = None;
}

pub fn live() -> Option<AppHandle> {
    lock(&APP).clone()
}

pub fn in_front() -> bool {
    IN_FRONT.load(Ordering::Acquire)
}

/// Something another app, or a notification, asked Flymail to open.
#[derive(Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
enum Opened {
    Mailto { url: String },
    Notification { target: Target },
    Share(Shared),
}

/// Text and files sent by another app: they become a new message.
#[derive(Debug, Default, Serialize, Deserialize)]
struct Shared {
    #[serde(default)]
    subject: String,
    #[serde(default)]
    text: String,
    #[serde(default)]
    files: Vec<SharedFile>,
}

#[derive(Debug, Serialize, Deserialize)]
struct SharedFile {
    /// A copy among the temporary files.
    path: PathBuf,
    name: String,
    mime: String,
}

#[derive(Deserialize)]
struct Act {
    thread: i64,
    action: String,
}

/// Answers `Native.call`. May block: Kotlin never calls it from the main thread for the slow
/// ones (`pass`, `leave`, `alerts`, `act`).
pub fn handle(name: &str, input: &str) -> String {
    match name {
        "front" => {
            let now = input == "true";
            IN_FRONT.store(now, Ordering::Release);
            if now {
                woken();
            }
        }
        "open" => match serde_json::from_str(input) {
            Ok(opened) => open(opened),
            Err(e) => tracing::warn!(error = %e, "asked to open something unknown"),
        },
        "scanned" => {
            if let Some(waiting) = lock(&SCAN).take() {
                let _ = waiting.send(Some(input.to_owned()).filter(|c| !c.is_empty()));
            }
        }
        "pass" => tauri::async_runtime::block_on(match input {
            "history" => background::pass(Round::History),
            "look" => background::pass(Round::Look),
            _ => background::pass(Round::News),
        }),
        "leave" => tauri::async_runtime::block_on(background::leave()),
        "alerts" => tauri::async_runtime::block_on(background::alerts()),
        "act" => {
            if let Ok(a) = serde_json::from_str::<Act>(input) {
                tauri::async_runtime::block_on(background::act(a.thread, &a.action));
            }
        }
        other => tracing::warn!(name = other, "unknown request from Android"),
    }
    String::new()
}

/// The user is back: look for news at once.
fn woken() {
    let Some(app) = live() else {
        return;
    };
    let Some(state) = app.try_state::<AppState>() else {
        return;
    };
    if let Some(mail) = state.mail.get() {
        mail.wake(None);
        mail.flush();
        mail.pim().focus();
    }
    if let Some(devices) = state.devices.get() {
        devices.wake();
    }
}

fn open(what: Opened) {
    let Some(app) = live() else {
        lock(&OPENED).push(what);
        return;
    };
    match what {
        Opened::Mailto { url } => navigation::compose(&app, &url),
        Opened::Notification { target } => navigation::tell(&app, "open-target", &target),
        Opened::Share(shared) => navigation::tell(&app, "compose-shared", &shared),
    }
}

/// Where files are put for other apps to read: only this folder is visible to them.
pub fn shared_dir() -> Result<PathBuf, String> {
    let dir = std::env::temp_dir().join("shared");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir)
}

fn told(result: Result<(), flymail_android::HostError>, what: &str) {
    if let Err(e) = result {
        tracing::warn!(error = %e, "{what}");
    }
}

pub fn notify(notice: &Notice) {
    told(call("notify", notice), "cannot show a notification");
}

/// Adds the pictures of who wrote. A slow service does not hold back the news: the initials
/// are always there.
pub async fn with_pictures(store: &Store, mut notices: Vec<Notice>) -> Vec<Notice> {
    use base64::Engine;
    static SERVICE: LazyLock<AvatarService> = LazyLock::new(AvatarService::new);
    let asked = notices.iter_mut().filter_map(|n| n.sender.as_mut());
    let looks = asked.map(|sender| async move {
        let found = tokio::time::timeout(PICTURE_WAIT, SERVICE.get(store, &sender.address)).await;
        if let Ok(Ok(Some(webp))) = found {
            sender.picture = Some(base64::engine::general_purpose::STANDARD.encode(webp));
        }
    });
    futures_util::future::join_all(looks).await;
    notices
}

/// Wakes the app up at a certain moment, even with the phone asleep. `None` for never.
pub fn alarm(at: Option<i64>) {
    told(call("alarm", &json!({ "at": at })), "no alarm");
}

/// Asks Android for a round as soon as there is a network.
pub fn work() {
    told(call("work", &()), "no work in the background");
}

pub fn install(package: &Path) -> Result<(), String> {
    call("install", &json!({ "path": package })).map_err(|e| e.0)
}

/// Shows a file with another app, or sends it to one.
pub fn hand_over(path: &Path, mime: &str, share: bool) -> Result<(), String> {
    call(
        "handOver",
        &json!({ "path": path, "mime": mime, "share": share }),
    )
    .map_err(|e| e.0)
}

/// Copies a file among the user's downloads. Returns its address, for [`view`].
pub fn save(path: &Path, name: &str, mime: &str) -> Result<String, String> {
    call("save", &json!({ "path": path, "name": name, "mime": mime })).map_err(|e| e.0)
}

/// Opens a file saved with [`save`].
pub fn view(address: &str) -> Result<(), String> {
    call("view", &json!({ "uri": address })).map_err(|e| e.0)
}

/// Copies a file the user chose among the temporary ones.
pub fn read(address: &str) -> Result<PathBuf, String> {
    call("read", &json!({ "uri": address })).map_err(|e| e.0)
}

/// Opens the camera on a QR code. `None` if the user gave up.
pub async fn scan() -> Result<Option<String>, String> {
    let (tx, rx) = oneshot::channel();
    *lock(&SCAN) = Some(tx);
    call::<()>("scan", &()).map_err(|e| e.0)?;
    Ok(rx.await.ok().flatten())
}
