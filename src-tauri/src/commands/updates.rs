//! Settings → Updates: GitHub token, update check and install (`docs/SECURITY.md` §7).

use flymail_core::{SecretError, SecretKey, SecretStore};
use serde::Serialize;
use specta::Type;
use tauri::ipc::Channel;
use tauri::{AppHandle, State};

use crate::error::{CommandError, CommandResult, ErrorKind};
use crate::state::{self, AppState};
use crate::updates::{GitHub, REPOSITORY, Token, UpdateError, find_update};

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInfo {
    pub current_version: String,
    pub repository: String,
    /// Whether a token is saved. The token itself never leaves the backend.
    pub token_saved: bool,
    /// Expiry reported by GitHub at the last successful call, e.g. `2027-06-01 12:00:00 UTC`.
    pub token_expires: Option<String>,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    tag = "status"
)]
pub enum UpdateCheck {
    UpToDate {
        version: String,
    },
    Available {
        version: String,
        notes: Option<String>,
        published_at: Option<String>,
    },
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    tag = "event"
)]
pub enum InstallProgress {
    Started { total_bytes: Option<u32> },
    Progress { downloaded_bytes: u32 },
    Installing,
}

impl From<UpdateError> for CommandError {
    fn from(e: UpdateError) -> Self {
        let kind = match e {
            UpdateError::NoToken => ErrorKind::UpdateNoToken,
            UpdateError::BadToken => ErrorKind::UpdateBadToken,
            UpdateError::NoAccess => ErrorKind::UpdateNoAccess,
            UpdateError::NoRelease => ErrorKind::UpdateNoRelease,
            UpdateError::Forbidden => ErrorKind::UpdateForbidden,
            UpdateError::Network(_) => ErrorKind::UpdateNetwork,
            UpdateError::Signature(_) => ErrorKind::UpdateSignature,
            UpdateError::MissingAsset(_) | UpdateError::Invalid(_) => ErrorKind::UpdateInvalid,
        };
        tracing::warn!(error = %e, "update error");
        Self::new(kind, e.to_string())
    }
}

fn secret_error(e: &SecretError) -> CommandError {
    tracing::error!(error = %e, "keychain error");
    CommandError::new(ErrorKind::Keychain, e.to_string())
}

/// Reads the saved token (blocking keychain call off the async runtime).
pub(super) async fn saved_token() -> CommandResult<Option<Token>> {
    let read = tokio::task::spawn_blocking(|| state::keychain().get(&SecretKey::updater_token()))
        .await
        .map_err(|e| CommandError::new(ErrorKind::Keychain, e.to_string()))?;
    match read {
        Ok(bytes) => Ok(Some(Token::from_bytes(&bytes)?)),
        Err(SecretError::NotFound) => Ok(None),
        Err(e) => Err(secret_error(&e)),
    }
}

fn info(app: &AppHandle, token_saved: bool, token_expires: Option<String>) -> UpdateInfo {
    UpdateInfo {
        current_version: app.package_info().version.to_string(),
        repository: REPOSITORY.to_owned(),
        token_saved,
        token_expires,
    }
}

#[tauri::command]
#[specta::specta]
pub async fn update_info(app: AppHandle, state: State<'_, AppState>) -> CommandResult<UpdateInfo> {
    let saved = saved_token().await?.is_some();
    let expires = state.updates.lock().await.token_expires.clone();
    Ok(info(&app, saved, expires))
}

/// Checks the token against GitHub, then stores it in the keychain.
#[tauri::command]
#[specta::specta]
pub async fn save_update_token(
    app: AppHandle,
    state: State<'_, AppState>,
    token: String,
) -> CommandResult<UpdateInfo> {
    let token = Token::parse(&token)?;
    let expires = match GitHub::for_app()?.latest_release(&token).await {
        Ok(latest) => latest.token_expires,
        // A valid token for a repository that has no release yet is fine.
        Err(UpdateError::NoRelease) => None,
        Err(e) => return Err(e.into()),
    };
    let to_store = token.clone();
    tokio::task::spawn_blocking(move || {
        state::keychain().set(&SecretKey::updater_token(), to_store.as_bytes())
    })
    .await
    .map_err(|e| CommandError::new(ErrorKind::Keychain, e.to_string()))?
    .map_err(|e| secret_error(&e))?;
    tracing::info!("GitHub token for updates saved");
    state
        .updates
        .lock()
        .await
        .token_expires
        .clone_from(&expires);
    Ok(info(&app, true, expires))
}

