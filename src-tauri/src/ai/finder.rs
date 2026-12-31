//! Looks for events in the messages, when the user asks or, if they want it so, by itself.

use std::sync::atomic::{AtomicU32, Ordering};

use flymail_core::settings::MailEvents;
use flymail_mail::compose::plain_text;
use flymail_store::mail::{self as repo, MessageRow, now_ms};
use flymail_store::{found as saved, pim};
use serde::Serialize;
use specta::Type;
use tokio::sync::Mutex;

use super::events::{self, Found, FoundState};
use crate::commands::calendar as calendars;
use crate::commands::mail::{Id, stored_body};
use crate::error::{CommandError, CommandResult, ErrorKind};
use crate::state::AppState;

/// Looks started by the app itself between a restart and the next, so that a flood of messages
/// does not use up the user's plan.
#[cfg(desktop)]
const BY_ITSELF: u32 = 60;
/// Tickets are often in a PDF: more than this is not one.
#[cfg(desktop)]
const PDF: i64 = 3 * 1024 * 1024;

/// What a message holds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct MailFindings {
    /// Somebody looked.
    pub looked: bool,
    /// It is worth looking.
    pub likely: bool,
    pub items: Vec<Found>,
}

/// One at a time: they are slow, and two devices of the same message would do it twice.
static BUSY: Mutex<()> = Mutex::const_new(());

fn missing() -> CommandError {
    CommandError::new(ErrorKind::NotFound, "message not found")
}

pub async fn message(state: &AppState, id: i64) -> CommandResult<MessageRow> {
    state
        .store()?
        .read(move |c| repo::get_message(c, id))
        .await?
        .ok_or_else(missing)
}

/// Its text, whoever wrote it in HTML.
pub async fn text(state: &AppState, m: &MessageRow) -> CommandResult<String> {
    let body = stored_body(state, m).await?;
    Ok(body
        .text_plain
        .filter(|t| !t.trim().is_empty())
        .unwrap_or_else(|| plain_text(body.html_safe.as_deref().unwrap_or_default())))
}

pub fn sender(m: &MessageRow) -> String {
    m.from
        .as_ref()
        .map(|a| match &a.name {
            Some(n) if !n.is_empty() => format!("{n} <{}>", a.email),
            _ => a.email.clone(),
        })
        .unwrap_or_default()
}

/// The findings as the calendar is now: an event may have been added, or deleted, elsewhere.
pub async fn current(state: &AppState, m: &MessageRow) -> CommandResult<MailFindings> {
    let id = m.id;
    let items = state
        .store()?
        .read(move |c| {
            let Some(mut items) = saved::events::<Found>(c, id)? else {
                return Ok(None);
            };
            for f in &mut items {
                let there = match f.event {
                    Some(e) => pim::event(c, e.0)?.map(|_| e.0),
                    None => None,
                };
                let there = match there {
                    None => events::already(c, f)?,
                    there => there,
                };
                f.event = there.map(Id);
                f.state = match (f.state, there) {
                    (_, Some(_)) => FoundState::Added,
                    (FoundState::Added, None) => FoundState::Proposed,
                    (state, None) => state,
                };
            }
            Ok(Some(items))
        })
        .await?;
    let looked = items.is_some();
    Ok(MailFindings {
        looked,
        likely: !looked && !m.has_calendar_invite && {
            // Only if it is here: looking must not download anything.
            let body = state.store()?.read(move |c| repo::get_body(c, id)).await?;
            let body = body.map_or_else(String::new, |b| {
                b.text_plain
                    .filter(|t| !t.trim().is_empty())
                    .unwrap_or_else(|| plain_text(b.html_safe.as_deref().unwrap_or_default()))
            });
            events::likely(&m.subject, &format!("{}\n{body}", m.snippet))
        },
        items: items.unwrap_or_default(),
    })
}

/// The text of the tickets attached to it.
#[cfg(desktop)]
async fn attached(state: &AppState, m: &MessageRow) -> String {
    use flymail_core::mail::AttachmentKind;

    let id = m.id;
    let Ok(store) = state.store() else {
        return String::new();
    };
    let files = store
        .read(move |c| repo::attachments_of(c, id))
        .await
        .unwrap_or_default();
    let mut out = String::new();
    let tickets = files
        .iter()
        .filter(|a| a.kind == AttachmentKind::Pdf && a.size_bytes.unwrap_or(0) <= PDF);
    for file in tickets.take(2) {
        let Ok(bytes) = crate::commands::mail::attachment_bytes(state, file).await else {
            continue;
        };
        if let Some(text) = crate::agents::pdf::text(&bytes).await {
            out.push_str("\n\nAllegato PDF:\n");
            out.extend(text.chars().take(6000));
        }
    }
    out
}

#[cfg(mobile)]
#[allow(clippy::unused_async, reason = "the computers read files")]
async fn attached(_state: &AppState, _m: &MessageRow) -> String {
    String::new()
}

