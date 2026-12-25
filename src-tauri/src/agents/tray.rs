//! The icon in the menu bar (macOS) or in the notification area (Windows): the app is there
//! also without a window, and the agents can be stopped from it.

use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Manager, Wry};

use crate::state::AppState;

const ID: &str = "flymail";

/// Shows or hides the icon.
pub fn show(app: &AppHandle, visible: bool) {
    let handle = app.clone();
    // On macOS only the main thread may touch it.
    let sent = app.run_on_main_thread(move || {
        if let Some(tray) = handle.tray_by_id(ID) {
            let _ = tray.set_visible(visible);
        } else if visible && let Err(e) = build(&handle) {
            tracing::error!(error = %e, "cannot show the tray icon");
        }
    });
    if let Err(e) = sent {
        tracing::error!(error = %e, "cannot show the tray icon");
    }
}

fn build(app: &AppHandle<Wry>) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, "open", "Apri Flymail", true, None::<&str>)?;
    let stop = MenuItem::with_id(
        app,
        "stop",
        "Interrompi tutti gli agenti",
        true,
        None::<&str>,
    )?;
    let quit = MenuItem::with_id(app, "quit", "Esci da Flymail", true, None::<&str>)?;
    let line = PredefinedMenuItem::separator(app)?;
    let last = PredefinedMenuItem::separator(app)?;
    let menu = Menu::with_items(app, &[&open, &line, &stop, &last, &quit])?;
    let builder = TrayIconBuilder::with_id(ID)
        .tooltip("Flymail")
        .menu(&menu)
        // On Windows a click opens the window, and the right button the menu.
        .show_menu_on_left_click(cfg!(target_os = "macos"))
        .on_menu_event(|app, event| match event.id().as_ref() {
            "open" => crate::window::show(app),
            "stop" => stop_all(app),
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let tauri::tray::TrayIconEvent::Click {
                button: tauri::tray::MouseButton::Left,
                button_state: tauri::tray::MouseButtonState::Up,
                ..
            } = event
                && !cfg!(target_os = "macos")
            {
                crate::window::show(tray.app_handle());
            }
        });
    let builder = if cfg!(target_os = "macos") {
        // In black: macOS gives it the color of the menu bar.
        builder.icon_templated(tauri::include_image!("icons/tray.png"))
    } else if let Some(icon) = app.default_window_icon() {
        builder.icon(icon.clone())
    } else {
        builder
    };
    builder.build(app)?;
    Ok(())
}

fn stop_all(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if let Some(agents) = app.state::<AppState>().agents.get()
            && let Err(e) = agents.stop_all().await
        {
            tracing::error!(error = %e, "cannot stop the agents");
        }
    });
}
