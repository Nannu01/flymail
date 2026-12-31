//! Looks for events in the messages, when the user asks or, if they want it so, by itself.

use std::collections::{HashMap, HashSet};
use std::sync::PoisonError;
use std::time::Duration;

use flymail_core::settings::{AiSettings, Archive, MailEvents};
use flymail_mail::compose::plain_text;
use flymail_store::mail::{self as repo, MessageRow, now_ms};
use flymail_store::rusqlite::Connection;
use flymail_store::{StoreError, devices as shared, found as saved, pim};
use serde::Serialize;
use specta::Type;
use tauri::{Emitter as _, Manager as _};
use tokio::sync::{Mutex, Notify};
use tokio::time::Instant;

use super::events::{self, Found, FoundKind, FoundState, Letter};
use crate::commands::calendar as calendars;
use crate::commands::mail::{Id, stored_body};
use crate::error::{CommandError, CommandResult, ErrorKind};
use crate::state::AppState;

/// Looks the app starts by itself in a day, so that a flood of messages does not use up the
/// user's plan.
const BY_ITSELF: u32 = 80;
/// Corrections of the user told to the model.
const LESSONS: u32 = 12;
/// These come first, one by one; what is older is read later, many together.
const RECENT: i64 = 14 * DAY;
const DAY: i64 = 24 * 3_600_000;
/// Questions about the older messages in a day, without hurry, and the time between them.
const OLDER: u32 = 200;
const CALM: Duration = Duration::from_secs(120);
/// Older messages in one question, and the characters of each. A phone has room for one.
const TOGETHER: usize = if cfg!(mobile) { 1 } else { 8 };
const EACH: usize = 3500;
/// How many are looked at before going back to the new ones.
const AT_A_TIME: u32 = 100;
/// A body this old, downloaded only to be read, is not kept whole.
const KEPT: i64 = 60 * DAY;
/// A device that says nothing for this long does not read any more.
const LEFT: i64 = DAY;
/// How often who reads says so.
const AGAIN: i64 = 6 * 3_600_000;
/// How long the others wait for what it finds in a new message.
const LEAD: i64 = 5 * 60_000;
/// Between two rounds when nothing calls: on a phone it only works while the user is there.
const ROUND: Duration = Duration::from_secs(if cfg!(mobile) { 15 } else { 60 });
/// After an answer that would be the same for the next message.
const REST: Duration = Duration::from_secs(600);
/// After the limits were reached: they last hours.
const LIMIT: Duration = Duration::from_secs(1800);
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
    look_as(state, m, false).await
}

/// `alone`: nobody asked for it, and only what is inside this device may answer.
async fn look_as(state: &AppState, m: &MessageRow, alone: bool) -> CommandResult<Vec<Found>> {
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
    let small = super::small() || (alone && cfg!(mobile));
    let room = if small { 5000 } else { 30_000 };
    let mut body: String = body.chars().take(room).collect();
    body.push_str(&attached(state, m).await);
    let question = events::question(
        &m.subject,
        &sender(m),
        m.received_at,
        &body,
        &lessons(state).await?,
    );
    let answer = if alone {
        super::ask_here(question).await?
    } else {
        super::ask(question).await?
    };
    let items = events::found(&answer, m.received_at)?;
    save(state, id, items, false).await?;
    write_down(state, m).await
}

async fn lessons(state: &AppState) -> CommandResult<String> {
    Ok(state
        .store()?
        .read(|c| Ok(events::lessons(&saved::corrected(c, LESSONS)?)))
        .await?)
}

/// Puts what was just found in the calendar, if the user wants it so.
async fn write_down(state: &AppState, m: &MessageRow) -> CommandResult<Vec<Found>> {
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
    save(state, m.id, items, false).await?;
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
    save(state, m.id, items, true).await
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
    save(state, m.id, items, true).await?;
    Ok(now)
}

/// `sure`: the user said so.
async fn save(state: &AppState, message: i64, items: Vec<Found>, sure: bool) -> CommandResult<()> {
    state
        .store()?
        .write(move |tx| saved::save_events(tx, message, &items, sure))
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
    /// Without an answer, and it was their fault.
    nothing: HashSet<i64>,
    /// Older ones that could not be downloaded.
    skipped: HashSet<i64>,
    /// How many times one of the older ones had no answer.
    trouble: HashMap<i64, u8>,
    day: i64,
    /// New messages read today.
    done: u32,
    /// Questions about the older ones today, and when the next can be.
    older: u32,
    next: Option<Instant>,
    /// Accounts that did not answer, and when.
    offline: HashMap<i64, Instant>,
}

