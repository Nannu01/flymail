//! The way of every call: who is it, may they, does the user agree. Then it runs
//! and is written down.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use flymail_core::agents::{Details, Level, ProfileSettings};
use flymail_store::agents::{self, AuditRow, ProfileRow};
use flymail_store::mail::now_ms;
use flymail_store::{Store, StoreError};
use futures_util::future::BoxFuture;
use serde_json::{Map, Value};
use tokio::sync::oneshot;
use tokio_util::sync::CancellationToken;

use crate::catalog::{Kind, ToolSpec};
use crate::error::{Code, ToolError, ToolResult};
use crate::plan::{Plan, Reply};
use crate::token::{NewToken, hash_token};

const MINUTE: Duration = Duration::from_secs(60);
/// Name of the client with which the app tries its own server.
pub const CHECK: &str = "flymail-check";
/// Characters kept of each text in the activity.
const MAX_LOGGED: usize = 500;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Transport {
    Stdio,
    Http,
}

impl Transport {
    fn as_str(self) -> &'static str {
        match self {
            Self::Stdio => "stdio",
            Self::Http => "http",
        }
    }
}

/// Who calls. The profile is read again at every call: a token revoked, or changed, stops
/// working at once.
#[derive(Clone)]
pub struct Caller {
    hash: String,
    pub transport: Transport,
    /// Name and version the client gives itself.
    pub client: Option<String>,
}

impl std::fmt::Debug for Caller {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Caller({:?}, {:?})", self.transport, self.client)
    }
}

impl Caller {
    #[must_use]
    pub fn new(token: &str, transport: Transport, client: Option<String>) -> Self {
        Self {
            hash: hash_token(token),
            transport,
            client,
        }
    }

    /// The app trying its own server. Only the "connected" mark ignores it: its calls are
    /// written in the activity like any other.
    fn is_check(&self) -> bool {
        self.client
            .as_deref()
            .is_some_and(|c| c.split(' ').next() == Some(CHECK))
    }
}

/// An agent at work, for the indicator.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Activity {
    pub profile: String,
    pub tool: &'static str,
    /// It finished.
    pub done: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// A client connected, or left.
    ClientsChanged,
    /// Someone waits for the user's answer.
    Asked {
        profile: String,
        summary: String,
    },
    /// The requests waiting are no longer the same.
    ApprovalsChanged,
    Activity(Activity),
}

/// The last client that used a profile since the app started.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Seen {
    pub client: Option<String>,
    /// When it arrived, or did something.
    pub at: i64,
    /// Name of the last tool it called.
    pub tool: Option<&'static str>,
    /// Connections open now, through stdio.
    pub open: u32,
}

/// The app, as the server sees it.
pub trait Host: Send + Sync + 'static {
    /// Works out what a call would do, without doing it. What the profile cannot see does not
    /// exist here.
    fn plan(
        &self,
        tool: &'static ToolSpec,
        args: Map<String, Value>,
        profile: ProfileRow,
    ) -> BoxFuture<'static, ToolResult<Plan>>;

    fn on_event(&self, event: Event);
}

/// The app itself, at work on a command of the user's: it lets a model use the tools for that
/// command alone, and decides by itself what each call does.
pub trait Guest: Send + Sync + 'static {
    fn call(
        self: Arc<Self>,
        tool: &'static ToolSpec,
        args: Map<String, Value>,
    ) -> BoxFuture<'static, ToolResult<Reply>>;
}

/// The token of a [`Guest`]: it works until this is dropped, and is never written anywhere.
pub struct Invitation {
    engine: Arc<Engine>,
    hash: String,
    pub token: String,
}

impl std::fmt::Debug for Invitation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Invitation")
    }
}

impl Drop for Invitation {
    fn drop(&mut self) {
        self.engine.lock_guests().remove(&self.hash);
    }
}

/// Stands for a guest where a profile is expected; no profile has this id.
const GUEST: i64 = 0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    Approved,
    Rejected,
    /// The emergency stop.
    Cancelled,
}

