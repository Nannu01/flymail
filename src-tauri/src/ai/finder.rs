//! Looks for events in the messages, when the user asks or, if they want it so, by itself.

use std::collections::HashSet;
use std::time::Duration;

use flymail_core::settings::{AiSettings, MailEvents};
use flymail_mail::compose::plain_text;
use flymail_store::mail::{self as repo, MessageRow, now_ms};
use flymail_store::{found as saved, pim};
use serde::Serialize;
use specta::Type;
use tauri::{Emitter as _, Manager as _};
use tokio::sync::{Mutex, Notify};

use super::events::{self, Found, FoundKind, FoundState};
use crate::commands::calendar as calendars;
use crate::commands::mail::{Id, stored_body};
use crate::error::{CommandError, CommandResult, ErrorKind};
use crate::state::AppState;

/// Looks the app starts by itself in a day, so that a flood of messages does not use up the
/// user's plan.
const BY_ITSELF: u32 = 80;
/// Corrections of the user told to the model.
const LESSONS: u32 = 12;
/// How far back it goes: what is older is mostly over.
const RECENT: i64 = 14 * 24 * 3_600_000;
/// Between two rounds when nothing calls: on a phone it only works while the user is there.
const ROUND: Duration = Duration::from_secs(if cfg!(mobile) { 15 } else { 60 });
/// After an answer that would be the same for the next message.
const REST: Duration = Duration::from_secs(600);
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
                    (FoundState::Done, _) => FoundState::Done,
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
    let (id, asked) = (m.id, now_ms());
    let _one = BUSY.lock().await;
    // While this one waited, somebody else did it.
    let last = state
        .store()?
        .read(move |c| saved::looked_at(c, id))
        .await?;
    if last.is_some_and(|at| at >= asked) {
        return Ok(vec![]);
    }
    let body = text(state, m).await?;
    // The words of a ticket come first, those in the small print last.
    let room = if cfg!(mobile) { 5000 } else { 30_000 };
    let mut body: String = body.chars().take(room).collect();
    body.push_str(&attached(state, m).await);
    let from = sender(m);
    let lessons = state
        .store()?
        .read(|c| Ok(events::lessons(&saved::corrected(c, LESSONS)?)))
        .await?;
    let question = events::question(&m.subject, &from, m.received_at, &body, &lessons);
    let items = events::found(&super::ask(question).await?, m.received_at)?;
    state
        .store()?
        .write(move |tx| saved::save_events(tx, id, &items))
        .await?;
    let settings = state.store()?.read(flymail_store::settings::load).await?;
    let mut added = Vec::new();
    if settings.ai.events == MailEvents::Add {
        for (n, f) in current(state, m).await?.items.iter().enumerate() {
            // What is over does not need to be written, nor what has no day.
            let ahead = !f.what.done
                // Dinner comes in half an hour.
                && f.what.kind != events::FoundKind::Delivery
                && f.when.as_ref().is_some_and(|w| w.end > now_ms());
            if f.state == FoundState::Proposed && ahead {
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
    if f.when.is_none() {
        return Err(CommandError::new(ErrorKind::Invalid, "no day"));
    }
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

/// Puts a proposal away, says it is done, or takes it back.
pub async fn mark(
    state: &AppState,
    m: &MessageRow,
    which: usize,
    as_: FoundState,
) -> CommandResult<()> {
    let mut items = current(state, m).await?.items;
    items.get_mut(which).ok_or_else(missing)?.mark(as_);
    save(state, m.id, items).await
}

/// The user says what it is; the messages like this one will be read better.
pub async fn change(
    state: &AppState,
    m: &MessageRow,
    which: usize,
    kind: FoundKind,
) -> CommandResult<Found> {
    let mut items = current(state, m).await?.items;
    let f = items.get_mut(which).ok_or_else(missing)?;
    f.change(kind, m.received_at);
    let now = f.clone();
    save(state, m.id, items).await?;
    Ok(now)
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
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct Noticed {
    message_id: i64,
    thread_id: i64,
    /// Just written in the calendar.
    added: Vec<String>,
}

static WAKE: Notify = Notify::const_new();

/// There may be something new to look at: a message, or another choice of the user.
pub fn wake() {
    WAKE.notify_one();
}

fn by_itself(ai: AiSettings) -> bool {
    ai.buttons && ai.events != MailEvents::Ask && (ai.claude || cfg!(mobile))
}

/// What the rounds remember, until the app closes.
#[derive(Default)]
struct Rounds {
    /// Looked at from here, without asking the model: there was nothing to ask about.
    nothing: HashSet<i64>,
    day: i64,
    done: u32,
}

/// Looks at the messages as they arrive, before anybody opens them, and at the recent ones that
/// were there already. It never ends.
pub async fn run(app: tauri::AppHandle) {
    let mut rounds = Rounds::default();
    // The first sync has better things to do.
    tokio::time::sleep(Duration::from_secs(8)).await;
    loop {
        let rest = match round(&app, &mut rounds).await {
            Ok(()) => ROUND,
            Err(e) => {
                tracing::warn!(kind = ?e.kind, why = %e.message, "cannot look for events");
                REST
            }
        };
        if rest == ROUND {
            let _ = tokio::time::timeout(rest, WAKE.notified()).await;
        } else {
            tokio::time::sleep(rest).await;
        }
    }
}

async fn round(app: &tauri::AppHandle, rounds: &mut Rounds) -> CommandResult<()> {
    let state = app.state::<AppState>();
    let store = state.store()?;
    let after = now_ms() - RECENT;
    let waiting = store
        .read(move |c| {
            if by_itself(flymail_store::settings::load(c)?.ai) {
                saved::to_look_at(c, after)
            } else {
                Ok(vec![])
            }
        })
        .await?;
    // Without an answer. One alone is its own fault, several in a row are not.
    let mut failed = Vec::new();
    for id in waiting {
        if rounds.nothing.contains(&id) {
            continue;
        }
        // The model of a phone does not work for an app in the background.
        if cfg!(mobile) && !crate::sync::window_active(app) {
            return Ok(());
        }
        // The user may have changed their mind, or deleted it, in the meantime.
        let ai = store.read(flymail_store::settings::load).await?.ai;
        if !by_itself(ai) {
            return Ok(());
        }
        super::choose(ai);
        let Ok(m) = message(&state, id).await else {
            continue;
        };
        // The text says whether it is worth it: downloading it is what opening it would do.
        // Without a connection the others would fail too.
        let Ok(body) = text(&state, &m).await else {
            return Ok(());
        };
        if !events::likely(&m.subject, &body) {
            rounds.nothing.insert(id);
            continue;
        }
        let today = now_ms() / (24 * 3_600_000);
        if rounds.day != today {
            (rounds.day, rounds.done) = (today, 0);
        }
        if rounds.done >= BY_ITSELF {
            return Ok(());
        }
        rounds.done += 1;
        match look(&state, &m).await {
            Ok(added) => {
                rounds.nothing.extend(failed.drain(..));
                tell(app, &m, &added).await;
            }
            Err(e) if e.kind == ErrorKind::AiFailed && failed.len() < 2 => {
                tracing::info!(why = %e.message, "no events out of a message");
                failed.push(id);
            }
            Err(e) => return Err(e),
        }
    }
    rounds.nothing.extend(failed);
    Ok(())
}

async fn tell(app: &tauri::AppHandle, m: &MessageRow, added: &[Found]) {
    let titles: Vec<String> = added.iter().filter_map(|f| f.what.title.clone()).collect();
    if !titles.is_empty() {
        let changed = crate::sync::AccountEvent {
            account_id: m.account_id,
        };
        app.emit("calendar-changed", changed).ok();
        if let Some(n) = app.state::<AppState>().notifier.get() {
            n.written(&titles, m.thread_id).await;
        }
    }
    let noticed = Noticed {
        message_id: m.id,
        thread_id: m.thread_id,
        added: titles,
    };
    app.emit("mail-events", noticed).ok();
}
