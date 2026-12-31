use flymail_core::Settings;
use tauri::State;

use crate::error::CommandResult;
use crate::state::AppState;

#[tauri::command]
#[specta::specta]
pub async fn get_settings(state: State<'_, AppState>) -> CommandResult<Settings> {
    let store = state.store()?.clone();
    let settings = store.read(flymail_store::settings::load).await?;
    crate::ai::choose(settings.ai);
    Ok(settings)
}

/// Saves the settings and returns them as stored (validated and clamped).
#[tauri::command]
#[specta::specta]
pub async fn save_settings(
    state: State<'_, AppState>,
    settings: Settings,
) -> CommandResult<Settings> {
    let store = state.store()?.clone();
    let (saved, avatars_changed) = store
        .write(move |tx| {
            let before = flymail_store::settings::load(tx)?.privacy.avatars;
            let saved = flymail_store::settings::save(tx, settings)?;
            let changed = saved.privacy.avatars != before;
            if changed {
                // Pictures of a service now off must go, and addresses "without a picture"
                // may have one on a service now on.
                flymail_store::mail::clear_avatars(tx)?;
            }
            Ok((saved, changed))
        })
        .await?;
    crate::logs::detailed(saved.general.detailed_logs);
    crate::ai::choose(saved.ai);
    crate::ai::finder::wake();
    if let Some(agents) = state.agents.get() {
        agents.apply().await;
    }
    if avatars_changed {
        state.avatars.forget_failures();
    }
    Ok(saved)
}