#[tauri::command]
#[specta::specta]
pub async fn remove_update_token(
    app: AppHandle,
    state: State<'_, AppState>,
) -> CommandResult<UpdateInfo> {
    let deleted =
        tokio::task::spawn_blocking(|| state::keychain().delete(&SecretKey::updater_token()))
            .await
            .map_err(|e| CommandError::new(ErrorKind::Keychain, e.to_string()))?;
    match deleted {
        Ok(()) | Err(SecretError::NotFound) => {}
        Err(e) => return Err(secret_error(&e)),
    }
    let mut updates = state.updates.lock().await;
    updates.token_expires = None;
    updates.pending = None;
    tracing::info!("GitHub token for updates removed");
    Ok(info(&app, false, None))
}

/// Looks for a newer release; if there is one, keeps it ready for [`install_update`].
#[tauri::command]
#[specta::specta]
pub async fn check_for_update(
    app: AppHandle,
    state: State<'_, AppState>,
) -> CommandResult<UpdateCheck> {
    let token = saved_token().await?.ok_or(UpdateError::NoToken)?;
    let (found, latest) = find_update(&app, &GitHub::for_app()?, &token).await?;

    let mut shared = state.updates.lock().await;
    shared.token_expires.clone_from(&latest.token_expires);
    let Some(update) = found else {
        shared.pending = None;
        return Ok(UpdateCheck::UpToDate {
            version: app.package_info().version.to_string(),
        });
    };
    let check = UpdateCheck::Available {
        version: update.version.clone(),
        notes: latest.release.body.clone().or_else(|| update.body.clone()),
        published_at: latest.release.published_at.clone(),
    };
    shared.pending = Some(update);
    Ok(check)
}

/// Downloads, verifies and installs the update found by [`check_for_update`], then restarts.
#[tauri::command]
#[specta::specta]
pub async fn install_update(
    app: AppHandle,
    state: State<'_, AppState>,
    on_progress: Channel<InstallProgress>,
) -> CommandResult<()> {
    let update = state
        .updates
        .lock()
        .await
        .pending
        .take()
        .ok_or_else(|| CommandError::new(ErrorKind::UpdateInvalid, "no update to install"))?;
    let mut started = false;
    let mut downloaded: u64 = 0;
    let progress = on_progress.clone();
    #[cfg_attr(desktop, allow(unused_mut, reason = "borrowed on a phone"))]
    let mut on_chunk = |chunk: usize, total: Option<u64>| {
        if !started {
            started = true;
            let total_bytes = total.and_then(|t| u32::try_from(t).ok());
            let _ = progress.send(InstallProgress::Started { total_bytes });
        }
        downloaded += chunk as u64;
        let downloaded_bytes = u32::try_from(downloaded).unwrap_or(u32::MAX);
        let _ = progress.send(InstallProgress::Progress { downloaded_bytes });
    };
    #[cfg(desktop)]
    let result = update
        .download_and_install(on_chunk, || {
            let _ = on_progress.send(InstallProgress::Installing);
        })
        .await
        .map_err(UpdateError::from);
    // On a phone the system asks the user, and then replaces the app.
    #[cfg(mobile)]
    let result = {
        let token = saved_token().await?.ok_or(UpdateError::NoToken)?;
        let ready = update.download(&token, &mut on_chunk).await;
        let _ = on_progress.send(InstallProgress::Installing);
        ready.and_then(|path| crate::phone::install(&path).map_err(UpdateError::Invalid))
    };
    #[cfg(mobile)]
    let kept = update.clone();
    if let Err(e) = result {
        // Keep it available for another attempt (e.g. after a network error).
        state.updates.lock().await.pending = Some(update);
        return Err(e.into());
    }
    #[cfg(mobile)]
    {
        let _ = app;
        // The user may have said no: it can be asked again.
        state.updates.lock().await.pending = Some(kept);
        Ok(())
    }
    #[cfg(desktop)]
    {
        tracing::info!("update installed, restarting");
        app.restart()
    }
}
