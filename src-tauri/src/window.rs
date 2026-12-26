//! The main window, and living without it. On a phone there is nothing to do: the system
//! shows and hides the app.

use tauri::AppHandle;

/// Shows the window for the first time, without taking the focus.
#[cfg(desktop)]
pub fn reveal(app: &AppHandle) {
    use tauri::Manager;

    if let Some(window) = app.get_webview_window("main")
        && let Err(e) = window.show()
    {
        tracing::warn!(error = %e, "could not show the main window");
    }
}

#[cfg(mobile)]
pub fn reveal(_app: &AppHandle) {}

#[cfg(desktop)]
pub fn show(app: &AppHandle) {
    use std::sync::atomic::Ordering;
    use tauri::Manager;

    app.state::<crate::state::AppState>()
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
#[cfg(desktop)]
pub fn hide(app: &AppHandle) {
    use std::sync::atomic::Ordering;
    use tauri::Manager;

    app.state::<crate::state::AppState>()
        .hidden
        .store(true, Ordering::Release);
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.hide();
    }
    in_dock(app, false);
}

/// Without a window there is no icon in the Dock either.
#[cfg(desktop)]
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