impl Rounds {
    fn today(&mut self) {
        let today = now_ms() / DAY;
        if self.day != today {
            (self.day, self.done, self.older) = (today, 0, 0);
        }
    }
}

/// Why the older messages are waiting, for the settings; `None` while they are being read.
static PAUSE: std::sync::Mutex<Option<(ReadingState, i64)>> = std::sync::Mutex::new(None);

fn pause(why: Option<(ReadingState, i64)>) {
    *PAUSE.lock().unwrap_or_else(PoisonError::into_inner) = why;
}

/// How the first reading of all the mail goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum ReadingState {
    /// The user does not want it, or has not turned the reading on.
    Off,
    Reading,
    /// Enough for today: it goes on tomorrow.
    Tomorrow,
    /// The limits of the plan, or of the phone, are reached.
    Limit,
    /// The last question had no answer.
    Trouble,
    /// Another device does it.
    Elsewhere,
    /// Nothing here can.
    Missing,
    Done,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct AiProgress {
    pub state: ReadingState,
    pub total: u32,
    pub looked: u32,
    /// When it starts again (milliseconds).
    #[specta(type = Option<specta_typescript::Number>)]
    pub until: Option<i64>,
    /// Id of the device that does it.
    pub device: Option<String>,
}

pub async fn progress(state: &AppState) -> CommandResult<AiProgress> {
    let ((total, looked), ai, reader) = state
        .store()?
        .read(|c| {
            Ok((
                saved::progress(c)?,
                flymail_store::settings::load(c)?.ai,
                elsewhere(c)?,
            ))
        })
        .await?;
    let paused = *PAUSE.lock().unwrap_or_else(PoisonError::into_inner);
    let (now, until) = if !by_itself(ai) || ai.archive == Archive::Off {
        (ReadingState::Off, None)
    } else if looked >= total {
        (ReadingState::Done, None)
    } else if reader.is_some() {
        (ReadingState::Elsewhere, None)
    } else if cfg!(mobile) && !super::here().await {
        (ReadingState::Missing, None)
    } else if let Some((why, until)) = paused.filter(|(_, until)| *until > now_ms()) {
        (why, Some(until))
    } else {
        (ReadingState::Reading, None)
    };
    Ok(AiProgress {
        state: now,
        total: u32::try_from(total).unwrap_or(u32::MAX),
        looked: u32::try_from(looked).unwrap_or(u32::MAX),
        until,
        device: reader.filter(|_| now == ReadingState::Elsewhere),
    })
}

/// The other device that reads the mail, if there is one and it was here lately.
fn elsewhere(c: &Connection) -> Result<Option<String>, StoreError> {
    let Some(me) = shared::state(c, shared::DEVICE)? else {
        return Ok(None);
    };
    Ok(shared::reader(c)?
        .filter(|(device, at)| *device != me && now_ms() - at < LEFT)
        .map(|(device, _)| device))
}

/// Says to the other devices that this computer reads, and says it again now and then.
async fn take_charge(state: &AppState) -> CommandResult<()> {
    if cfg!(mobile) {
        return Ok(());
    }
    state
        .store()?
        .write(|tx| {
            let Some(me) = shared::state(tx, shared::DEVICE)? else {
                return Ok(());
            };
            let said = shared::reader(tx)?
                .is_some_and(|(device, at)| device == me && now_ms() - at < AGAIN);
            if !said {
                shared::set_reader(tx, &me)?;
            }
            Ok(())
        })
        .await?;
    Ok(())
}

/// Looks at the messages as they arrive, before anybody opens them, then at all the others, once.
/// It never ends.
pub async fn run(app: tauri::AppHandle) {
    let mut rounds = Rounds::default();
    // The first sync has better things to do.
    tokio::time::sleep(Duration::from_secs(8)).await;
    loop {
        match round(&app, &mut rounds).await {
            Ok(rest) => {
                let _ = tokio::time::timeout(rest, WAKE.notified()).await;
            }
            Err(e) => {
                tracing::warn!(kind = ?e.kind, why = %e.message, "cannot look for events");
                let (rest, why) = if e.kind == ErrorKind::AiBusy {
                    (LIMIT, ReadingState::Limit)
                } else {
                    (REST, ReadingState::Trouble)
                };
                let ms = i64::try_from(rest.as_millis()).unwrap_or(0);
                pause(Some((why, now_ms() + ms)));
                tokio::time::sleep(rest).await;
            }
        }
    }
}