/// Asks the model, keeps what it found and, if the user wants it so, writes it in the calendar.
/// Returns the events just written.
pub async fn look(state: &AppState, m: &MessageRow) -> CommandResult<Vec<Found>> {
    let _one = BUSY.lock().await;
    let body = text(state, m).await?;
    // The words of a ticket come first, those in the small print last.
    let room = if cfg!(mobile) { 5000 } else { 30_000 };
    let mut body: String = body.chars().take(room).collect();
    body.push_str(&attached(state, m).await);
    let from = sender(m);
    let question = events::question(&m.subject, &from, m.received_at, &body);
    let items = events::found(&super::ask(question).await?, m.received_at)?;
    let id = m.id;
    state
        .store()?
        .write(move |tx| saved::save_events(tx, id, &items))
        .await?;
    let settings = state.store()?.read(flymail_store::settings::load).await?;
    let mut added = Vec::new();
    if settings.ai.events == MailEvents::Add {
        for (n, f) in current(state, m).await?.items.iter().enumerate() {
            // What is over does not need to be written.
            if f.state == FoundState::Proposed && f.when.end > now_ms() {
                added.push(add(state, m, n, None).await?);
            }
        }
    }
    Ok(added)
}

/// Writes one of the findings in the calendar.
pub async fn add(
    state: &AppState,
    m: &MessageRow,
    which: usize,
    calendar: Option<i64>,
) -> CommandResult<Found> {
    let mut items = current(state, m).await?.items;
    let f = items.get_mut(which).ok_or_else(missing)?;
    if f.event.is_none() {
        let calendar = match calendar {
            Some(c) => c,
            None => default_calendar(state).await?,
        };
        let fields = events::fields(f, &m.subject, &sender(m));
        let event = calendars::add(state, calendar, fields).await?;
        f.event = Some(Id(event));
        f.state = FoundState::Added;
    }
    let done = f.clone();
    save(state, m.id, items).await?;
    Ok(done)
}

/// Puts a proposal away, or takes it back.
pub async fn dismiss(
    state: &AppState,
    m: &MessageRow,
    which: usize,
    away: bool,
) -> CommandResult<()> {
    let mut items = current(state, m).await?.items;
    let f = items.get_mut(which).ok_or_else(missing)?;
    f.state = if away {
        FoundState::Dismissed
    } else {
        FoundState::Proposed
    };
    save(state, m.id, items).await
}

async fn save(state: &AppState, message: i64, items: Vec<Found>) -> CommandResult<()> {
    state
        .store()?
        .write(move |tx| saved::save_events(tx, message, &items))
        .await?;
    Ok(())
}

/// Where new events go: the user's choice, or the main one of the first account.
pub async fn default_calendar(state: &AppState) -> CommandResult<i64> {
    let (all, settings) = state
        .store()?
        .read(|c| Ok((pim::calendars(c)?, flymail_store::settings::load(c)?)))
        .await?;
    let chosen = settings.calendar.default_calendar;
    let can: Vec<_> = all.iter().filter(|c| !c.read_only).collect();
    can.iter()
        .find(|c| Some(c.id) == chosen)
        .or_else(|| can.iter().find(|c| c.primary))
        .or_else(|| can.first())
        .map(|c| c.id)
        .ok_or_else(|| CommandError::new(ErrorKind::NotFound, "Nessun calendario in cui scrivere"))
}

/// Event `mail-events`: something was found while the user was doing something else.
#[cfg(desktop)]
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct Noticed {
    message_id: i64,
    thread_id: i64,
    /// Just written in the calendar.
    added: Vec<String>,
}

/// Messages just arrived: the ones that may hold an event are looked at, if the user said so.
#[cfg(desktop)]
pub async fn arrived(app: &tauri::AppHandle, messages: Vec<flymail_store::notify::NewMessage>) {
    use tauri::{Emitter as _, Manager as _};

    static DONE: AtomicU32 = AtomicU32::new(0);
    let state = app.state::<AppState>();
    let Ok(store) = state.store() else { return };
    let Ok(settings) = store.read(flymail_store::settings::load).await else {
        return;
    };
    if !settings.ai.claude || !settings.ai.buttons || settings.ai.events == MailEvents::Ask {
        return;
    }
    for new in messages {
        if new.category == flymail_core::mail::Category::Newsletters {
            continue;
        }
        let Ok(m) = message(&state, new.id).await else {
            continue;
        };
        // The text says whether it is worth it: downloading it is what opening it would do.
        let Ok(body) = text(&state, &m).await else {
            continue;
        };
        if m.has_calendar_invite || !events::likely(&m.subject, &body) {
            continue;
        }
        if DONE.fetch_add(1, Ordering::AcqRel) >= BY_ITSELF {
            tracing::info!("enough messages looked at for now");
            return;
        }
        match look(&state, &m).await {
            Ok(added) => {
                let titles: Vec<String> =
                    added.iter().filter_map(|f| f.what.title.clone()).collect();
                if !titles.is_empty() {
                    app.emit(
                        "calendar-changed",
                        crate::sync::AccountEvent {
                            account_id: m.account_id,
                        },
                    )
                    .ok();
                    if let Some(n) = state.notifier.get() {
                        n.written(&titles, m.thread_id).await;
                    }
                }
                let _ = app.emit(
                    "mail-events",
                    Noticed {
                        message_id: m.id,
                        thread_id: m.thread_id,
                        added: titles,
                    },
                );
            }
            Err(e) => {
                tracing::warn!(kind = ?e.kind, why = %e.message, "cannot look for events");
                // The next ones would fail too.
                return;
            }
        }
    }
}
