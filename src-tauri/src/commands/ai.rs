//! What the AI does in the app (`crate::ai`).

use std::sync::Arc;

use chrono::{DateTime, Local};
use flymail_core::pim::EventFields;
use flymail_mail::compose::plain_text;
use flymail_store::compose;
use flymail_store::mail::MessageRow;
use tauri::State;

use super::mail::Id;
use crate::agents::AppRef;
use crate::ai::assistant::{Command, Report, Session, Step};
use crate::ai::day::{self, Brief};
use crate::ai::events::{self, Found};
use crate::ai::finder::{self, MailFindings};
use crate::ai::{self, AiCheck, AiDraft, AiStatus, AiTask, QuickReply, Writing};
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

/// Tries it from beginning to end, for the settings.
#[tauri::command]
#[specta::specta]
pub async fn check_ai(state: State<'_, AppState>) -> CommandResult<AiCheck> {
    allowed(&state).await?;
    Ok(ai::check().await)
}

/// What the model has to know of a message: who, when, what.
async fn told(state: &AppState, id: Id) -> CommandResult<(MessageRow, String, String, String)> {
    let m = finder::message(state, id.0).await?;
    let text = finder::text(state, &m).await?;
    // "Tomorrow" in a message is the day after it was written.
    let date = DateTime::from_timestamp_millis(m.received_at)
        .map(|d| {
            d.with_timezone(&Local)
                .format("%A %Y-%m-%d %H:%M")
                .to_string()
        })
        .unwrap_or_default();
    let from = finder::sender(&m);
    Ok((m, from, date, text))
}

#[tauri::command]
#[specta::specta]
pub async fn summarize_message(state: State<'_, AppState>, id: Id) -> CommandResult<String> {
    allowed(&state).await?;
    let (m, from, date, text) = told(&state, id).await?;
    ai::ask(ai::summary(&m.subject, &from, &date, &text)).await
}

/// The text of a message in Italian.
#[tauri::command]
#[specta::specta]
pub async fn translate_message(state: State<'_, AppState>, id: Id) -> CommandResult<String> {
    allowed(&state).await?;
    let (_, _, _, text) = told(&state, id).await?;
    ai::translate(&text).await
}

/// Three short answers to choose from. `name`: who signs when there is no signature.
#[tauri::command]
#[specta::specta]
pub async fn quick_replies(
    state: State<'_, AppState>,
    id: Id,
    name: Option<String>,
) -> CommandResult<Vec<QuickReply>> {
    allowed(&state).await?;
    let (m, from, date, text) = told(&state, id).await?;
    let question = ai::replies(&m.subject, &from, &date, &text, name.as_deref());
    ai::replies_of(&ai::ask(question).await?)
}

/// The events already found in a message, and whether it is worth looking for them.
#[tauri::command]
#[specta::specta]
pub async fn message_events(state: State<'_, AppState>, id: Id) -> CommandResult<MailFindings> {
    let m = finder::message(&state, id.0).await?;
    finder::current(&state, &m).await
}

/// Looks for events in a message; with the automatic calendar they are also written there.
#[tauri::command]
#[specta::specta]
pub async fn find_events(state: State<'_, AppState>, id: Id) -> CommandResult<MailFindings> {
    allowed(&state).await?;
    let m = finder::message(&state, id.0).await?;
    finder::look(&state, &m).await?;
    finder::current(&state, &m).await
}

/// Writes one of the events of a message in the calendar.
#[tauri::command]
#[specta::specta]
pub async fn add_found_event(
    state: State<'_, AppState>,
    id: Id,
    which: u32,
    calendar: Option<Id>,
) -> CommandResult<Found> {
    let m = finder::message(&state, id.0).await?;
    finder::add(&state, &m, which as usize, calendar.map(|c| c.0)).await
}

/// Puts one of them away, or takes it back.
#[tauri::command]
#[specta::specta]
pub async fn dismiss_found_event(
    state: State<'_, AppState>,
    id: Id,
    which: u32,
    away: bool,
) -> CommandResult<()> {
    let m = finder::message(&state, id.0).await?;
    finder::dismiss(&state, &m, which as usize, away).await
}

/// One of them as the event editor wants it, to change it before saving.
#[tauri::command]
#[specta::specta]
pub async fn found_event_fields(
    state: State<'_, AppState>,
    id: Id,
    which: u32,
) -> CommandResult<EventFields> {
    let m = finder::message(&state, id.0).await?;
    let all = finder::current(&state, &m).await?.items;
    let f = all.get(which as usize).ok_or_else(|| missing("event"))?;
    Ok(events::fields(f, &m.subject, &finder::sender(&m)))
}

/// What matters today; `None` if there is nothing to talk about.
#[tauri::command]
#[specta::specta]
pub async fn day_brief(state: State<'_, AppState>) -> CommandResult<Option<Brief>> {
    allowed(&state).await?;
    let material = day::material(state.store()?).await?;
    if material.is_empty() {
        return Ok(None);
    }
    let answer = ai::ask(day::question(&material)).await?;
    day::brief(&answer, &material).map(Some)
}

fn session(state: &AppState) -> std::sync::MutexGuard<'_, Option<Arc<Session>>> {
    state
        .assistant
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Runs a command in the user's words. The one before it, if it is still going, stops.
#[tauri::command]
#[specta::specta]
pub async fn ask_assistant(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    command: Command,
) -> CommandResult<Report> {
    allowed(&state).await?;
    if command.text.trim().is_empty() {
        return Err(CommandError::new(ErrorKind::Invalid, "empty command"));
    }
    let new = Session::new(AppRef::App(app), command.autonomy);
    if let Some(old) = session(&state).replace(new.clone()) {
        old.cancel.cancel();
    }
    new.ask(&command).await
}

/// Does what the last command prepared, but for the steps the user took away.
#[tauri::command]
#[specta::specta]
pub async fn start_assistant(
    state: State<'_, AppState>,
    steps: Vec<Id>,
) -> CommandResult<Vec<Step>> {
    let current = session(&state).clone();
    let current = current.ok_or_else(|| missing("command"))?;
    Ok(current.start(&steps).await)
}

/// The user closed the window, or changed their mind.
#[tauri::command]
#[specta::specta]
pub fn stop_assistant(state: State<'_, AppState>) {
    if let Some(old) = session(&state).take() {
        old.cancel.cancel();
    }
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
