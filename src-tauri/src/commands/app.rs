use std::sync::atomic::Ordering;

use serde::Serialize;
use specta::Type;
use tauri::{AppHandle, Manager, State};

use crate::state::{AppState, DbFailure};

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    pub version: String,
    pub platform: String,
    pub database: DatabaseInfo,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    tag = "status"
)]
pub enum DatabaseInfo {
    Ready {
        cipher_version: String,
        schema_version: i32,
    },
    Failed(DbFailure),
}

#[tauri::command]
#[specta::specta]
pub fn app_info(app: AppHandle, state: State<'_, AppState>) -> AppInfo {
    let database = match &state.db {
        Ok(store) => DatabaseInfo::Ready {
            cipher_version: store.info().cipher_version,
            schema_version: i32::try_from(flymail_store::LATEST_VERSION).unwrap_or(i32::MAX),
        },
        Err(failure) => DatabaseInfo::Failed(failure.clone()),
    };
    AppInfo {
        version: app.package_info().version.to_string(),
        platform: std::env::consts::OS.to_owned(),
        database,
    }
}

/// Called by the frontend once the first screen is painted: shows the window (it starts
/// hidden to avoid a white flash) and ends the run in `--smoke-test` mode.
///
/// `eval_blocked` is the frontend's own check that the CSP refuses dynamic code. A WebView
/// that allows `eval` is a security regression: it is logged, and it fails the smoke test.
#[tauri::command]
#[specta::specta]
pub fn frontend_ready(app: AppHandle, state: State<'_, AppState>, eval_blocked: bool) {
    state.frontend_ready.store(true, Ordering::Release);
    tracing::info!(eval_blocked, "frontend ready");
    if !eval_blocked {
        tracing::error!("the content security policy does not block eval");
    }
    if !state.hidden.load(Ordering::Acquire)
        && let Some(window) = app.get_webview_window("main")
        && let Err(e) = window.show()
    {
        tracing::warn!(error = %e, "could not show the main window");
    }
    if let Some(url) = state.mailto.lock().ok().and_then(|mut m| m.take()) {
        crate::navigation::compose(&app, &url);
    }
    if state.smoke_test {
        let ok = state.db.is_ok() && eval_blocked;
        tracing::info!(
            database_ok = state.db.is_ok(),
            eval_blocked,
            "smoke test: frontend ready"
        );
        app.exit(i32::from(!ok));
    }
}
