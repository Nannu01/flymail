//! The main window, and living without it.

use std::sync::atomic::Ordering;

use tauri::{AppHandle, Manager};

use crate::state::AppState;

pub fn show(app: &AppHandle) {
    app.state::<AppState>()
        .hidden
        .store(false, Ordering::Release);
    in_dock(app, true);
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

/// Leaves only the icon in the tray.
pub fn hide(app: &AppHandle) {
    app.state::<AppState>()
        .hidden
        .store(true, Ordering::Release);
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.hide();
    }
    in_dock(app, false);
}

/// Without a window there is no icon in the Dock either.
pub fn in_dock(app: &AppHandle, visible: bool) {
    #[cfg(target_os = "macos")]
    {
        let policy = if visible {
            tauri::ActivationPolicy::Regular
        } else {
            tauri::ActivationPolicy::Accessory
        };
        let _ = app.set_activation_policy(policy);
    }
    #[cfg(not(target_os = "macos"))]
    let _ = (app, visible);
}
