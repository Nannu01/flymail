//! Flymail desktop app: wires the crates together and exposes commands to the frontend.

#[cfg_attr(
    mobile,
    allow(dead_code, unused_imports, reason = "agents run on a computer")
)]
mod agents;
mod ai;
mod avatars;
#[cfg(mobile)]
mod background;
mod commands;
mod devices;
mod error;
mod logs;
mod navigation;
mod notify;
#[cfg(mobile)]
mod phone;
mod pim;
mod protocols;
mod state;
mod sync;
mod tints;
mod updates;
mod window;

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

#[cfg(desktop)]
use tauri::Emitter;
use tauri::Manager;
use tauri_specta::{Builder, collect_commands};

pub use crate::agents::pdf::{FLAG as PDF_TEXT, child as pdf_text};
use crate::state::AppState;

/// How long the app waits for `frontend_ready` before showing the window regardless.
const REVEAL_FALLBACK: Duration = Duration::from_secs(4);

/// The system started the app, not the user.
const AUTOSTART: &str = "--autostart";

/// How long `--smoke-test` waits for the frontend before failing.
const SMOKE_TEST_TIMEOUT: Duration = Duration::from_secs(60);

/// The command registry; also used by the test that regenerates `src/lib/bindings.ts`.
#[allow(clippy::too_many_lines, reason = "a list")]
pub fn specta_builder() -> Builder<tauri::Wry> {
    Builder::<tauri::Wry>::new().commands(collect_commands![
        commands::app::app_info,
        commands::app::frontend_ready,
        commands::settings::get_settings,
        commands::settings::save_settings,
        commands::updates::update_info,
        commands::updates::save_update_token,
        commands::updates::remove_update_token,
        commands::updates::check_for_update,
        commands::updates::install_update,
        commands::mail::list_accounts,
        commands::mail::list_folders,
        commands::mail::list_threads,
        commands::mail::category_counts,
        commands::mail::get_thread,
        commands::mail::get_message_body,
        commands::mail::show_remote_images,
        commands::mail::sync_status,
        commands::mail::sync_now,
        commands::mail::refresh_mail,
        commands::mail::save_attachment,
        commands::mail::save_all_attachments,
        commands::mail::set_category,
        commands::mail::undo_category,
        commands::mail::list_category_rules,
        commands::mail::delete_category_rule,
        commands::mail::list_lessons,
        commands::mail::forget_lesson,
        commands::mail::forget_spam_lesson,
        commands::mail::search_mail,
        commands::mail::preview_attachment,
        commands::mail::list_images_allowed,
        commands::mail::remove_images_allowed,
        commands::compose::act_on_threads,
        commands::compose::undo_actions,
        commands::compose::snooze_threads,
        commands::compose::unsnooze_threads,
        commands::compose::list_snoozed,
        commands::compose::labels_of_threads,
        commands::compose::create_draft,
        commands::compose::open_draft_message,
        commands::compose::get_draft,
        commands::compose::list_drafts,
        commands::compose::save_draft,
        commands::compose::discard_draft,
        commands::compose::send_draft,
        commands::compose::unsubscribe,
        commands::compose::mark_all_read,
        commands::compose::cancel_send,
        commands::compose::add_draft_file,
        commands::compose::suggest_addresses,
        commands::compose::list_signatures,
        commands::compose::save_signature,
        commands::compose::delete_signature,
        commands::compose::set_account_signatures,
        commands::compose::list_templates,
        commands::compose::save_template,
        commands::compose::delete_template,
        commands::compose::template_used,
        commands::accounts::google_client_info,
        commands::accounts::save_google_client,
        commands::accounts::connect_google,
        commands::accounts::cancel_google_auth,
        commands::accounts::update_account,
        commands::accounts::set_account_photo,
        commands::accounts::set_account_services,
        commands::accounts::order_accounts,
        commands::accounts::remove_account,
        commands::servers::discover_servers,
        commands::servers::connect_mail_server,
        commands::servers::account_servers,
        commands::servers::probe_server,
        commands::servers::accept_server_key,
        commands::calendar::list_calendars,
        commands::calendar::set_calendar,
        commands::calendar::list_events,
        commands::calendar::search_events,
        commands::calendar::get_event,
        commands::calendar::create_event,
        commands::calendar::update_event,
        commands::calendar::delete_event,
        commands::calendar::respond_event,
        commands::calendar::message_invite,
        commands::calendar::respond_invite,
        commands::calendar::add_invite,
        commands::calendar::pim_status,
        commands::calendar::pim_sync_now,
        commands::calendar::dav_servers,
        commands::calendar::save_dav_servers,
        commands::contacts::list_address_books,
        commands::contacts::list_contacts,
        commands::contacts::save_contact,
        commands::contacts::delete_contact,
        commands::agents::agent_server,
        commands::agents::list_agent_profiles,
        commands::agents::create_agent_profile,
        commands::agents::save_agent_profile,
        commands::agents::rotate_agent_token,
        commands::agents::revoke_agent_profile,
        commands::agents::set_agent_suspended,
        commands::agents::stop_agents,
        commands::agents::list_approvals,
        commands::agents::decide_approval,
        commands::agents::agent_activity,
        commands::agents::undo_agent_call,
        commands::agents::agent_clients,
        commands::agents::link_agent_client,
        commands::agents::restart_claude_desktop,
        commands::agents::check_agent_client,
        commands::advanced::system_status,
        commands::advanced::set_autostart,
        commands::advanced::become_mail_app,
        commands::advanced::open_data_folder,
        commands::advanced::clear_cache,
        commands::advanced::rebuild_search_index,
        commands::advanced::export_settings,
        commands::advanced::import_settings,
        commands::advanced::try_notification,
        commands::ai::ai_status,
        commands::ai::prepare_ai,
        commands::ai::summarize_message,
        commands::ai::write_with_ai,
        commands::ai::check_ai,
        commands::ai::translate_message,
        commands::ai::quick_replies,
        commands::ai::message_events,
        commands::ai::find_events,
        commands::ai::add_found_event,
        commands::ai::mark_found_event,
        commands::ai::change_found_kind,
        commands::ai::found_kinds,
        commands::ai::search_with_ai,
        commands::ai::phone_models,
        commands::ai::ai_progress,
        commands::ai::ai_computers,
        commands::ai::found_event_fields,
        commands::ai::day_brief,
        commands::ai::ask_assistant,
        commands::ai::start_assistant,
        commands::ai::stop_assistant,
        commands::phone::phone_status,
        commands::phone::ask_phone,
        commands::phone::set_always_on,
        commands::phone::set_check_every,
        commands::phone::set_notice_style,
        commands::phone::share_text,
        commands::phone::hand_over_attachment,
        commands::phone::view_saved,
        commands::phone::take_shared_file,
        commands::pairing::pairing_code,
        commands::pairing::scan_pairing,
        commands::pairing::finish_pairing,
        commands::devices::device_status,
        commands::devices::devices_in_account,
        commands::devices::start_device_sync,
        commands::devices::join_device_sync,
        commands::devices::stop_device_sync,
        commands::devices::sync_devices_now,
        commands::devices::device_code,
        commands::devices::renew_device_code,
        commands::devices::rename_device,
        commands::devices::dismiss_device,
        commands::devices::accounts_elsewhere,
        commands::devices::hide_account_elsewhere,
    ])
}

