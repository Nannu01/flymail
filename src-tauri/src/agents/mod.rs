//! The agents connected through MCP: the server while the app runs, the menu in the tray, what
//! the tools do (`docs/ARCHITECTURE.md` §4.10).

mod calendar;
pub mod clients;
pub mod compose;
mod contacts;
mod ctx;
mod mail;
pub mod pdf;
#[cfg(test)]
pub(crate) mod tests;
#[cfg(desktop)]
mod tray;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use flymail_mcp_server::{
    Engine, Event, Host, HttpServer, Plan, ToolError, ToolResult, ToolSpec, find, serve_http,
    serve_local,
};
use flymail_store::agents::{self as repo, ProfileRow};
use flymail_store::{Store, StoreError};
use futures_util::future::BoxFuture;
use serde::Serialize;
use serde_json::{Map, Value};
use specta::Type;
use tauri::{AppHandle, Emitter, Manager};
use tokio_util::sync::DropGuard;

pub(crate) use self::ctx::{AppRef, Ctx};

/// The app started with this stays in the tray, without a window.
pub const BACKGROUND: &str = "--background";

/// Event `agent-activity`: an agent started or finished something.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct ActivityEvent {
    profile: String,
    /// In Italian.
    title: &'static str,
    done: bool,
}

struct AppHost {
    app: AppRef,
}

/// Works out what a call would do: each tool has a function for it.
pub(crate) async fn plan(ctx: Ctx, args: Map<String, Value>) -> ToolResult<Plan> {
    match ctx.tool.name {
        "list_accounts" => mail::list_accounts(ctx).await,
        "list_folders" => mail::list_folders(ctx, args).await,
        "search_mail" => mail::search_mail(ctx, args).await,
        "list_threads" => mail::list_threads(ctx, args).await,
        "get_thread" => mail::get_thread(ctx, args).await,
        "get_message" => mail::get_message(ctx, args).await,
        "get_attachment" => mail::get_attachment(ctx, args).await,
        "list_templates" => mail::list_templates(ctx).await,
        "create_draft" | "send_message" => compose::write(ctx, args).await,
        "update_draft" => compose::update_draft(ctx, args).await,
        "delete_draft" => compose::delete_draft(ctx, args).await,
        "reply" | "forward" => compose::answer(ctx, args).await,
        "move_to_folder" => mail::move_to_folder(ctx, args).await,
        "archive" | "trash" | "mark_read" | "mark_unread" => mail::act(ctx, args).await,
        "restore_from_trash" => mail::restore(ctx, args).await,
        "delete_permanently" => mail::delete_permanently(ctx, args).await,
        "set_labels" => mail::set_labels(ctx, args).await,
        "star" => mail::star(ctx, args).await,
        "set_category" => mail::set_category(ctx, args).await,
        "list_calendars" => calendar::list_calendars(ctx, args).await,
        "list_events" => calendar::list_events(ctx, args).await,
        "get_event" => calendar::get_event(ctx, args).await,
        "create_event" => calendar::create_event(ctx, args).await,
        "update_event" => calendar::update_event(ctx, args).await,
        "delete_event" => calendar::delete_event(ctx, args).await,
        "respond_to_event" => calendar::respond_to_event(ctx, args).await,
        "search_contacts" => contacts::search(ctx, args).await,
        "get_contact" => contacts::get(ctx, args).await,
        "create_contact" => contacts::create(ctx, args).await,
        "update_contact" => contacts::update(ctx, args).await,
        "delete_contact" => contacts::delete(ctx, args).await,
        other => Err(ToolError::not_found(other)),
    }
}

impl Host for AppHost {
    fn plan(
        &self,
        tool: &'static ToolSpec,
        args: Map<String, Value>,
        profile: ProfileRow,
    ) -> BoxFuture<'static, ToolResult<Plan>> {
        let ctx = Ctx {
            app: self.app.clone(),
            tool,
            profile: Arc::new(profile),
        };
        Box::pin(plan(ctx, args))
    }

    fn on_event(&self, event: Event) {
        #[allow(irrefutable_let_patterns, reason = "not in tests")]
        let AppRef::App(app) = &self.app else {
            return;
        };
        match event {
            Event::ClientsChanged => {
                let _ = app.emit("agent-clients", ());
            }
            Event::ApprovalsChanged => {
                let _ = app.emit("agent-approvals", ());
            }
            Event::Activity(a) => {
                let _ = app.emit(
                    "agent-activity",
                    ActivityEvent {
                        profile: a.profile,
                        title: find(a.tool).map_or(a.tool, |t| t.title),
                        done: a.done,
                    },
                );
            }
            Event::Asked { profile, summary } => call_the_user(app, &profile, &summary),
        }
    }
}

/// Someone waits for an answer, and the user looks elsewhere.
#[cfg(desktop)]
fn call_the_user(app: &AppHandle, profile: &str, summary: &str) {
    use tauri_plugin_notification::NotificationExt;

    if crate::sync::window_active(app) {
        return;
    }
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.request_user_attention(Some(tauri::UserAttentionType::Informational));
    }
    let shown = app
        .notification()
        .builder()
        .title(format!("{profile} chiede la tua approvazione"))
        .body(summary)
        .show();
    if let Err(e) = shown {
        tracing::warn!(error = %e, "cannot show a notification");
    }
}

