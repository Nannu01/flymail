//! Settings → Generale and Avanzate: what concerns the computer, the data folder and taking
//! the settings elsewhere.

use flymail_store::portable::{self, FORMAT, Portable};
use flymail_store::{mail as repo, settings};
use serde::Serialize;
use specta::Type;
use tauri::{AppHandle, Manager, State};
#[cfg(desktop)]
use tauri_plugin_autostart::ManagerExt;
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::OpenerExt;

use crate::agents::compose::safe_html;
use crate::error::{CommandError, CommandResult, ErrorKind};
use crate::state::{self, AppState};

/// Messages indexed in one go: the database is free for others in between.
const INDEX_STEP: u32 = 500;
/// No settings file is this big.
const MAX_FILE: u64 = 20 * 1024 * 1024;

#[derive(Debug, Clone, Copy, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SystemStatus {
    /// Flymail starts with the computer.
    pub autostart: bool,
    /// `mailto:` links open in Flymail; `null` where it cannot be set from here.
    pub mail_app: Option<bool>,
}

#[tauri::command]
#[specta::specta]
pub fn system_status(app: AppHandle) -> SystemStatus {
    #[cfg(desktop)]
    let autostart = app.autolaunch().is_enabled().unwrap_or(false);
    // Android decides when to start the apps.
    #[cfg(mobile)]
    let autostart = {
        let _ = app;
        false
    };
    SystemStatus {
        autostart,
        mail_app: mail_app::is_ours(),
    }
}

#[tauri::command]
#[specta::specta]
#[cfg_attr(mobile, allow(clippy::unnecessary_wraps, unused_variables))]
pub fn set_autostart(app: AppHandle, on: bool) -> CommandResult<()> {
    #[cfg(mobile)]
    return Ok(());
    #[cfg(desktop)]
    enable_autostart(&app, on)
}

#[cfg(desktop)]
fn enable_autostart(app: &AppHandle, on: bool) -> CommandResult<()> {
    let auto = app.autolaunch();
    let done = if on { auto.enable() } else { auto.disable() };
    done.map_err(|e| CommandError::new(ErrorKind::System, e.to_string()))
}

/// Asks the system to open `mailto:` links with Flymail: macOS wants the user to confirm.
#[tauri::command]
#[specta::specta]
pub fn become_mail_app() {
    mail_app::become_it();
}

#[cfg(target_os = "macos")]
mod mail_app {
    use objc2_app_kit::NSWorkspace;
    use objc2_foundation::{NSBundle, NSString, NSURL};

    pub fn is_ours() -> Option<bool> {
        let link = NSURL::URLWithString(&NSString::from_str("mailto:"))?;
        let current = NSWorkspace::sharedWorkspace().URLForApplicationToOpenURL(&link)?;
        let ours = NSBundle::mainBundle().bundleURL();
        Some(current.path() == ours.path())
    }

    pub fn become_it() {
        NSWorkspace::sharedWorkspace()
            .setDefaultApplicationAtURL_toOpenURLsWithScheme_completionHandler(
                &NSBundle::mainBundle().bundleURL(),
                &NSString::from_str("mailto"),
                None,
            );
    }
}

#[cfg(not(target_os = "macos"))]
mod mail_app {
    pub fn is_ours() -> Option<bool> {
        None
    }

    pub fn become_it() {}
}

/// Shows the folder with the database and the logs.
#[tauri::command]
#[specta::specta]
pub fn open_data_folder(app: AppHandle) -> CommandResult<()> {
    let default = app
        .path()
        .app_data_dir()
        .map_err(|e| CommandError::new(ErrorKind::System, e.to_string()))?;
    let dir = state::data_dir(default);
    app.opener()
        .open_path(dir.display().to_string(), None::<&str>)
        .map_err(|e| CommandError::new(ErrorKind::System, e.to_string()))
}