/// Path of the generated TypeScript bindings, relative to `src-tauri/`.
pub const BINDINGS_PATH: &str = "../src/lib/bindings.ts";

pub fn export_bindings(builder: &Builder<tauri::Wry>) -> Result<(), String> {
    builder
        .export(
            specta_typescript::Typescript::default()
                .header("// Generated by tauri-specta from the Rust commands. Do not edit.\n/* eslint-disable */"),
            BINDINGS_PATH,
        )
        .map_err(|e| e.to_string())
}

/// Tells the frontend when the fingers touch and leave the trackpad: swipes need it.
#[cfg(desktop)]
fn watch_trackpad(app: tauri::AppHandle) {
    flymail_trackpad::watch(move |fingers| {
        let name = match fingers {
            flymail_trackpad::Fingers::Down => "down",
            flymail_trackpad::Fingers::Up => "up",
            flymail_trackpad::Fingers::Cancelled => "cancelled",
        };
        let _ = app.emit("trackpad", name);
    });
}

/// If the frontend breaks before signalling, still show the window: an app that starts
/// invisible looks like an app that does not start.
fn show_anyway(app: tauri::AppHandle) {
    std::thread::spawn(move || {
        std::thread::sleep(REVEAL_FALLBACK);
        let state = app.state::<AppState>();
        let ready = state.frontend_ready.load(Ordering::Acquire);
        if !ready && !state.hidden.load(Ordering::Acquire) {
            tracing::warn!("frontend not ready in time: showing the window anyway");
            window::reveal(&app);
        }
    });
}

