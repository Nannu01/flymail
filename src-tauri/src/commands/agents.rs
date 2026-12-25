//! Agents connected through MCP: profiles, approvals, activity (`docs/UI_SPEC.md` §13).

use flymail_core::agents::{Details, ProfileSettings};
use flymail_mcp_server::{Kind, NewToken, Seen, catalog, find};
use flymail_store::agents::{self as repo, AuditQuery, AuditRow, ProfileRow};
use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::State;

use super::compose::{Millis, flush};
use super::mail::Id;
use crate::agents::clients::{self, AgentClient, Link, LinkCheck};
use crate::agents::{Agents, ServerStatus, sidecar};
use crate::error::{CommandError, CommandResult, ErrorKind};
use crate::state::AppState;

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct AgentProfile {
    pub id: Id,
    pub settings: ProfileSettings,
    /// First characters of the token, to recognize it.
    pub token_prefix: String,
    pub suspended: bool,
    pub created_at: Millis,
    pub last_used_at: Option<Millis>,
    /// The client that used it last since Flymail started.
    pub seen: Option<AgentSeen>,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct AgentSeen {
    pub client: Option<String>,
    pub at: Millis,
    /// Title of the last thing it did.
    pub did: Option<String>,
    /// It is connected now.
    pub open: bool,
}

impl From<Seen> for AgentSeen {
    fn from(s: Seen) -> Self {
        Self {
            client: s.client,
            at: Millis(s.at),
            did: s.tool.and_then(find).map(|t| t.title.to_owned()),
            open: s.open > 0,
        }
    }
}

/// A program that can use Flymail, and whether it does.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ClientStatus {
    pub client: AgentClient,
    pub installed: bool,
    /// Unknown if it cannot be told.
    pub running: Option<bool>,
    /// Flymail is in its configuration.
    pub linked: bool,
    /// The profile it uses; none if its token no longer works.
    pub profile: Option<Id>,
}

/// A token just made. It is not kept: this is the only time it is seen.
#[derive(Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct FreshToken {
    pub profile: Id,
    pub token: String,
}

impl std::fmt::Debug for FreshToken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "FreshToken({:?})", self.profile)
    }
}

/// An agent waits for the user's answer.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Approval {
    pub id: Id,
    pub profile: String,
    pub tool: String,
    pub summary: String,
    pub details: Details,
    pub created_at: Millis,
    pub expires_at: Millis,
}

#[derive(Debug, Clone, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ActivityFilter {
    pub profile: Option<Id>,
    pub outcome: Option<String>,
    /// Leaves out the calls that only read.
    pub changes_only: bool,
    pub before: Option<Id>,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct AgentCall {
    pub id: Id,
    pub at: Millis,
    pub profile: String,
    pub client: Option<String>,
    pub transport: String,
    pub tool: String,
    pub title: String,
    pub account_id: Option<Id>,
    /// JSON.
    pub args: String,
    pub outcome: String,
    pub error: Option<String>,
    pub duration_ms: Option<Millis>,
    /// The user can take it back.
    pub undoable: bool,
    pub undone: bool,
}

impl From<AuditRow> for AgentCall {
    fn from(a: AuditRow) -> Self {
        Self {
            id: Id(a.id),
            at: Millis(a.at),
            title: find(&a.tool).map_or_else(|| a.tool.clone(), |t| t.title.to_owned()),
            profile: a.profile,
            client: a.client,
            transport: a.transport,
            tool: a.tool,
            account_id: a.account_id.map(Id),
            args: a.args,
            outcome: a.outcome,
            error: a.error,
            duration_ms: a.duration_ms.map(Millis),
            undoable: a.undone_at.is_none() && !a.undo.is_empty(),
            undone: a.undone_at.is_some(),
        }
    }
}

fn agents(state: &AppState) -> CommandResult<&Agents> {
    state
        .agents
        .get()
        .map(AsRef::as_ref)
        .ok_or_else(|| CommandError::new(ErrorKind::DatabaseUnavailable, "agents not started"))
}

fn validated(settings: ProfileSettings) -> CommandResult<ProfileSettings> {
    settings
        .validated()
        .ok_or_else(|| CommandError::new(ErrorKind::Invalid, "Il profilo ha bisogno di un nome"))
}

fn found(done: bool) -> CommandResult<()> {
    if done {
        Ok(())
    } else {
        Err(CommandError::new(ErrorKind::NotFound, "profile not found"))
    }
}