/// Forgets what can be downloaded again: pictures of the senders, attachments just seen.
#[tauri::command]
#[specta::specta]
pub async fn clear_cache(state: State<'_, AppState>) -> CommandResult<()> {
    state.store()?.write(repo::clear_avatars).await?;
    state.avatars.forget_failures();
    if let Ok(mut attachments) = state.attachments.lock() {
        *attachments = state::AttachmentCache::default();
    }
    Ok(())
}

/// Writes the search index again from the messages. Returns how many they are.
#[tauri::command]
#[specta::specta]
pub async fn rebuild_search_index(state: State<'_, AppState>) -> CommandResult<u32> {
    let store = state.store()?.clone();
    let (mut after, mut done) = (0, 0);
    loop {
        let from = after;
        let Some((last, count)) = store
            .write(move |tx| repo::reindex(tx, from, INDEX_STEP))
            .await?
        else {
            tracing::info!(messages = done, "search index written again");
            return Ok(done);
        };
        after = last;
        done += count;
    }
}

/// Saves settings, signatures, templates and rules in a file. False if the user gave up.
#[tauri::command]
#[specta::specta]
pub async fn export_settings(app: AppHandle, state: State<'_, AppState>) -> CommandResult<bool> {
    let data = state.store()?.read(portable::export).await?;
    let text = serde_json::to_vec_pretty(&data)
        .map_err(|e| CommandError::new(ErrorKind::System, e.to_string()))?;
    let name = "Impostazioni Flymail.json";
    Ok(super::mail::keep(&app, name, "application/json", &text)
        .await?
        .is_some())
}

/// What came in from a file, besides the settings.
#[derive(Debug, Clone, Copy, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ImportedSettings {
    pub signatures: u32,
    pub templates: u32,
    pub rules: u32,
}

/// Takes the settings from a file saved by [`export_settings`]. `None` if the user gave up.
#[tauri::command]
#[specta::specta]
pub async fn import_settings(
    app: AppHandle,
    state: State<'_, AppState>,
) -> CommandResult<Option<ImportedSettings>> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.dialog()
        .file()
        .add_filter("Impostazioni di Flymail", &["json"])
        .pick_file(move |path| {
            let _ = tx.send(path);
        });
    let Some(path) = rx.await.ok().flatten() else {
        return Ok(None);
    };
    #[cfg(desktop)]
    let path = path
        .into_path()
        .map_err(|e| CommandError::new(ErrorKind::Invalid, e.to_string()))?;
    // Android gives an address that only Kotlin can read.
    #[cfg(mobile)]
    let path = crate::phone::read(&path.to_string())
        .map_err(|e| CommandError::new(ErrorKind::Invalid, e))?;
    let text = tokio::task::spawn_blocking(move || {
        if std::fs::metadata(&path)?.len() > MAX_FILE {
            return Err(std::io::ErrorKind::FileTooLarge.into());
        }
        std::fs::read(path)
    })
    .await
    .map_err(|e| CommandError::new(ErrorKind::System, e.to_string()))?
    .map_err(|e| CommandError::new(ErrorKind::Invalid, e.to_string()))?;
    let file: Portable = serde_json::from_slice(&text)
        .map_err(|_| CommandError::new(ErrorKind::Invalid, "not a file of Flymail"))?;
    if file.flymail > FORMAT {
        return Err(CommandError::new(
            ErrorKind::Invalid,
            "made by a newer Flymail",
        ));
    }
    let (done, saved) = state
        .store()?
        .write(move |tx| {
            let done = portable::import(tx, &file, safe_html)?;
            Ok((done, settings::load(tx)?))
        })
        .await?;
    crate::logs::detailed(saved.general.detailed_logs);
    Ok(Some(ImportedSettings {
        signatures: done.signatures,
        templates: done.templates,
        rules: done.rules,
    }))
}

/// Shows a notification, to see that the system lets them through.
#[tauri::command]
#[specta::specta]
pub async fn try_notification(state: State<'_, AppState>) -> CommandResult<()> {
    if let Some(notifier) = state.notifier.get() {
        notifier.try_out().await;
    }
    Ok(())
}