#[cfg(desktop)]
fn on_window_event(window: &tauri::Window, event: &tauri::WindowEvent) {
    let state = window.state::<AppState>();
    match event {
        // Coming back to the window: look for news at once.
        tauri::WindowEvent::Focused(true) => {
            if let Some(mail) = state.mail.get() {
                mail.wake(None);
                mail.pim().focus();
            }
            if let Some(devices) = state.devices.get() {
                devices.wake();
            }
        }
        // Mail and agents go on, if the user wants so.
        tauri::WindowEvent::CloseRequested { api, .. }
            if state.agents.get().is_some_and(|a| a.stays()) =>
        {
            api.prevent_close();
            window::hide(window.app_handle());
        }
        _ => {}
    }
}

fn saved_settings(db: &Result<flymail_store::Store, state::DbFailure>) -> flymail_core::Settings {
    db.as_ref()
        .ok()
        .and_then(|store| {
            tauri::async_runtime::block_on(store.read(flymail_store::settings::load)).ok()
        })
        .unwrap_or_default()
}

#[allow(clippy::needless_pass_by_value, reason = "the signature Tauri wants")]
#[cfg_attr(mobile, allow(unused_variables))]
fn on_run_event(app: &tauri::AppHandle, event: tauri::RunEvent) {
    match event {
        // On a phone the page is gone, not always the process: `background` does the rest.
        #[cfg(mobile)]
        tauri::RunEvent::Exit => phone::ended(),
        #[cfg(desktop)]
        tauri::RunEvent::Exit => {
            if let Some(mail) = app.state::<AppState>().mail.get() {
                if let Some(window) = app.get_webview_window("main") {
                    let _ = window.hide();
                }
                tauri::async_runtime::block_on(async {
                    if let Some(devices) = app.state::<AppState>().devices.get() {
                        tokio::join!(mail.finish_sending(), devices.finish());
                    }
                });
            }
        }
        // The app opened again, or a click on one of its notifications.
        #[cfg(target_os = "macos")]
        tauri::RunEvent::Reopen { .. } => window::show(app),
        // A `mailto:` link clicked in another app, when Flymail is the one for the mail.
        #[cfg(target_os = "macos")]
        tauri::RunEvent::Opened { urls } => {
            window::show(app);
            for url in urls.iter().filter(|u| u.scheme() == "mailto") {
                navigation::compose(app, url.as_str());
            }
        }
        _ => {}
    }
}

