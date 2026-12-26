//! Settings → Dispositivi: the user's devices and what they share.

use std::sync::Arc;

use flymail_core::mail::Services;
use flymail_core::server::ServerConfig;
use flymail_store::devices as records;
use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::State;

use super::mail::Id;
use crate::devices::{DeviceProblem, DeviceSync};
use crate::error::{CommandError, CommandResult, ErrorKind};
use crate::state::AppState;

const MAX_NAME: usize = 60;

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct OtherDevice {
    pub id: String,
    pub name: String,
    /// `macos`, `windows` or `android`.
    pub platform: String,
    /// When it last shared something (milliseconds).
    #[specta(type = specta_typescript::Number)]
    pub at: i64,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct DeviceStatus {
    /// The account that holds the shared data; `null` when the sync is off.
    pub account: Option<Id>,
    /// Name of this device.
    pub name: String,
    pub others: Vec<OtherDevice>,
    #[specta(type = Option<specta_typescript::Number>)]
    pub last: Option<i64>,
    pub problem: Option<DeviceProblem>,
    /// More about the problem, in words.
    pub detail: Option<String>,
}

/// An account another device has and this one does not.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct AccountElsewhere {
    pub key: String,
    /// `gmail`, `icloud` or `imap`.
    pub provider: String,
    pub email: String,
    pub display_name: String,
    pub label: String,
    pub color: String,
    pub services: Services,
    pub imap: Option<ServerConfig>,
    pub smtp: Option<ServerConfig>,
}

pub(super) fn sync(state: &AppState) -> CommandResult<&Arc<DeviceSync>> {
    state
        .devices
        .get()
        .ok_or_else(|| CommandError::new(ErrorKind::DatabaseUnavailable, "not started"))
}

#[tauri::command]
#[specta::specta]
pub async fn device_status(state: State<'_, AppState>) -> CommandResult<DeviceStatus> {
    let o = sync(&state)?.overview().await?;
    let (problem, detail) = o.problem.map_or((None, None), |(p, d)| (Some(p), Some(d)));
    Ok(DeviceStatus {
        account: o.account.map(Id),
        name: o.name,
        others: o
            .peers
            .into_iter()
            .map(|p| OtherDevice {
                id: p.id,
                name: p.name,
                platform: p.platform,
                at: p.at,
            })
            .collect(),
        last: o.last,
        problem,
        detail,
    })
}

/// Whether other devices already share their data through this account.
#[tauri::command]
#[specta::specta]
pub async fn devices_in_account(state: State<'_, AppState>, account: Id) -> CommandResult<bool> {
    sync(&state)?.in_use(account.0).await
}

/// Turns the sync on, with this as the first device.
#[tauri::command]
#[specta::specta]
pub async fn start_device_sync(state: State<'_, AppState>, account: Id) -> CommandResult<()> {
    sync(&state)?.start(account.0).await
}

/// Joins the other devices with their code.
#[tauri::command]
#[specta::specta]
pub async fn join_device_sync(state: State<'_, AppState>, code: String) -> CommandResult<()> {
    sync(&state)?.join(&code).await
}

#[tauri::command]
#[specta::specta]
pub async fn stop_device_sync(state: State<'_, AppState>, everything: bool) -> CommandResult<()> {
    sync(&state)?.stop(everything).await
}

#[tauri::command]
#[specta::specta]
pub async fn sync_devices_now(state: State<'_, AppState>) -> CommandResult<()> {
    sync(&state)?.now().await
}

/// The code to write on another device: shown only when the user asks for it.
#[tauri::command]
#[specta::specta]
pub async fn device_code(state: State<'_, AppState>) -> CommandResult<String> {
    Ok(sync(&state)?.key().await?.code().to_string())
}

/// Makes a new code: the other devices stay out until they get it.
#[tauri::command]
#[specta::specta]
pub async fn renew_device_code(state: State<'_, AppState>) -> CommandResult<()> {
    sync(&state)?.renew().await
}

#[tauri::command]
#[specta::specta]
pub async fn rename_device(state: State<'_, AppState>, name: String) -> CommandResult<()> {
    let name = name.trim().to_owned();
    if name.is_empty() || name.chars().count() > MAX_NAME {
        return Err(CommandError::new(
            ErrorKind::Invalid,
            "Il nome non può essere vuoto o troppo lungo",
        ));
    }
    sync(&state)?.rename(name).await
}

/// Forgets a device no longer in use. What it shared stays.
#[tauri::command]
#[specta::specta]
pub async fn dismiss_device(state: State<'_, AppState>, id: String) -> CommandResult<()> {
    sync(&state)?.dismiss(&id).await
}

#[tauri::command]
#[specta::specta]
pub async fn accounts_elsewhere(
    state: State<'_, AppState>,
) -> CommandResult<Vec<AccountElsewhere>> {
    let found = state.store()?.read(records::elsewhere).await?;
    Ok(found
        .into_iter()
        .map(|e| {
            let (imap, smtp) = e
                .servers
                .map_or((None, None), |s| (Some(s.imap), Some(s.smtp)));
            AccountElsewhere {
                key: e.key,
                provider: e.provider,
                email: e.email,
                display_name: e.look.name,
                label: e.look.label,
                color: e.look.color,
                services: e.look.services,
                imap,
                smtp,
            }
        })
        .collect())
}

/// Stops proposing an account on this device.
#[tauri::command]
#[specta::specta]
pub async fn hide_account_elsewhere(state: State<'_, AppState>, key: String) -> CommandResult<()> {
    state
        .store()?
        .write(move |tx| records::hide(tx, &key))
        .await?;
    Ok(())
}