/// There are no agents on a phone.
#[cfg(mobile)]
fn call_the_user(_app: &AppHandle, _profile: &str, _summary: &str) {}

/// Why the HTTP server does not run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum HttpProblem {
    /// Another program uses the port.
    PortBusy,
    Other,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ServerStatus {
    /// The port it listens on; none if it is off, or there are no profiles.
    pub http: Option<u16>,
    pub http_problem: Option<HttpProblem>,
    /// Path of the program that clients start for stdio.
    pub sidecar: String,
    /// It is reachable through stdio.
    pub local: bool,
}

#[derive(Debug, Default)]
struct Http {
    server: Option<HttpServer>,
    problem: Option<HttpProblem>,
}

pub struct Agents {
    app: AppHandle,
    store: Store,
    pub engine: Arc<Engine>,
    dir: PathBuf,
    http: tokio::sync::Mutex<Http>,
    local: Mutex<Option<DropGuard>>,
    /// Closing the window leaves the app in the tray.
    stays: AtomicBool,
    /// Started without a window, for an agent.
    background: bool,
}

impl std::fmt::Debug for Agents {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Agents")
    }
}

impl Agents {
    pub fn new(app: AppHandle, store: Store, dir: PathBuf, background: bool) -> Arc<Self> {
        let host = Arc::new(AppHost {
            app: AppRef::App(app.clone()),
        });
        Arc::new(Self {
            engine: Engine::new(store.clone(), host),
            app,
            store,
            dir,
            http: tokio::sync::Mutex::default(),
            local: Mutex::default(),
            stays: AtomicBool::new(false),
            background,
        })
    }

    pub async fn start(&self) {
        if let Err(e) = self.store.write(repo::tidy).await {
            tracing::warn!(error = %e, "cannot tidy the activity of the agents");
        }
        match serve_local(self.engine.clone(), &self.dir) {
            Ok(guard) => *self.lock_local() = Some(guard),
            Err(e) => tracing::error!(error = %e, "agents cannot connect through stdio"),
        }
        self.apply().await;
    }

    fn lock_local(&self) -> std::sync::MutexGuard<'_, Option<DropGuard>> {
        self.local.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Closing the window leaves the app in the tray.
    pub fn stays(&self) -> bool {
        self.stays.load(Ordering::Acquire)
    }

    /// Makes the server and the tray as the settings and the profiles say.
    pub async fn apply(&self) {
        let read = self
            .store
            .read(|c| {
                let all = flymail_store::settings::load(c)?;
                let mut settings = all.agents;
                // Who answers the phone must not leave with its window.
                settings.keep_running |= all.ai.relay;
                Ok((settings, repo::profiles(c)?.len()))
            })
            .await;
        let (settings, profiles) = match read {
            Ok(v) => v,
            Err(e) => {
                tracing::error!(error = %e, "cannot read the settings of the agents");
                return;
            }
        };
        self.stays.store(settings.keep_running, Ordering::Release);
        let shown = settings.keep_running || profiles > 0 || self.background;
        #[cfg(desktop)]
        tray::show(&self.app, shown);
        #[cfg(mobile)]
        let _ = shown;

        let mut http = self.http.lock().await;
        // Nobody could enter: no reason to keep a port open.
        if !settings.http || profiles == 0 {
            *http = Http::default();
            return;
        }
        if http
            .server
            .as_ref()
            .is_some_and(|s| s.address.port() == settings.port)
        {
            return;
        }
        *http = Http::default();
        match serve_http(self.engine.clone(), settings.port).await {
            Ok(server) => http.server = Some(server),
            Err(e) => {
                tracing::error!(error = %e, port = settings.port, "cannot start the MCP server");
                http.problem = Some(if e.kind() == std::io::ErrorKind::AddrInUse {
                    HttpProblem::PortBusy
                } else {
                    HttpProblem::Other
                });
            }
        }
    }

    pub async fn status(&self) -> ServerStatus {
        let http = self.http.lock().await;
        ServerStatus {
            http: http.server.as_ref().map(|s| s.address.port()),
            http_problem: http.problem,
            sidecar: sidecar().display().to_string(),
            local: self.lock_local().is_some(),
        }
    }

    /// The profiles, or what they may do, are no longer the same.
    pub async fn changed(&self) {
        self.apply().await;
        let _ = self.app.emit("agents-changed", ());
    }

    /// The emergency stop.
    pub async fn stop_all(&self) -> Result<(), StoreError> {
        self.engine.stop_all().await?;
        tracing::info!("all the agents were stopped");
        // Mail that was leaving and changes that were waiting are back.
        let accounts = self.store.read(flymail_store::mail::list_accounts).await?;
        for a in accounts {
            for event in ["mail-changed", "drafts-changed", "calendar-changed"] {
                AppRef::App(self.app.clone()).emit(event, a.id);
            }
        }
        let _ = self.app.emit("agents-changed", ());
        Ok(())
    }
}

/// The program that clients start for stdio, next to the app.
pub fn sidecar() -> PathBuf {
    let name = if cfg!(windows) {
        "flymail-mcp.exe"
    } else {
        "flymail-mcp"
    };
    std::env::current_exe()
        .unwrap_or_default()
        .with_file_name(name)
}