/// What makes sense only on a computer.
#[cfg(desktop)]
fn of_the_computer(mut tauri: tauri::Builder<tauri::Wry>) -> tauri::Builder<tauri::Wry> {
    // With its own data folder it is another app: tests run beside the user's one.
    if std::env::var_os("FLYMAIL_DATA_DIR").is_none() {
        tauri = tauri.plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            // An agent opening an app already open must not bring it in front.
            if !args
                .iter()
                .any(|a| a == agents::BACKGROUND || a == AUTOSTART)
            {
                window::show(app);
            }
        }));
    }
    tauri
        .plugin(
            tauri_plugin_window_state::Builder::default()
                // The window starts hidden and is shown by `frontend_ready`.
                .with_state_flags(
                    tauri_plugin_window_state::StateFlags::all()
                        - tauri_plugin_window_state::StateFlags::VISIBLE,
                )
                .build(),
        )
        // Driven only by the backend, when an agent waits for the user.
        .plugin(tauri_plugin_notification::init())
        // Driven only by the backend (`commands::advanced`).
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            Some(vec![AUTOSTART]),
        ))
        // Driven only by the backend (`commands::updates`): no updater permission is granted
        // to the frontend.
        .plugin(tauri_plugin_updater::Builder::new().build())
        .on_window_event(on_window_event)
}