#[tauri::command]
#[specta::specta]
pub async fn agent_server(state: State<'_, AppState>) -> CommandResult<ServerStatus> {
    Ok(agents(&state)?.status().await)
}

#[tauri::command]
#[specta::specta]
pub async fn list_agent_profiles(state: State<'_, AppState>) -> CommandResult<Vec<AgentProfile>> {
    let rows = state.store()?.read(repo::profiles).await?;
    let mut seen = agents(&state)?.engine.seen();
    Ok(rows
        .into_iter()
        .map(|p: ProfileRow| AgentProfile {
            id: Id(p.id),
            settings: p.settings,
            token_prefix: p.token_prefix,
            suspended: p.suspended,
            created_at: Millis(p.created_at),
            last_used_at: p.last_used_at.map(Millis),
            seen: seen.remove(&p.id).map(Into::into),
        })
        .collect())
}

#[tauri::command]
#[specta::specta]
pub async fn create_agent_profile(
    state: State<'_, AppState>,
    settings: ProfileSettings,
) -> CommandResult<FreshToken> {
    let settings = validated(settings)?;
    let new = NewToken::random();
    let id = state
        .store()?
        .write(move |tx| {
            repo::create_profile(tx, &settings, &new.hash, &new.prefix).map(|id| (id, new))
        })
        .await?;
    agents(&state)?.changed().await;
    Ok(FreshToken {
        profile: Id(id.0),
        token: id.1.text,
    })
}

#[tauri::command]
#[specta::specta]
pub async fn save_agent_profile(
    state: State<'_, AppState>,
    id: Id,
    settings: ProfileSettings,
) -> CommandResult<()> {
    let settings = validated(settings)?;
    let done = state
        .store()?
        .write(move |tx| repo::save_profile(tx, id.0, &settings))
        .await?;
    agents(&state)?.changed().await;
    found(done)
}

/// Gives a profile a new token: the old one stops working at once. The programs Flymail
/// connected get the new one.
#[tauri::command]
#[specta::specta]
pub async fn rotate_agent_token(state: State<'_, AppState>, id: Id) -> CommandResult<FreshToken> {
    let linked = client_list(&state).await?;
    let token = new_token(&state, id).await?;
    for c in linked.iter().filter(|c| c.profile == Some(id)) {
        clients::link(c.client, &our_link(token.clone())).await?;
    }
    Ok(FreshToken { profile: id, token })
}

async fn new_token(state: &AppState, id: Id) -> CommandResult<String> {
    let new = NewToken::random();
    let (hash, prefix) = (new.hash, new.prefix);
    let done = state
        .store()?
        .write(move |tx| repo::set_token(tx, id.0, &hash, &prefix))
        .await?;
    found(done)?;
    agents(state)?.changed().await;
    Ok(new.text)
}

/// Removes a profile: its token stops working, its activity stays. The clients that used it
/// forget Flymail.
#[tauri::command]
#[specta::specta]
pub async fn revoke_agent_profile(state: State<'_, AppState>, id: Id) -> CommandResult<()> {
    let linked = client_list(&state).await?;
    let done = state
        .store()?
        .write(move |tx| repo::revoke(tx, id.0))
        .await?;
    agents(&state)?.changed().await;
    for c in linked.iter().filter(|c| c.profile == Some(id)) {
        if let Err(e) = clients::unlink(c.client).await {
            tracing::warn!(error = %e, client = ?c.client, "cannot clean the configuration");
        }
    }
    found(done)
}

async fn client_list(state: &AppState) -> CommandResult<Vec<ClientStatus>> {
    let mut out = Vec::new();
    for client in AgentClient::ALL {
        let link = clients::linked(client);
        let profile = match &link {
            Some(link) => {
                let hash = link.hash();
                state
                    .store()?
                    .read(move |c| repo::profile_by_token(c, &hash))
                    .await?
            }
            None => None,
        };
        out.push(ClientStatus {
            client,
            installed: clients::installed(client),
            running: match client {
                AgentClient::ClaudeDesktop => clients::desktop_running(),
                AgentClient::ClaudeCode => None,
            },
            linked: link.is_some(),
            profile: profile.map(|p| Id(p.id)),
        });
    }
    Ok(out)
}