pub struct Engine {
    store: Store,
    host: Arc<dyn Host>,
    /// Who waits for the user.
    waiting: Mutex<HashMap<i64, oneshot::Sender<Decision>>>,
    seen: Mutex<HashMap<i64, Seen>>,
    /// By the hash of their token.
    guests: Mutex<HashMap<String, Arc<dyn Guest>>>,
}

impl std::fmt::Debug for Engine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Engine")
    }
}

/// What the activity keeps of the arguments.
fn logged(value: &Value) -> Value {
    match value {
        Value::String(s) if s.chars().count() > MAX_LOGGED => {
            Value::String(s.chars().take(MAX_LOGGED).chain(['…']).collect())
        }
        Value::Array(list) => Value::Array(list.iter().take(200).map(logged).collect()),
        Value::Object(map) => {
            Value::Object(map.iter().map(|(k, v)| (k.clone(), logged(v))).collect())
        }
        other => other.clone(),
    }
}

fn outcome(code: Code) -> &'static str {
    match code {
        Code::PermissionDenied | Code::Suspended | Code::Unauthorized => "denied",
        Code::Rejected => "rejected",
        Code::ApprovalExpired => "expired",
        _ => "error",
    }
}

impl Engine {
    pub fn new(store: Store, host: Arc<dyn Host>) -> Arc<Self> {
        Arc::new(Self {
            store,
            host,
            waiting: Mutex::default(),
            seen: Mutex::default(),
            guests: Mutex::default(),
        })
    }

    /// Lets a command of the user's in.
    pub fn invite(self: &Arc<Self>, guest: Arc<dyn Guest>) -> Invitation {
        let token = NewToken::random();
        self.lock_guests().insert(token.hash.clone(), guest);
        Invitation {
            engine: self.clone(),
            hash: token.hash.clone(),
            token: token.text,
        }
    }

    fn lock_guests(&self) -> std::sync::MutexGuard<'_, HashMap<String, Arc<dyn Guest>>> {
        self.guests.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn guest(&self, caller: &Caller) -> Option<Arc<dyn Guest>> {
        self.lock_guests().get(&caller.hash).cloned()
    }

    pub async fn profile(&self, caller: &Caller) -> Result<Option<ProfileRow>, StoreError> {
        if self.guest(caller).is_some() {
            return Ok(Some(ProfileRow {
                id: GUEST,
                settings: ProfileSettings::default(),
                token_prefix: String::new(),
                suspended: false,
                created_at: 0,
                last_used_at: None,
                rotated_at: None,
            }));
        }
        let hash = caller.hash.clone();
        self.store
            .read(move |c| agents::profile_by_token(c, &hash))
            .await
    }

    /// Who used each profile since the app started.
    pub fn seen(&self) -> HashMap<i64, Seen> {
        self.lock_seen().clone()
    }

    fn lock_seen(&self) -> std::sync::MutexGuard<'_, HashMap<i64, Seen>> {
        self.seen.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A client asked what it can do: from here it can work. The app's own check is not one.
    pub(crate) async fn arrived(&self, caller: &Caller) {
        if caller.is_check() {
            return;
        }
        let Ok(Some(profile)) = self.profile(caller).await else {
            return;
        };
        if profile.id == GUEST {
            return;
        }
        {
            let mut all = self.lock_seen();
            let seen = all.entry(profile.id).or_default();
            seen.client.clone_from(&caller.client);
            seen.at = now_ms();
        }
        self.host.on_event(Event::ClientsChanged);
    }

    /// A connection through stdio opened (or closed).
    pub(crate) fn connection(&self, profile: i64, open: bool) {
        if profile == GUEST {
            return;
        }
        {
            let mut all = self.lock_seen();
            let seen = all.entry(profile).or_default();
            seen.open = if open {
                seen.open + 1
            } else {
                seen.open.saturating_sub(1)
            };
        }
        self.host.on_event(Event::ClientsChanged);
    }

