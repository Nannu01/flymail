//! What the interface asks only on a phone. On a computer these commands say there is none.

use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::State;

use super::mail::{Id, SaveOutcome};
use crate::error::{CommandError, CommandResult, ErrorKind};
use crate::state::AppState;

/// What Android lets Flymail do.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
#[allow(clippy::struct_excessive_bools, reason = "independent facts")]
pub struct PhoneStatus {
    pub notifications: bool,
    /// The system does not put the app to sleep.
    pub unrestricted: bool,
    /// The connection stays open also with the app closed.
    pub always_on: bool,
    /// Minutes between two looks for new mail with the app closed.
    pub every: u32,
    pub notice_style: NoticeStyle,
    /// What the clock, the camera and the gesture bar take from the page: top, right, bottom
    /// and left, in CSS pixels.
    pub insets: [i32; 4],
}

/// Where a notification shows the color of the account.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum NoticeStyle {
    /// A line next to the name of who wrote.
    Line,
    /// A ring around their picture.
    Ring,
}

/// Something only the user can allow, in a window of the system.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum PhoneRequest {
    Notifications,
    /// The page of the system with the sounds and the kinds of notifications.
    NotificationSettings,
    Unrestricted,
    /// Dark or light signs in the bars of the system, over the colors of the page.
    LightPage,
    DarkPage,
}

#[cfg(desktop)]
fn no_phone() -> CommandError {
    CommandError::new(ErrorKind::System, "this is not a phone")
}

#[cfg(mobile)]
fn refused(e: impl ToString) -> CommandError {
    CommandError::new(ErrorKind::System, e.to_string())
}

/// `null` on a computer.
#[tauri::command]
#[specta::specta]
pub async fn phone_status() -> CommandResult<Option<PhoneStatus>> {
    #[cfg(desktop)]
    return Ok(None);
    #[cfg(mobile)]
    flymail_android::call("phone.status", &())
        .map(Some)
        .map_err(refused)
}

/// Asks the user for a permission; the answer is in [`phone_status`] when they come back.
#[tauri::command]
#[specta::specta]
pub async fn ask_phone(what: PhoneRequest) -> CommandResult<()> {
    #[cfg(desktop)]
    {
        let _ = what;
        Err(no_phone())
    }
    #[cfg(mobile)]
    flymail_android::call("phone.ask", &serde_json::json!({ "what": what })).map_err(refused)
}

/// Keeps the connection open also with the app closed, with a fixed notification.
#[tauri::command]
#[specta::specta]
pub async fn set_always_on(on: bool) -> CommandResult<()> {
    #[cfg(desktop)]
    {
        let _ = on;
        Err(no_phone())
    }
    #[cfg(mobile)]
    flymail_android::call("phone.alwaysOn", &serde_json::json!({ "on": on })).map_err(refused)
}

/// How many minutes pass between two looks for new mail with the app closed.
#[tauri::command]
#[specta::specta]
pub async fn set_check_every(minutes: u32) -> CommandResult<()> {
    #[cfg(desktop)]
    {
        let _ = minutes;
        Err(no_phone())
    }
    #[cfg(mobile)]
    flymail_android::call(
        "phone.every",
        &serde_json::json!({ "minutes": minutes.clamp(1, 24 * 60) }),
    )
    .map_err(refused)
}

/// Where the notifications of new mail show the color of the account.
#[tauri::command]
#[specta::specta]
pub async fn set_notice_style(style: NoticeStyle) -> CommandResult<()> {
    #[cfg(desktop)]
    {
        let _ = style;
        Err(no_phone())
    }
    #[cfg(mobile)]
    flymail_android::call("phone.noticeStyle", &serde_json::json!({ "style": style }))
        .map_err(refused)
}

/// Reads a QR code with the camera. `null` if the user gave up.
#[allow(clippy::unused_async, reason = "it waits on a phone")]
pub(super) async fn scan() -> CommandResult<Option<String>> {
    #[cfg(desktop)]
    return Err(no_phone());
    #[cfg(mobile)]
    crate::phone::scan().await.map_err(refused)
}

/// Shows an attachment with another app, or sends it to one (`share`).
#[tauri::command]
#[specta::specta]
pub async fn hand_over_attachment(
    state: State<'_, AppState>,
    id: Id,
    share: bool,
    force: bool,
) -> CommandResult<SaveOutcome> {
    #[cfg(desktop)]
    {
        let _ = (state, id, share, force);
        Err(no_phone())
    }
    #[cfg(mobile)]
    {
        let (att, bytes, name) = super::mail::checked(&state, id, force).await?;
        let bytes = match bytes {
            Ok(b) => b,
            Err(reason) => return Ok(SaveOutcome::Suspicious { reason }),
        };
        let path = crate::phone::shared_dir().map_err(refused)?.join(name);
        super::mail::write_file(&path, &bytes).await?;
        crate::phone::hand_over(&path, &att.mime_type, share).map_err(refused)?;
        Ok(SaveOutcome::Saved {
            path: String::new(),
        })
    }
}

/// Sends a text, such as an address of a message, to another app.
#[tauri::command]
#[specta::specta]
pub async fn share_text(text: String) -> CommandResult<()> {
    #[cfg(desktop)]
    {
        let _ = text;
        Err(no_phone())
    }
    #[cfg(mobile)]
    flymail_android::call("shareText", &serde_json::json!({ "text": text })).map_err(refused)
}

/// Opens a file saved among the downloads, from the `path` of [`SaveOutcome::Saved`].
#[tauri::command]
#[specta::specta]
pub async fn view_saved(path: String) -> CommandResult<()> {
    #[cfg(desktop)]
    {
        let _ = path;
        Err(no_phone())
    }
    #[cfg(mobile)]
    crate::phone::view(&path).map_err(refused)
}

/// Takes a file another app shared, as an attachment of a new message.
#[tauri::command]
#[specta::specta]
pub async fn take_shared_file(
    state: State<'_, AppState>,
    path: String,
    name: String,
    mime: String,
) -> CommandResult<super::compose::DraftFile> {
    #[cfg(desktop)]
    {
        let _ = (state, path, name, mime);
        Err(no_phone())
    }
    #[cfg(mobile)]
    {
        let dir = crate::phone::shared_dir().map_err(refused)?;
        let path = std::path::PathBuf::from(path);
        // The page may only name what Kotlin put there.
        if path.parent() != Some(dir.as_path()) {
            return Err(refused("not a shared file"));
        }
        let bytes = tokio::fs::read(&path).await.map_err(refused)?;
        let _ = tokio::fs::remove_file(&path).await;
        super::compose::keep_file(&state, &name, mime, bytes).await
    }
}
