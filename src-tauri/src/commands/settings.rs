use flymail_core::Settings;
use tauri::State;

use crate::error::CommandResult;
use crate::state::AppState;

#[tauri::command]
#[specta::specta]
pub async fn get_settings(state: State<'_, AppState>) -> CommandResult<Settings> {
    let store = state.store()?.clone();
    Ok(store.read(flymail_store::settings::load).await?)
}

/// Saves the settings and returns them as stored (validated and clamped).
#[tauri::command]
#[specta::specta]
pub async fn save_settings(
    state: State<'_, AppState>,
    settings: Settings,
) -> CommandResult<Settings> {
    let store = state.store()?.clone();
    Ok(store
        .write(move |tx| flymail_store::settings::save(tx, settings))
        .await?)
}