/// Starts what works while the app is open: mail, calendars, notifications, devices.
fn start_work(app: &tauri::AppHandle, store: &flymail_store::Store) {
    let state = app.state::<AppState>();
    let notifier = notify::Notifier::start(app, store.clone());
    let _ = state.notifier.set(notifier);
    let supervisor = sync::Supervisor::new(app.clone(), store.clone());
    let _ = state.mail.set(supervisor.clone());
    let devices = devices::DeviceSync::new(app.clone(), store.clone());
    let _ = state.devices.set(devices.clone());
    #[cfg(mobile)]
    ai::relay::start(app);
    #[cfg(desktop)]
    tauri::async_runtime::spawn(ai::relay::serve(app.clone()));
    tauri::async_runtime::spawn(async move {
        // The same messages must not be sent by two.
        #[cfg(mobile)]
        background::make_way().await;
        tauri::async_runtime::spawn(supervisor.clone().run_reminders());
        tauri::async_runtime::spawn(devices.run());
        supervisor.start_all().await;
    });
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
#[allow(clippy::too_many_lines, reason = "one step after the other")]
pub fn run() {
    let smoke_test = std::env::args().any(|a| a == "--smoke-test");
    let background = std::env::args().any(|a| a == agents::BACKGROUND);
    let builder = specta_builder();

    #[cfg(all(debug_assertions, desktop))]
    if let Err(e) = export_bindings(&builder) {
        eprintln!("could not export TypeScript bindings: {e}");
    }

    let tauri = protocols::register(tauri::Builder::default())
        .plugin(tauri_plugin_opener::init())
        .plugin(navigation::plugin())
        // Save dialogs for attachments, opened by the backend only (no frontend permission).
        .plugin(tauri_plugin_dialog::init());
    #[cfg(desktop)]
    let tauri = of_the_computer(tauri);
    let result = tauri
        .invoke_handler(builder.invoke_handler())
        .setup(move |app| {
            builder.mount_events(app);
            let dir = state::data_dir(app.path().app_data_dir()?);
            logs::init(&dir);
            tracing::info!(smoke_test, "starting Flymail");
            let db = state::open_database(&dir);
            #[cfg(feature = "synthetic")]
            if let (Ok(store), Some(n)) = (&db, std::env::var("FLYMAIL_SYNTHETIC").ok()) {
                let n = n.parse().unwrap_or(100_000);
                tauri::async_runtime::block_on(flymail_store::synthetic::fill(store, n))?;
                tracing::info!(n, "synthetic mailbox written");
                app.handle().exit(0);
            }
            let settings = saved_settings(&db);
            logs::detailed(settings.general.detailed_logs);
            let autostart = std::env::args().any(|a| a == AUTOSTART);
            let background = background || (autostart && settings.general.start_hidden);
            app.manage(AppState {
                db,
                smoke_test,
                frontend_ready: AtomicBool::new(false),
                updates: tokio::sync::Mutex::default(),
                hidden: AtomicBool::new(background),
                agents: std::sync::OnceLock::new(),
                mail: std::sync::OnceLock::new(),
                devices: std::sync::OnceLock::new(),
                notifier: std::sync::OnceLock::new(),
                pending_auth: std::sync::Mutex::default(),
                waiting: std::sync::Mutex::default(),
                images_once: std::sync::Mutex::default(),
                category_undo: std::sync::Mutex::default(),
                assistant: std::sync::Mutex::default(),
                attachments: std::sync::Mutex::default(),
                avatars: avatars::AvatarService::new(),
            });
            let state = app.state::<AppState>();
            if let (Ok(store), false) = (&state.db, smoke_test) {
                start_work(app.handle(), store);
                #[cfg(desktop)]
                {
                    let agents =
                        agents::Agents::new(app.handle().clone(), store.clone(), dir, background);
                    let _ = state.agents.set(agents.clone());
                    tauri::async_runtime::spawn(async move { agents.start().await });
                }
            }
            let handle = app.handle().clone();
            #[cfg(desktop)]
            {
                if background {
                    window::in_dock(&handle, false);
                }
                watch_trackpad(handle.clone());
            }
            #[cfg(mobile)]
            phone::started(&handle);
            if smoke_test {
                std::thread::spawn(move || {
                    std::thread::sleep(SMOKE_TEST_TIMEOUT);
                    tracing::error!("smoke test: the frontend never became ready");
                    handle.exit(2);
                });
            } else {
                show_anyway(handle);
            }
            Ok(())
        })
        .build(tauri::generate_context!())
        .map(|app| {
            app.run(on_run_event);
        });

    if let Err(e) = result {
        tracing::error!(error = %e, "Flymail stopped with an error");
        eprintln!("Flymail stopped with an error: {e}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    /// Regenerates `src/lib/bindings.ts`. CI runs this and fails if the file changed,
    /// so frontend types never drift from the Rust commands.
    #[test]
    fn export_typescript_bindings() {
        super::export_bindings(&super::specta_builder()).expect("export bindings");
    }

    /// The identifier names the data folder and the keychain service: changing it would make
    /// every installed copy "lose" its data and accounts after an update (`SECURITY.md` §7).
    #[test]
    fn identifier_never_changes() {
        let conf: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.conf.json")).expect("tauri.conf.json");
        assert_eq!(conf["identifier"], "dev.flymail.desktop");
        assert_eq!(flymail_auth::SERVICE, "dev.flymail.desktop");
    }

    /// A command must be in three places: the registry, the list of `build.rs` and the
    /// permissions of the window. Where one is missing Tauri refuses the call, and neither the
    /// compiler nor the preview in the browser notices.
    #[test]
    fn the_window_may_call_every_command() {
        let quoted = |text: &str| -> BTreeSet<String> {
            text.split('"').skip(1).step_by(2).map(Into::into).collect()
        };
        let source = include_str!("lib.rs");
        let (_, registry) = source.split_once("collect_commands![").unwrap();
        let (registry, _) = registry.split_once("])").unwrap();
        let registered: BTreeSet<String> = registry
            .split(',')
            .filter_map(|c| Some(c.trim().rsplit_once("::")?.1.to_owned()))
            .collect();
        let (list, _) = include_str!("../build.rs").split_once("];").unwrap();
        let listed = quoted(list);
        let conf: serde_json::Value =
            serde_json::from_str(include_str!("../capabilities/default.json")).unwrap();
        let allowed: BTreeSet<String> = conf["permissions"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|p| Some(p.as_str()?.strip_prefix("allow-")?.replace('-', "_")))
            .collect();
        assert!(registered.len() > 100);
        assert_eq!(registered, listed, "build.rs");
        assert_eq!(registered, allowed, "capabilities/default.json");
    }
}