    /// Runs a tool for an agent, if it may.
    pub async fn call(
        &self,
        caller: &Caller,
        tool: &'static ToolSpec,
        args: Map<String, Value>,
        cancel: CancellationToken,
    ) -> ToolResult<Reply> {
        if let Some(guest) = self.guest(caller) {
            return guest.call(tool, args).await;
        }
        let started = Instant::now();
        let Some(profile) = self.profile(caller).await? else {
            return Err(ToolError::new(
                Code::Unauthorized,
                "This token is no longer valid: the user can make a new one in Flymail, in \
                 Settings > Agents",
            ));
        };
        let mut entry = AuditRow {
            at: now_ms(),
            profile_id: Some(profile.id),
            profile: profile.settings.name.clone(),
            transport: caller.transport.as_str().into(),
            client: caller.client.clone(),
            tool: tool.name.into(),
            area: Some(tool.area.as_str().into()),
            args: logged(&Value::Object(args.clone())).to_string(),
            ..AuditRow::default()
        };
        self.tell(&profile, tool, false);
        let result = self.pass(&profile, tool, args, cancel, &mut entry).await;
        self.tell(&profile, tool, true);
        if !caller.is_check() {
            let mut all = self.lock_seen();
            let seen = all.entry(profile.id).or_default();
            seen.client.clone_from(&caller.client);
            seen.at = now_ms();
            seen.tool = Some(tool.name);
        }
        match &result {
            Ok(reply) => {
                entry.targets.extend(reply.targets.iter().cloned());
                entry.undo.clone_from(&reply.undo);
                entry.outcome = if entry.id == 0 { "ok" } else { "approved" }.into();
            }
            Err(e) => {
                entry.outcome = outcome(e.code).into();
                entry.error = Some(e.message.clone());
            }
        }
        entry.duration_ms = i64::try_from(started.elapsed().as_millis()).ok();
        let id = profile.id;
        let written = self
            .store
            .write(move |tx| {
                agents::log(tx, &entry)?;
                agents::touch(tx, id)
            })
            .await;
        if let Err(e) = written {
            tracing::error!(error = %e, "cannot write the activity of an agent");
        }
        result
    }

    async fn pass(
        &self,
        profile: &ProfileRow,
        tool: &'static ToolSpec,
        args: Map<String, Value>,
        cancel: CancellationToken,
        entry: &mut AuditRow,
    ) -> ToolResult<Reply> {
        if profile.suspended {
            return Err(suspended());
        }
        known(tool, &args)?;
        let plan = self.host.plan(tool, args, profile.clone()).await?;
        entry.account_id = plan.needs.first().map(|n| n.account);
        entry.targets.clone_from(&plan.targets);
        for need in &plan.needs {
            need.check(profile)?;
        }
        if plan.permanent && !profile.settings.delete_permanently {
            return Err(ToolError::new(
                Code::PermissionDenied,
                "Deleting for good needs a permission of its own, off for this profile. The \
                 user can turn it on in Flymail, in Settings > Agents. \"trash\" can be undone.",
            ));
        }
        let many = plan.count > profile.settings.bulk as usize;
        let careful = plan
            .needs
            .iter()
            .any(|n| profile.settings.level_for(n.account, n.area) == Level::Confirm);
        if careful && (plan.sensitive || many) && tool.kind != Kind::Read {
            let (summary, details) = (plan.summary.clone(), plan.details.clone());
            self.approval(profile, tool, (summary, details), cancel, entry)
                .await?;
        }
        (plan.run)().await
    }

    /// Asks the user, and waits.
    async fn approval(
        &self,
        profile: &ProfileRow,
        tool: &ToolSpec,
        (summary, details): (String, Details),
        cancel: CancellationToken,
        entry: &mut AuditRow,
    ) -> ToolResult<()> {
        let mut line = entry.clone();
        let (who, name) = (profile.id, tool.name);
        let told = summary.clone();
        let (id, log, minutes) = self
            .store
            .write(move |tx| {
                let minutes = flymail_store::settings::load(tx)?.agents.approval_minutes;
                let until = now_ms() + i64::from(minutes) * 60_000;
                let id = agents::ask(tx, who, name, &summary, &details, until)?;
                line.outcome = "pending_approval".into();
                line.approval_id = Some(id);
                Ok((id, agents::log(tx, &line)?, minutes))
            })
            .await?;
        entry.id = log;
        entry.approval_id = Some(id);
        let (tx, answer) = oneshot::channel();
        self.waiters().insert(id, tx);
        self.host.on_event(Event::Asked {
            profile: profile.settings.name.clone(),
            summary: told,
        });
        self.host.on_event(Event::ApprovalsChanged);
        let decision = tokio::select! {
            d = answer => d.unwrap_or(Decision::Cancelled),
            () = tokio::time::sleep(MINUTE * u32::from(minutes)) => {
                self.give_up(id).await;
                return Err(ToolError::new(
                    Code::ApprovalExpired,
                    "The user did not answer in time: nothing was done",
                ));
            }
            () = cancel.cancelled() => {
                self.give_up(id).await;
                return Err(ToolError::new(
                    Code::ApprovalExpired,
                    "The request was cancelled before the user answered: nothing was done",
                ));
            }
        };
        match decision {
            Decision::Approved => Ok(()),
            Decision::Rejected => Err(ToolError::new(
                Code::Rejected,
                "The user refused in Flymail: nothing was done. Do not try again unless they ask",
            )),
            Decision::Cancelled => Err(suspended()),
        }
    }