/// The programs Flymail knows how to connect.
#[tauri::command]
#[specta::specta]
pub async fn agent_clients(state: State<'_, AppState>) -> CommandResult<Vec<ClientStatus>> {
    client_list(&state).await
}

/// Connects a program: makes a token for the profile and writes it in the program's
/// configuration. The token does not pass through the interface.
#[tauri::command]
#[specta::specta]
pub async fn link_agent_client(
    state: State<'_, AppState>,
    client: AgentClient,
    profile: Id,
) -> CommandResult<()> {
    if !clients::installed(client) {
        return Err(CommandError::new(ErrorKind::ClientMissing, "not installed"));
    }
    // Another program may use this profile: a new token would leave it out.
    let shared = client_list(&state)
        .await?
        .into_iter()
        .filter(|c| c.profile == Some(profile))
        .find_map(|c| clients::linked(c.client));
    let token = match shared {
        Some(link) => link.token,
        None => new_token(&state, profile).await?,
    };
    clients::link(client, &our_link(token)).await
}

fn our_link(token: String) -> Link {
    Link {
        command: sidecar().display().to_string(),
        token,
    }
}

/// Closes and opens Claude Desktop, which reads its configuration only when it starts.
#[tauri::command]
#[specta::specta]
pub async fn restart_claude_desktop() -> CommandResult<()> {
    clients::restart_desktop().await
}

/// Tries the connection as the program would, with its own configuration.
#[tauri::command]
#[specta::specta]
pub async fn check_agent_client(client: AgentClient) -> CommandResult<LinkCheck> {
    let mut link = clients::linked(client)
        .ok_or_else(|| CommandError::new(ErrorKind::NotFound, "not connected"))?;
    // Connected by hand through HTTP: the token is what can be tried.
    if link.command.is_empty() {
        link.command = sidecar().display().to_string();
    }
    clients::check(&link).await
}

#[tauri::command]
#[specta::specta]
pub async fn set_agent_suspended(
    state: State<'_, AppState>,
    id: Id,
    suspended: bool,
) -> CommandResult<()> {
    let done = state
        .store()?
        .write(move |tx| repo::set_suspended(tx, id.0, suspended))
        .await?;
    agents(&state)?.changed().await;
    found(done)
}

/// The emergency stop: every profile is suspended, and what was about to happen does not.
#[tauri::command]
#[specta::specta]
pub async fn stop_agents(state: State<'_, AppState>) -> CommandResult<()> {
    Ok(agents(&state)?.stop_all().await?)
}

#[tauri::command]
#[specta::specta]
pub async fn list_approvals(state: State<'_, AppState>) -> CommandResult<Vec<Approval>> {
    let rows = state.store()?.read(repo::pending).await?;
    Ok(rows
        .into_iter()
        .map(|a| Approval {
            id: Id(a.id),
            profile: a.profile,
            tool: a.tool,
            summary: a.summary,
            details: a.details,
            created_at: Millis(a.created_at),
            expires_at: Millis(a.expires_at),
        })
        .collect())
}

/// Answers an agent. False if it no longer waits.
#[tauri::command]
#[specta::specta]
pub async fn decide_approval(
    state: State<'_, AppState>,
    id: Id,
    approved: bool,
) -> CommandResult<bool> {
    Ok(agents(&state)?.engine.decide(id.0, approved).await?)
}

/// What the agents did, the latest first, 100 at a time.
#[tauri::command]
#[specta::specta]
pub async fn agent_activity(
    state: State<'_, AppState>,
    filter: ActivityFilter,
) -> CommandResult<Vec<AgentCall>> {
    let q = AuditQuery {
        profile: filter.profile.map(|p| p.0),
        outcome: filter.outcome,
        changes_only: filter.changes_only,
        reads: catalog()
            .iter()
            .filter(|t| t.kind == Kind::Read)
            .map(|t| t.name.to_owned())
            .collect(),
        before: filter.before.map(|b| b.0),
        limit: 100,
    };
    let rows = state.store()?.read(move |c| repo::activity(c, &q)).await?;
    Ok(rows.into_iter().map(Into::into).collect())
}

/// Takes back what an agent did. False if it is too late.
#[tauri::command]
#[specta::specta]
pub async fn undo_agent_call(state: State<'_, AppState>, id: Id) -> CommandResult<bool> {
    let done = state.store()?.write(move |tx| repo::undo(tx, id.0)).await?;
    flush(&state);
    Ok(done)
}