/// Returns how long to rest before the next.
async fn round(app: &tauri::AppHandle, rounds: &mut Rounds) -> CommandResult<Duration> {
    let state = app.state::<AppState>();
    let store = state.store()?;
    // What the other devices have already read must not be read again.
    if store.write(saved::absorb).await? > 0 {
        app.emit("mail-found", ()).ok();
    }
    let (ai, other) = store
        .read(|c| Ok((flymail_store::settings::load(c)?.ai, elsewhere(c)?)))
        .await?;
    if !by_itself(ai) || (cfg!(mobile) && !super::here().await) {
        return Ok(ROUND);
    }
    let after = now_ms() - RECENT;
    // Who reads for all has the time to say what it found.
    let before = if other.is_some() {
        now_ms() - LEAD
    } else {
        i64::MAX
    };
    let waiting = store
        .read(move |c| saved::to_look_at(c, after, before))
        .await?;
    // Without an answer. One alone is its own fault, several in a row are not.
    let mut failed = Vec::new();
    for id in waiting {
        if rounds.nothing.contains(&id) {
            continue;
        }
        // The model of a phone does not work for an app in the background.
        if cfg!(mobile) && !crate::sync::window_active(app) {
            return Ok(ROUND);
        }
        // The user may have changed their mind, or deleted it, in the meantime.
        let ai = store.read(flymail_store::settings::load).await?.ai;
        if !by_itself(ai) {
            return Ok(ROUND);
        }
        super::choose(ai);
        let Ok(m) = message(&state, id).await else {
            continue;
        };
        // The text says whether it is worth it: downloading it is what opening it would do.
        // Without a connection the others would fail too.
        let Ok(body) = text(&state, &m).await else {
            return Ok(ROUND);
        };
        if !events::likely(&m.subject, &body) {
            save(&state, id, vec![], false).await?;
            continue;
        }
        rounds.today();
        if rounds.done >= BY_ITSELF {
            // Together with the older ones they weigh less.
            break;
        }
        rounds.done += 1;
        match look_as(&state, &m, true).await {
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
    if ai.archive == Archive::Off || other.is_some() {
        return Ok(ROUND);
    }
    take_charge(&state).await?;
    older(app, &state, rounds, ai).await
}

/// Reads some of the messages nobody has read yet, whatever their age and wherever they are.
async fn older(
    app: &tauri::AppHandle,
    state: &AppState,
    rounds: &mut Rounds,
    ai: AiSettings,
) -> CommandResult<Duration> {
    rounds.today();
    let calm = ai.archive == Archive::Calm;
    if calm && rounds.older >= OLDER {
        pause(Some((ReadingState::Tomorrow, (rounds.day + 1) * DAY)));
        return Ok(ROUND);
    }
    if let Some(next) = rounds.next.filter(|n| calm && *n > Instant::now()) {
        return Ok(next.duration_since(Instant::now()).min(ROUND));
    }
    pause(None);
    rounds.offline.retain(|_, at| at.elapsed() < REST);
    let mail = state.mail()?;
    let accounts: Vec<i64> = state
        .store()?
        .read(repo::list_accounts)
        .await?
        .iter()
        .map(|a| a.id)
        .filter(|id| mail.provider(*id).is_some() && !rounds.offline.contains_key(id))
        .collect();
    let most = AT_A_TIME + u32::try_from(rounds.skipped.len()).unwrap_or(0);
    let mut ids = state
        .store()?
        .read(move |c| saved::unread_by_ai(c, &accounts, most))
        .await?;
    ids.retain(|id| !rounds.skipped.contains(id));
    ids.truncate(AT_A_TIME as usize);
    if ids.is_empty() {
        return Ok(ROUND);
    }
    let more = ids.len() == AT_A_TIME as usize;
    let Some(all) = gather(app, state, rounds, ids).await? else {
        return Ok(ROUND);
    };
    if all.is_empty() {
        // Nothing to ask, but there may be more behind.
        return Ok(if more { Duration::from_secs(1) } else { ROUND });
    }
    rounds.older += 1;
    rounds.next = Some(Instant::now() + CALM);
    let read = if TOGETHER == 1 {
        Err(super::failed("one at a time"))
    } else {
        ask_many(state, &all).await
    };
    match read {
        Ok(()) => {
            for (m, _) in &all {
                let added = write_down(state, m).await?;
                tell(app, m, &added).await;
            }
        }
        // One of them alone may be what the model cannot take.
        Err(e) if e.kind == ErrorKind::AiFailed => {
            for (m, _) in &all {
                match look_as(state, m, true).await {
                    Ok(added) => tell(app, m, &added).await,
                    Err(e) if e.kind == ErrorKind::AiFailed => {
                        *trouble(rounds, m.id) += 1;
                        if *trouble(rounds, m.id) < 2 {
                            return Err(e);
                        }
                        save(state, m.id, vec![], false).await?;
                    }
                    Err(e) => return Err(e),
                }
            }
        }
        Err(e) => return Err(e),
    }
    Ok(if calm { CALM } else { Duration::from_secs(1) })
}

/// The next messages worth a question; those with nothing to find are settled here, for free.
/// `None` if the phone went to something else.
async fn gather(
    app: &tauri::AppHandle,
    state: &AppState,
    rounds: &mut Rounds,
    ids: Vec<i64>,
) -> CommandResult<Option<Vec<(MessageRow, Letter)>>> {
    let mut all: Vec<(MessageRow, Letter)> = Vec::new();
    let mut failures: HashMap<i64, u8> = HashMap::new();
    for id in ids {
        if cfg!(mobile) && !crate::sync::window_active(app) {
            return Ok(None);
        }
        let Ok(m) = message(state, id).await else {
            continue;
        };
        if rounds.offline.contains_key(&m.account_id) {
            continue;
        }
        let body = match once(state, &m).await {
            Ok(body) => body,
            // Gone from the server: there is nothing to wait for.
            Err(e) if e.kind == ErrorKind::NotFound || gone(state, id).await => {
                save(state, id, vec![], false).await?;
                continue;
            }
            // This one now, or its whole account: another may answer.
            Err(e) => {
                tracing::debug!(error = %e, "an older message cannot be read now");
                rounds.skipped.insert(id);
                let account = m.account_id;
                let many = failures.entry(account).or_insert(0);
                *many += 1;
                if *many >= 3 {
                    rounds.offline.insert(account, Instant::now());
                }
                continue;
            }
        };
        failures.remove(&m.account_id);
        if !events::likely(&m.subject, &body) {
            save(state, id, vec![], false).await?;
            continue;
        }
        let letter = Letter {
            subject: m.subject.clone(),
            from: sender(&m),
            at: m.received_at,
            body: body.chars().take(EACH).collect(),
        };
        all.push((m, letter));
        if all.len() >= TOGETHER {
            break;
        }
    }
    Ok(Some(all))
}

fn trouble(rounds: &mut Rounds, id: i64) -> &mut u8 {
    rounds.trouble.entry(id).or_default()
}

async fn ask_many(state: &AppState, all: &[(MessageRow, Letter)]) -> CommandResult<()> {
    let _one = BUSY.lock().await;
    let letters: Vec<Letter> = all.iter().map(|(_, l)| l.clone()).collect();
    let question = events::many(&letters, &lessons(state).await?);
    let answer = super::ask_here(question).await?;
    let found = events::found_in(&answer, &letters)?;
    for ((m, _), items) in all.iter().zip(found) {
        save(state, m.id, items, false).await?;
    }
    Ok(())
}

/// The server said that the message is not there any more.
async fn gone(state: &AppState, id: i64) -> bool {
    message(state, id)
        .await
        .is_ok_and(|m| m.body_state == "error")
}

/// The text of an older message. If it has to be downloaded for this, only its words are kept.
async fn once(state: &AppState, m: &MessageRow) -> CommandResult<String> {
    let id = m.id;
    let store = state.store()?;
    let there = store.read(move |c| repo::get_body(c, id)).await?;
    let words = |b: repo::StoredBody| {
        b.text_plain
            .filter(|t| !t.trim().is_empty())
            .unwrap_or_else(|| plain_text(b.html_safe.as_deref().unwrap_or_default()))
    };
    if let Some(body) = there {
        return Ok(words(body));
    }
    let provider = state
        .mail()?
        .provider(m.account_id)
        .ok_or_else(|| CommandError::new(ErrorKind::AccountUnavailable, "account offline"))?;
    // Not `interactive`: what the user is doing comes first.
    provider.load_body(id).await?;
    let body = store
        .read(move |c| repo::get_body(c, id))
        .await?
        .ok_or_else(missing)?;
    let text = words(body);
    if m.received_at < now_ms() - KEPT {
        let kept = text.clone();
        store.write(move |tx| saved::lighten(tx, id, &kept)).await?;
    }
    Ok(text)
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