    /// Nobody waits for this answer any more.
    async fn give_up(&self, id: i64) {
        self.waiters().remove(&id);
        let done = self
            .store
            .write(move |tx| agents::decide(tx, id, "expired"))
            .await;
        if let Err(e) = done {
            tracing::warn!(error = %e, "cannot close a request");
        }
        self.host.on_event(Event::ApprovalsChanged);
    }

    /// The user's answer. False if it came too late.
    pub async fn decide(&self, id: i64, approved: bool) -> Result<bool, StoreError> {
        // Whoever takes the waiter out decides: a timeout at the same moment finds none.
        let Some(waiter) = self.waiters().remove(&id) else {
            return Ok(false);
        };
        let (state, decision) = if approved {
            ("approved", Decision::Approved)
        } else {
            ("rejected", Decision::Rejected)
        };
        let decided = self
            .store
            .write(move |tx| agents::decide(tx, id, state))
            .await?;
        let told = decided && waiter.send(decision).is_ok();
        self.host.on_event(Event::ApprovalsChanged);
        Ok(told)
    }

    /// The emergency stop.
    pub async fn stop_all(&self) -> Result<(), StoreError> {
        self.store.write(agents::stop_all).await?;
        for (_, waiter) in self.waiters().drain() {
            let _ = waiter.send(Decision::Cancelled);
        }
        self.host.on_event(Event::ApprovalsChanged);
        Ok(())
    }

    fn waiters(&self) -> std::sync::MutexGuard<'_, HashMap<i64, oneshot::Sender<Decision>>> {
        self.waiting.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn tell(&self, profile: &ProfileRow, tool: &'static ToolSpec, done: bool) {
        self.host.on_event(Event::Activity(Activity {
            profile: profile.settings.name.clone(),
            tool: tool.name,
            done,
        }));
    }
}

fn suspended() -> ToolError {
    ToolError::new(
        Code::Suspended,
        "The user stopped the agents. Do nothing more: they can resume this profile in Flymail, \
         in Settings > Agents",
    )
}

/// A misspelled argument is an error: ignoring it would do something else, such as sending a
/// message without its text.
pub fn known(tool: &ToolSpec, args: &Map<String, Value>) -> ToolResult<()> {
    let Some(Value::Object(properties)) = tool.schema.get("properties") else {
        return Ok(());
    };
    let Some(wrong) = args.keys().find(|k| !properties.contains_key(*k)) else {
        return Ok(());
    };
    let names: Vec<_> = properties.keys().map(String::as_str).collect();
    Err(ToolError::invalid(format!(
        "there is no argument \"{wrong}\". {} takes: {}",
        tool.name,
        if names.is_empty() {
            "nothing".to_owned()
        } else {
            names.join(", ")
        }
    )))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::find;

    #[test]
    fn misspelled_arguments_are_refused() {
        let send = find("send_message").unwrap();
        let args = |v: Value| v.as_object().cloned().unwrap();
        assert!(known(send, &args(serde_json::json!({ "body_text": "Ciao" }))).is_ok());
        let e = known(send, &args(serde_json::json!({ "body": "Ciao" }))).unwrap_err();
        assert_eq!(e.code, Code::Invalid);
        assert!(e.message.contains("body_text"), "{}", e.message);
    }
}
