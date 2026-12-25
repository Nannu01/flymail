//! Agents connected through MCP: profiles, approvals, activity (`docs/UI_SPEC.md` §13).

use flymail_core::agents::{Details, ProfileSettings};
use flymail_mcp_server::{Kind, NewToken, catalog, find};
use flymail_store::agents::{self as repo, AuditQuery, AuditRow, ProfileRow};
use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::State;

use super::compose::{Millis, flush};
use super::mail::Id;
use crate::agents::{Agents, ServerStatus};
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
}

impl From<ProfileRow> for AgentProfile {
    fn from(p: ProfileRow) -> Self {
        Self {
            id: Id(p.id),
            settings: p.settings,
            token_prefix: p.token_prefix,
            suspended: p.suspended,
            created_at: Millis(p.created_at),
            last_used_at: p.last_used_at.map(Millis),
        }
    }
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
    Ok(rows.into_iter().map(Into::into).collect())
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

/// Gives a profile a new token: the old one stops working at once.
#[tauri::command]
#[specta::specta]
pub async fn rotate_agent_token(state: State<'_, AppState>, id: Id) -> CommandResult<FreshToken> {
    let new = NewToken::random();
    let (hash, prefix) = (new.hash, new.prefix);
    let done = state
        .store()?
        .write(move |tx| repo::set_token(tx, id.0, &hash, &prefix))
        .await?;
    found(done)?;
    agents(&state)?.changed().await;
    Ok(FreshToken {
        profile: id,
        token: new.text,
    })
}

/// Removes a profile: its token stops working, its activity stays.
#[tauri::command]
#[specta::specta]
pub async fn revoke_agent_profile(state: State<'_, AppState>, id: Id) -> CommandResult<()> {
    let done = state
        .store()?
        .write(move |tx| repo::revoke(tx, id.0))
        .await?;
    agents(&state)?.changed().await;
    found(done)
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
