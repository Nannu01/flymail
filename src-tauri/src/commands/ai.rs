//! Summaries and help with writing (`crate::ai`).

use chrono::{DateTime, Local};
use flymail_mail::compose::plain_text;
use flymail_store::{compose, mail};
use tauri::State;

use super::mail::{Id, stored_body};
use crate::ai::{self, AiDraft, AiStatus, AiTask, Writing};
use crate::error::{CommandError, CommandResult, ErrorKind};
use crate::state::AppState;

fn missing(what: &str) -> CommandError {
    CommandError::new(ErrorKind::NotFound, format!("{what} not found"))
}

/// On a computer the text leaves for Anthropic: only after the user has said yes.
async fn allowed(state: &AppState) -> CommandResult<()> {
    if cfg!(mobile) {
        return Ok(());
    }
    let settings = state.store()?.read(flymail_store::settings::load).await?;
    if settings.ai.claude {
        Ok(())
    } else {
        Err(CommandError::new(
            ErrorKind::AiNotAllowed,
            "the user has not allowed it",
        ))
    }
}

#[tauri::command]
#[specta::specta]
pub async fn ai_status() -> CommandResult<AiStatus> {
    ai::status().await
}

/// Starts to download the model of the phone; [`ai_status`] says how it goes.
#[tauri::command]
#[specta::specta]
pub async fn prepare_ai() -> CommandResult<()> {
    ai::prepare().await
}

#[tauri::command]
#[specta::specta]
pub async fn summarize_message(state: State<'_, AppState>, id: Id) -> CommandResult<String> {
    allowed(&state).await?;
    let m = state
        .store()?
        .read(move |c| mail::get_message(c, id.0))
        .await?
        .ok_or_else(|| missing("message"))?;
    let body = stored_body(&state, &m).await?;
    let text = body
        .text_plain
        .filter(|t| !t.trim().is_empty())
        .unwrap_or_else(|| plain_text(body.html_safe.as_deref().unwrap_or_default()));
    let from = m
        .from
        .as_ref()
        .map(|a| a.name.clone().unwrap_or_else(|| a.email.clone()))
        .unwrap_or_default();
    // "Tomorrow" in a message is the day after it was written.
    let date = DateTime::from_timestamp_millis(m.received_at)
        .map(|d| d.with_timezone(&Local).format("%Y-%m-%d %H:%M").to_string())
        .unwrap_or_default();
    ai::ask(ai::summary(&m.subject, &from, &date, &text)).await
}

/// Writes or rewrites the text of a draft. `text` is what the user wrote so far, `name` who
/// signs when there is no signature. Nothing is saved: the user decides what to keep.
#[tauri::command]
#[specta::specta]
pub async fn write_with_ai(
    state: State<'_, AppState>,
    draft: Id,
    task: AiTask,
    wish: String,
    text: String,
    name: Option<String>,
) -> CommandResult<AiDraft> {
    allowed(&state).await?;
    let d = state
        .store()?
        .read(move |c| compose::get_draft(c, draft.0))
        .await?
        .ok_or_else(|| missing("draft"))?;
    let question = ai::writing(
        task,
        &wish,
        &Writing {
            subject: d.subject,
            to: d
                .to
                .into_iter()
                .map(|a| a.name.unwrap_or(a.email))
                .collect(),
            text,
            quote: plain_text(&d.quote_html),
            name,
        },
    );
    Ok(ai::draft_of(&ai::ask(question).await?))
}
