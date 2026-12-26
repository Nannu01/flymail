//! Calendars, events and invitations (`docs/UI_SPEC.md` §10).

use std::collections::HashMap;

use flymail_calendar::ics::{self, Method};
use flymail_calendar::{EditError, edit, recur};
use flymail_core::mail::{Address, AttachmentKind};
use flymail_core::pim::{Answer, Call, EventFields, EventStatus, Scope};
use flymail_mail::compose as mime;
use flymail_store::compose::{self as drafts, DraftRow, File};
use flymail_store::mail as repo;
use flymail_store::pim::{self, CalendarRow, EventRow};
use flymail_store::rusqlite::{Connection, Transaction};
use flymail_store::servers::{self, DavUrls};
use flymail_store::{Store, StoreError, ops};
use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::State;
use url::Url;

use super::compose::Millis;
use super::mail::{Id, attachment_bytes};
use crate::error::{CommandError, CommandResult, ErrorKind};
use crate::pim::{Kind, PimStatus};
use crate::state::AppState;
use crate::sync::load_passwords;

/// Longest stretch of time shown at once, and the most events in it.
const MAX_RANGE: i64 = 400 * 86_400_000;
const MAX_SHOWN: usize = 5000;
/// Calendar files larger than this are not invitations.
const MAX_INVITE: usize = 1024 * 1024;

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
#[allow(clippy::struct_excessive_bools, reason = "independent facts about it")]
pub struct Calendar {
    pub id: Id,
    pub account_id: Id,
    pub name: String,
    /// `#rrggbb`, or none to use the account's.
    pub color: Option<String>,
    pub primary: bool,
    pub read_only: bool,
    pub visible: bool,
    /// The server itself writes to the guests of its events.
    pub schedules: bool,
}

impl From<CalendarRow> for Calendar {
    fn from(c: CalendarRow) -> Self {
        Self {
            id: Id(c.id),
            account_id: Id(c.account_id),
            name: c.name,
            color: c.color,
            primary: c.primary,
            read_only: c.read_only,
            visible: c.visible,
            schedules: c.schedules,
        }
    }
}

/// An event, or one occurrence of a repeating one, as calendars show it.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Occurrence {
    pub id: Id,
    /// Which occurrence, by when it was planned; `null` if the event does not repeat.
    pub at: Option<Millis>,
    pub calendar_id: Id,
    pub summary: String,
    pub location: String,
    pub start: Millis,
    pub end: Millis,
    pub all_day: bool,
    pub status: EventStatus,
    pub my_answer: Option<Answer>,
    pub busy: bool,
    pub guests: u32,
    pub conference_url: Option<String>,
    /// The user may move it.
    pub editable: bool,
}

/// Everything about an event.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct EventDetail {
    pub id: Id,
    pub at: Option<Millis>,
    pub calendar_id: Id,
    pub fields: EventFields,
    pub status: EventStatus,
    pub organizer: Option<Address>,
    pub my_answer: Option<Answer>,
    pub conference_url: Option<String>,
    /// The user may change it: it is theirs, in a calendar they can write.
    pub editable: bool,
}

/// What an invitation found in a message says.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum InviteKind {
    Request,
    Cancel,
    /// A guest's answer to an event of the user's.
    Reply,
    /// An event to look at, or to add.
    Publish,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Invite {
    pub kind: InviteKind,
    pub fields: EventFields,
    pub organizer: Option<Address>,
    pub my_answer: Option<Answer>,
    pub conference_url: Option<String>,
    /// The same event in the user's calendars.
    pub event: Option<Id>,
    pub event_at: Option<Millis>,
    /// What else the user has at that time.
    pub conflicts: Vec<Occurrence>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct DavServers {
    pub calendars: String,
    pub contacts: String,
}

impl From<EditError> for CommandError {
    fn from(e: EditError) -> Self {
        match e {
            EditError::Store(e) => e.into(),
            EditError::Gone => Self::new(ErrorKind::NotFound, "Non c'è più: è stato eliminato"),
            EditError::ReadOnly => Self::new(ErrorKind::Invalid, "Si può solo leggere"),
            EditError::Backwards => {
                Self::new(ErrorKind::Invalid, "L'evento finisce prima di iniziare")
            }
            EditError::NoMeet => Self::new(
                ErrorKind::Invalid,
                "Google Meet si può creare solo nei calendari di Google",
            ),
        }
    }
}

pub(crate) async fn edit<T: Send + 'static>(
    store: &Store,
    f: impl FnOnce(&Transaction<'_>) -> Result<T, EditError> + Send + 'static,
) -> CommandResult<T> {
    Ok(try_edit(store, f).await?)
}

/// Runs a change that can be refused: what it wrote before is taken back.
pub(crate) async fn try_edit<T: Send + 'static>(
    store: &Store,
    f: impl FnOnce(&Transaction<'_>) -> Result<T, EditError> + Send + 'static,
) -> Result<T, EditError> {
    let (tx, rx) = std::sync::mpsc::channel();
    let done = store
        .write(move |t| {
            f(t).map_err(|e| match e {
                EditError::Store(e) => e,
                other => {
                    let _ = tx.send(other);
                    StoreError::Cancelled
                }
            })
        })
        .await;
    match (done, rx.try_recv()) {
        (Ok(v), _) => Ok(v),
        (Err(_), Ok(e)) => Err(e),
        (Err(e), _) => Err(e.into()),
    }
}

pub(crate) fn account_of(conn: &Connection, calendar: i64) -> Result<Address, EditError> {
    let c = pim::calendar(conn, calendar)?.ok_or(EditError::Gone)?;
    let a = repo::get_account(conn, c.account_id)?.ok_or(EditError::Gone)?;
    Ok(Address {
        name: Some(a.display_name).filter(|n| !n.contains('@')),
        email: a.email,
    })
}

/// Guests may answer; only who organizes an event changes it. Shared Google calendars
/// organize their own.
pub(crate) fn editable(c: &CalendarRow, organizer: Option<&Address>, me: &str) -> bool {
    !c.read_only
        && organizer.is_none_or(|o| {
            o.email.eq_ignore_ascii_case(me) || o.email.eq_ignore_ascii_case(&c.remote_id)
        })
}

/// Every occurrence in a stretch of time: the series unrolled, without the occurrences that
/// have a record of their own.
pub(crate) fn occurrences(
    conn: &Connection,
    from: i64,
    to: i64,
) -> Result<Vec<Occurrence>, StoreError> {
    let calendars = pim::calendars(conn)?;
    let accounts = repo::list_accounts(conn)?;
    let changed = pim::exceptions(conn)?;
    let mut out = Vec::new();
    for e in pim::events_between(conn, from, to)? {
        let Some(c) = calendars.iter().find(|c| c.id == e.calendar_id) else {
            continue;
        };
        let me = accounts
            .iter()
            .find(|a| a.id == c.account_id)
            .map_or("", |a| a.email.as_str());
        let r = &e.record;
        let f = &r.fields;
        let length = f.when.end - f.when.start;
        let mut show = |start: i64, at: Option<i64>| {
            out.push(Occurrence {
                id: Id(e.id),
                at: at.map(Millis),
                calendar_id: Id(c.id),
                summary: f.summary.clone(),
                location: f.location.clone(),
                start: Millis(start),
                end: Millis(start + length),
                all_day: f.when.all_day,
                status: r.status,
                my_answer: r.my_answer,
                busy: f.busy,
                guests: u32::try_from(f.attendees.len()).unwrap_or(0),
                conference_url: f.call_url().map(str::to_owned),
                editable: editable(c, r.organizer.as_ref(), me),
            });
        };
        if f.recurrence.is_empty() {
            show(f.when.start, r.recurrence_id);
            continue;
        }
        let skip = changed.get(&(e.calendar_id, r.remote_id.clone()));
        for at in recur::occurrences(&f.when, &f.recurrence, from, to) {
            if !skip.is_some_and(|s| s.contains(&at)) {
                show(at, Some(at));
            }
        }
    }
    out.sort_by_key(|o| (o.start.0, std::cmp::Reverse(o.end.0), o.id.0));
    out.truncate(MAX_SHOWN);
    Ok(out)
}

/// An event to remind the user about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Reminder {
    pub summary: String,
    pub location: String,
    pub start: i64,
    pub all_day: bool,
}

/// The longest reminder there is, four weeks before.
const FAR: i64 = 28 * 24 * 60 * 60 * 1000;
/// Google calendars keep their usual reminder for themselves: this is what it is, unless the
/// user changed it there.
const USUAL: u32 = 10;

/// The reminders whose time came after `from` and up to `to`; not those of events already
/// over, or that the user declined.
pub(crate) fn reminders_between(
    conn: &Connection,
    from: i64,
    to: i64,
) -> Result<Vec<Reminder>, StoreError> {
    let mut out: Vec<Reminder> = Vec::new();
    for due in reminders(conn, from, to)? {
        // The same event may be in more than one calendar.
        if due.end >= to && !out.contains(&due.what) {
            out.push(due.what);
        }
    }
    Ok(out)
}

/// When the first reminder after `from` and up to `to` is due.
#[cfg(mobile)]
pub(crate) fn next_reminder(
    conn: &Connection,
    from: i64,
    to: i64,
) -> Result<Option<i64>, StoreError> {
    Ok(reminders(conn, from, to)?
        .iter()
        .filter(|due| due.end >= due.at)
        .map(|due| due.at)
        .min())
}

struct Due {
    #[cfg_attr(not(mobile), allow(dead_code))]
    at: i64,
    /// When the event is over.
    end: i64,
    what: Reminder,
}

fn reminders(conn: &Connection, from: i64, to: i64) -> Result<Vec<Due>, StoreError> {
    let mut of: HashMap<i64, Vec<u32>> = HashMap::new();
    for e in pim::events_between(conn, from, to + FAR)? {
        let minutes = e.record.fields.reminders.unwrap_or_else(|| vec![USUAL]);
        if !minutes.is_empty() {
            of.insert(e.id, minutes);
        }
    }
    if of.is_empty() {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    for o in occurrences(conn, from, to + FAR)? {
        let Some(minutes) = of.get(&o.id.0) else {
            continue;
        };
        if o.my_answer == Some(Answer::Declined) {
            continue;
        }
        // All-day events are dates: they start at the midnight of here.
        let start = if o.all_day {
            local_midnight(o.start.0)
        } else {
            o.start.0
        };
        let due = minutes
            .iter()
            .map(|m| start - i64::from(*m) * 60 * 1000)
            .filter(|at| *at > from && *at <= to)
            .min();
        if let Some(at) = due {
            out.push(Due {
                at,
                end: o.end.0,
                what: Reminder {
                    summary: o.summary,
                    location: o.location,
                    start: o.start.0,
                    all_day: o.all_day,
                },
            });
        }
    }
    Ok(out)
}

fn local_midnight(utc_midnight: i64) -> i64 {
    use chrono::{Local, TimeZone, Utc};
    Utc.timestamp_millis_opt(utc_midnight)
        .single()
        .and_then(|t| t.date_naive().and_hms_opt(0, 0, 0))
        .and_then(|t| Local.from_local_datetime(&t).earliest())
        .map_or(utc_midnight, |t| t.timestamp_millis())
}

pub(crate) fn told(state: &AppState, account: Option<i64>) {
    if let Some(mail) = state.mail.get() {
        mail.pim().wake(account, Some(Kind::Calendar));
    }
}

#[tauri::command]
#[specta::specta]
pub async fn list_calendars(state: State<'_, AppState>) -> CommandResult<Vec<Calendar>> {
    let rows = state.store()?.read(pim::calendars).await?;
    Ok(rows.into_iter().map(Into::into).collect())
}

/// Shows or hides a calendar, and gives it a color of the user's (`#rrggbb`).
#[tauri::command]
#[specta::specta]
pub async fn set_calendar(
    state: State<'_, AppState>,
    id: Id,
    visible: bool,
    color: Option<String>,
) -> CommandResult<()> {
    let valid = |c: &String| {
        c.len() == 7 && c.starts_with('#') && c[1..].chars().all(|c| c.is_ascii_hexdigit())
    };
    if color.as_ref().is_some_and(|c| !valid(c)) {
        return Err(CommandError::new(ErrorKind::Invalid, "invalid color"));
    }
    state
        .store()?
        .write(move |tx| pim::set_calendar(tx, id.0, visible, color.as_deref()))
        .await?;
    Ok(())
}

/// Events of the visible calendars from `from` to `to` (milliseconds). Days without a time
/// are in UTC: ask for a little more than what is shown.
#[tauri::command]
#[specta::specta]
pub async fn list_events(
    state: State<'_, AppState>,
    from: Millis,
    to: Millis,
) -> CommandResult<Vec<Occurrence>> {
    if to.0 <= from.0 || to.0 - from.0 > MAX_RANGE {
        return Err(CommandError::new(ErrorKind::Invalid, "invalid range"));
    }
    Ok(state
        .store()?
        .read(move |c| occurrences(c, from.0, to.0))
        .await?)
}

/// Finds events by title, place, notes or guests: the next ones first, then the past ones.
#[tauri::command]
#[specta::specta]
pub async fn search_events(
    state: State<'_, AppState>,
    text: String,
) -> CommandResult<Vec<Occurrence>> {
    let words: Vec<String> = text.split_whitespace().map(plain).collect();
    if words.is_empty() {
        return Ok(Vec::new());
    }
    let now = repo::now_ms();
    let found = state
        .store()?
        .read(move |c| {
            let mut matching = std::collections::HashSet::new();
            let (from, to) = (now - MAX_RANGE, now + MAX_RANGE);
            for e in pim::events_between(c, from, to)? {
                let f = &e.record.fields;
                let mut all = plain(&format!("{} {} {}", f.summary, f.location, f.description));
                for a in &f.attendees {
                    all.push(' ');
                    all.push_str(&plain(a.name.as_deref().unwrap_or_default()));
                    all.push(' ');
                    all.push_str(&a.email.to_lowercase());
                }
                if words.iter().all(|w| all.contains(w.as_str())) {
                    matching.insert(e.id);
                }
            }
            let mut out = Vec::new();
            let (mut coming, mut past) = (HashMap::new(), HashMap::new());
            for o in occurrences(c, from, to)? {
                if !matching.contains(&o.id.0) {
                    continue;
                }
                // Of a repeating event, the next time and the last one.
                if o.end.0 >= now {
                    coming.entry(o.id.0).or_insert(o);
                } else {
                    past.insert(o.id.0, o);
                }
            }
            out.extend(coming.into_values());
            out.sort_by_key(|o: &Occurrence| o.start.0);
            let mut before: Vec<Occurrence> = past.into_values().collect();
            before.sort_by_key(|o| std::cmp::Reverse(o.start.0));
            out.extend(before);
            out.truncate(60);
            Ok(out)
        })
        .await?;
    Ok(found)
}

/// Lowercase without accents.
pub(crate) fn plain(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .map(|c| match c {
            'à' | 'á' | 'â' | 'ä' | 'ã' => 'a',
            'è' | 'é' | 'ê' | 'ë' => 'e',
            'ì' | 'í' | 'î' | 'ï' => 'i',
            'ò' | 'ó' | 'ô' | 'ö' | 'õ' => 'o',
            'ù' | 'ú' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            'ñ' => 'n',
            c => c,
        })
        .collect()
}

#[tauri::command]
#[specta::specta]
pub async fn get_event(
    state: State<'_, AppState>,
    id: Id,
    at: Option<Millis>,
) -> CommandResult<EventDetail> {
    edit(state.store()?, move |c| {
        let o = edit::open(c, id.0, at.map(|a| a.0))?;
        let me = account_of(c, o.calendar.id)?;
        let series = o.series.as_ref().map(|s| &s.record);
        let r = &o.row.record;
        Ok(EventDetail {
            id: Id(o.row.id),
            at: o.at.map(Millis),
            calendar_id: Id(o.calendar.id),
            status: r.status,
            organizer: r
                .organizer
                .clone()
                .or_else(|| series.and_then(|s| s.organizer.clone())),
            my_answer: r.my_answer,
            conference_url: o.fields.call_url().map(str::to_owned),
            editable: editable(&o.calendar, r.organizer.as_ref(), &me.email),
            fields: o.fields,
        })
    })
    .await
}

pub(crate) fn clean(mut f: EventFields) -> CommandResult<EventFields> {
    let line = |s: &str| s.replace(['\r', '\n'], " ").trim().to_owned();
    f.summary = line(&f.summary);
    f.location = line(&f.location);
    for a in &mut f.attendees {
        a.email = a.email.trim().to_owned();
        if !mime::valid_address(&a.email) {
            return Err(CommandError::new(
                ErrorKind::Invalid,
                format!("L'indirizzo {} non è valido", a.email),
            ));
        }
    }
    if let Some(Call::Link { url }) = &mut f.call {
        let parsed = url::Url::parse(url.trim()).ok();
        *url = parsed
            .filter(|u| u.scheme() == "https" && u.host_str().is_some())
            .ok_or_else(|| {
                CommandError::new(
                    ErrorKind::Invalid,
                    "Il link della videochiamata deve iniziare con https://",
                )
            })?
            .to_string();
    }
    let known = |l: &String| {
        !l.contains(['\r', '\n'])
            && ["RRULE", "EXDATE", "RDATE"]
                .iter()
                .any(|n| l.to_ascii_uppercase().starts_with(n))
    };
    if !f.recurrence.iter().all(known) {
        return Err(CommandError::new(ErrorKind::Invalid, "invalid recurrence"));
    }
    Ok(f)
}

/// Creates an event. Returns its id.
#[tauri::command]
#[specta::specta]
pub async fn create_event(
    state: State<'_, AppState>,
    calendar: Id,
    fields: EventFields,
) -> CommandResult<Id> {
    Ok(Id(add(&state, calendar.0, fields).await?))
}

pub(crate) async fn add(
    state: &AppState,
    calendar: i64,
    fields: EventFields,
) -> CommandResult<i64> {
    let fields = clean(fields)?;
    let id = edit(state.store()?, move |tx| {
        let me = account_of(tx, calendar)?;
        let c = pim::calendar(tx, calendar)?.ok_or(EditError::Gone)?;
        edit::create(tx, &c, &fields, &me)
    })
    .await?;
    told(state, None);
    Ok(id)
}

/// Changes an event, or part of a repeating one, and the calendar it is in (all of it).
/// Returns the event to show afterwards.
#[tauri::command]
#[specta::specta]
pub async fn update_event(
    state: State<'_, AppState>,
    id: Id,
    at: Option<Millis>,
    scope: Scope,
    fields: EventFields,
    calendar: Id,
) -> CommandResult<Id> {
    let fields = clean(fields)?;
    let at = at.map(|a| a.0);
    let saved = edit(state.store()?, move |tx| {
        let o = edit::open(tx, id.0, at)?;
        let me = account_of(tx, calendar.0)?;
        if o.calendar.id == calendar.0 {
            return edit::update(tx, id.0, at, scope, &fields, &me);
        }
        // To another calendar: a new event there, and this one goes away.
        let to = pim::calendar(tx, calendar.0)?.ok_or(EditError::Gone)?;
        let mut moved = fields;
        match &o.series {
            Some(series) if scope == Scope::All => {
                // The whole series: from its own beginning, moved as this occurrence was.
                let length = moved.when.end - moved.when.start;
                let by = moved.when.start - o.fields.when.start;
                moved.when.start = series.record.fields.when.start + by;
                moved.when.end = moved.when.start + length;
                let old = &series.record.fields.when;
                let (rules, days): (Vec<String>, Vec<String>) = moved
                    .recurrence
                    .drain(..)
                    .partition(|l| l.to_ascii_uppercase().starts_with("RRULE"));
                moved.recurrence = [rules, recur::shift(old, &moved.when, &days)].concat();
            }
            _ => moved.recurrence.clear(),
        }
        let new = edit::create(tx, &to, &moved, &me)?;
        edit::delete(tx, id.0, at, scope)?;
        Ok(new)
    })
    .await?;
    told(&state, None);
    Ok(Id(saved))
}

#[tauri::command]
#[specta::specta]
pub async fn delete_event(
    state: State<'_, AppState>,
    id: Id,
    at: Option<Millis>,
    scope: Scope,
) -> CommandResult<()> {
    edit(state.store()?, move |tx| {
        edit::delete(tx, id.0, at.map(|a| a.0), scope)
    })
    .await?;
    told(&state, None);
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub async fn respond_event(
    state: State<'_, AppState>,
    id: Id,
    at: Option<Millis>,
    scope: Scope,
    answer: Answer,
) -> CommandResult<()> {
    edit(state.store()?, move |tx| {
        let o = edit::open(tx, id.0, at.map(|a| a.0))?;
        let me = account_of(tx, o.calendar.id)?;
        edit::respond(tx, id.0, at.map(|a| a.0), scope, answer, &me.email)
    })
    .await?;
    told(&state, None);
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Invitations in messages

struct Found {
    text: String,
    account: i64,
    me: Address,
    invitation: ics::Invitation,
    /// The same event in the calendars of the account, or the copy the user keeps.
    event: Option<EventRow>,
    memory: pim::InviteMemory,
}

impl Found {
    /// Keeps a copy of the event in a calendar, for the user alone: the guests have theirs.
    fn keep(&self, tx: &Transaction<'_>, calendar: i64) -> Result<i64, EditError> {
        let fields = EventFields {
            attendees: vec![],
            ..self.invitation.event.fields.clone()
        };
        if let Some(id) = self.memory.copy {
            return edit::update(tx, id, None, Scope::All, &fields, &self.me);
        }
        let calendar = pim::calendar(tx, calendar)?.ok_or(EditError::Gone)?;
        edit::create(tx, &calendar, &fields, &self.me)
    }

    fn remember(&self, tx: &Transaction<'_>, memory: pim::InviteMemory) -> Result<(), StoreError> {
        let e = &self.invitation.event;
        pim::remember_invite(tx, self.account, &e.uid, e.recurrence_id, memory)
    }

    /// After an answer: the calendar has the event only if the user may go.
    fn follow(
        &self,
        tx: &Transaction<'_>,
        answer: Answer,
        calendar: Option<i64>,
    ) -> Result<(), EditError> {
        let mut copy = self.memory.copy;
        if answer == Answer::Declined {
            if let Some(id) = copy.take() {
                edit::delete(tx, id, None, Scope::All)?;
            }
        } else if copy.is_some() || self.event.is_none() {
            // Google and iCloud add the events of the invitations on their own.
            let on_its_own = pim::calendars(tx)?
                .iter()
                .any(|c| c.account_id == self.account && c.schedules);
            if let Some(c) = calendar.filter(|_| copy.is_some() || !on_its_own) {
                copy = Some(self.keep(tx, c)?);
            }
        }
        let answer = Some(answer);
        Ok(self.remember(tx, pim::InviteMemory { answer, copy })?)
    }
}

/// Reads the invitation of a message, downloading it if needed.
async fn find(state: &AppState, message: i64) -> CommandResult<Option<Found>> {
    let store = state.store()?.clone();
    let (files, owner) = store
        .read(move |c| {
            let files = repo::attachments_of(c, message)?;
            let owner = match repo::message_remote(c, message)? {
                Some((account, _)) => repo::get_account(c, account)?,
                None => None,
            };
            Ok((files, owner))
        })
        .await?;
    let Some(account) = owner else {
        return Ok(None);
    };
    let me = Address {
        name: Some(account.display_name).filter(|n| !n.contains('@')),
        email: account.email,
    };
    // The part for programs says what it is about (`METHOD`); a file may not.
    let mut files: Vec<_> = files
        .into_iter()
        .filter(|f| f.kind == AttachmentKind::Calendar)
        .collect();
    files.sort_by_key(|f| f.filename.is_some());
    let mut best: Option<(String, ics::Invitation)> = None;
    for f in files.iter().take(3) {
        let bytes = attachment_bytes(state, f).await?;
        if bytes.len() > MAX_INVITE {
            continue;
        }
        let text = String::from_utf8_lossy(&bytes).into_owned();
        if let Some(i) = ics::invitation(&text, &me.email) {
            let clear = i.method != Method::Publish;
            if clear || best.is_none() {
                best = Some((text, i));
            }
            if clear {
                break;
            }
        }
    }
    let Some((text, invitation)) = best else {
        return Ok(None);
    };
    let (uid, planned) = (invitation.event.uid.clone(), invitation.event.recurrence_id);
    let id = account.id;
    let (event, memory) = store
        .read(move |c| {
            let memory = pim::invite(c, id, &uid, planned)?;
            let all = pim::events_by_uid(c, id, &uid)?;
            let same = all.iter().position(|e| e.record.recurrence_id == planned);
            let event = match (all.into_iter().nth(same.unwrap_or(0)), memory.copy) {
                (None, Some(copy)) => pim::event(c, copy)?,
                (event, _) => event,
            };
            Ok((event, memory))
        })
        .await?;
    Ok(Some(Found {
        text,
        account: id,
        me,
        invitation,
        event: event.filter(|e| e.record.status != EventStatus::Cancelled),
        memory,
    }))
}

/// The invitation in a message, if there is one.
#[tauri::command]
#[specta::specta]
pub async fn message_invite(
    state: State<'_, AppState>,
    message: Id,
) -> CommandResult<Option<Invite>> {
    let Some(f) = find(&state, message.0).await? else {
        return Ok(None);
    };
    let e = f.invitation.event;
    let when = e.fields.when.clone();
    let own = f.event.as_ref().map(|e| e.id);
    let conflicts = if f.invitation.method == Method::Request && when.end > repo::now_ms() {
        let (from, to) = (when.start, when.end.max(when.start + 1));
        state
            .store()?
            .read(move |c| occurrences(c, from, to))
            .await?
            .into_iter()
            .filter(|o| {
                Some(o.id.0) != own
                    && o.busy
                    && o.all_day == when.all_day
                    && o.my_answer != Some(Answer::Declined)
                    && o.start.0 < to
                    && o.end.0 > from
            })
            .take(5)
            .collect()
    } else {
        Vec::new()
    };
    Ok(Some(Invite {
        kind: match f.invitation.method {
            Method::Request => InviteKind::Request,
            Method::Cancel => InviteKind::Cancel,
            Method::Reply => InviteKind::Reply,
            Method::Publish => InviteKind::Publish,
        },
        my_answer: f
            .event
            .as_ref()
            .and_then(|own| own.record.my_answer)
            .filter(|a| *a != Answer::NeedsAction)
            .or(f.memory.answer)
            .or(e.my_answer),
        event: own.map(Id),
        event_at: f.event.and_then(|e| e.record.recurrence_id).map(Millis),
        conference_url: e.fields.call_url().map(str::to_owned),
        fields: e.fields,
        organizer: e.organizer,
        conflicts,
    }))
}

/// Keeps a copy of the event of an invitation in a calendar.
#[tauri::command]
#[specta::specta]
pub async fn add_invite(
    state: State<'_, AppState>,
    message: Id,
    calendar: Id,
) -> CommandResult<()> {
    let f = find(&state, message.0).await?.ok_or_else(no_invitation)?;
    edit(state.store()?, move |tx| {
        let copy = Some(f.keep(tx, calendar.0)?);
        Ok(f.remember(tx, pim::InviteMemory { copy, ..f.memory })?)
    })
    .await?;
    told(&state, None);
    Ok(())
}

fn no_invitation() -> CommandError {
    CommandError::new(ErrorKind::NotFound, "no invitation")
}

/// Answers the invitation in a message: through the calendar if the event is there and its
/// server tells who invited, otherwise by mail. `calendar` is where to keep the event if the
/// account has no calendar that receives the invitations.
#[tauri::command]
#[specta::specta]
pub async fn respond_invite(
    state: State<'_, AppState>,
    message: Id,
    answer: Answer,
    calendar: Option<Id>,
) -> CommandResult<()> {
    let f = find(&state, message.0).await?.ok_or_else(no_invitation)?;
    let store = state.store()?.clone();
    let mut by_mail = true;
    if let Some(event) = f.event.clone() {
        let me = f.me.email.clone();
        let at = event.record.recurrence_id;
        let scope = if at.is_some() { Scope::One } else { Scope::All };
        // Not among its guests here: the server would not know whose answer it is.
        let guest = event
            .record
            .fields
            .attendees
            .iter()
            .any(|a| a.email.eq_ignore_ascii_case(&me));
        if guest {
            by_mail = edit(&store, move |tx| {
                edit::respond(tx, event.id, at, scope, answer, &me)?;
                let c = pim::calendar(tx, event.calendar_id)?;
                Ok(c.is_none_or(|c| !c.schedules))
            })
            .await?;
            told(&state, Some(f.account));
        }
    }
    if !by_mail {
        return Ok(());
    }
    let missing = || CommandError::new(ErrorKind::Invalid, "L'invito non dice chi l'ha mandato");
    let organizer = f
        .invitation
        .event
        .organizer
        .clone()
        .filter(|o| mime::valid_address(&o.email))
        .ok_or_else(missing)?;
    let ics = ics::reply(&f.text, &f.me, answer).ok_or_else(missing)?;
    let (title, verb) = match answer {
        Answer::Accepted => ("Accettato", "ha accettato"),
        Answer::Tentative => ("Forse", "forse parteciperà a"),
        Answer::Declined => ("Rifiutato", "ha rifiutato"),
        Answer::NeedsAction => return Err(CommandError::new(ErrorKind::Invalid, "no answer")),
    };
    let who = f.me.name.clone().unwrap_or_else(|| f.me.email.clone());
    let summary = f.invitation.event.fields.summary.clone();
    let html = format!("{who} {verb} «{summary}»")
        .replace('&', "&amp;")
        .replace('<', "&lt;");
    let html = format!("<p>{html}</p>");
    let (account, me) = (f.account, f.me.email.clone());
    edit(&store, move |tx| {
        f.follow(tx, answer, calendar.map(|c| c.0))?;
        let key = format!("invite-{}", mime::random_id());
        drafts::put_blob(tx, &key, ics.as_bytes())?;
        let draft = drafts::insert_draft(
            tx,
            &DraftRow {
                account_id: account,
                mode: "reply".into(),
                source_message_id: Some(message.0),
                to: vec![organizer],
                subject: format!("{title}: {summary}"),
                body_html: html,
                attachments: vec![File {
                    key,
                    attachment_id: None,
                    filename: "invite.ics".into(),
                    mime: mime::INVITE_REPLY.into(),
                    size: i64::try_from(ics.len()).unwrap_or(0),
                }],
                ..DraftRow::default()
            },
        )?;
        drafts::set_draft_state(tx, draft, "queued", None, None)?;
        let send = ops::Payload::Send {
            draft,
            message_id: mime::message_id(&me),
            started: None,
        };
        ops::enqueue(tx, account, &send, 0)?;
        Ok(())
    })
    .await?;
    told(&state, None);
    if let Some(mail) = state.mail.get() {
        mail.flush();
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Synchronization

#[tauri::command]
#[specta::specta]
pub fn pim_status(state: State<'_, AppState>) -> Vec<PimStatus> {
    state
        .mail
        .get()
        .map(|m| m.pim().status())
        .unwrap_or_default()
}

/// Looks for changes in calendars and contacts at once.
#[tauri::command]
#[specta::specta]
pub fn pim_sync_now(state: State<'_, AppState>) {
    if let Some(mail) = state.mail.get() {
        mail.pim().wake(None, None);
    }
}

/// Addresses of the calendars and contacts of an IMAP account; empty if it has none.
#[tauri::command]
#[specta::specta]
pub async fn dav_servers(state: State<'_, AppState>, id: Id) -> CommandResult<DavServers> {
    let urls = state
        .store()?
        .read(move |c| servers::dav_urls(c, id.0))
        .await?;
    Ok(DavServers {
        calendars: urls.calendars.unwrap_or_default(),
        contacts: urls.contacts.unwrap_or_default(),
    })
}

/// Checks the addresses with the account's own user name and password, then saves them.
#[tauri::command]
#[specta::specta]
pub async fn save_dav_servers(
    state: State<'_, AppState>,
    id: Id,
    servers: DavServers,
) -> CommandResult<()> {
    use flymail_core::server::Protocol;
    use flymail_net::dav::{CALDAV, CARDDAV, Dav, DavError};

    let store = state.store()?.clone();
    let not_found = || CommandError::new(ErrorKind::NotFound, "account not found");
    let (account, imap) = store
        .read(move |c| {
            Ok((
                repo::get_account(c, id.0)?,
                servers::get(c, id.0, Protocol::Imap)?,
            ))
        })
        .await?;
    let (account, imap) = (account.ok_or_else(not_found)?, imap.ok_or_else(not_found)?);
    let password = load_passwords(id.0).await?.0.unwrap_or_default();
    let dav = Dav::new(&imap.config.username, password);
    let mut urls = DavUrls::default();
    for (text, ns, slot) in [
        (&servers.calendars, CALDAV, &mut urls.calendars),
        (&servers.contacts, CARDDAV, &mut urls.contacts),
    ] {
        let text = text.trim();
        if text.is_empty() {
            continue;
        }
        let full = if text.contains("://") {
            text.to_owned()
        } else {
            format!("https://{text}")
        };
        let invalid = |m: &str| CommandError::new(ErrorKind::Invalid, m);
        let url = Url::parse(&full).map_err(|_| invalid("L'indirizzo non è valido"))?;
        if !url.username().is_empty() || url.password().is_some() {
            return Err(invalid(
                "L'indirizzo non deve contenere nome utente e password",
            ));
        }
        dav.home(&url, ns).await.map_err(|e| match e {
            DavError::Auth => CommandError::new(
                ErrorKind::SignInRefused,
                "Il server non accetta il nome utente e la password della posta",
            ),
            DavError::Unsafe => invalid("Serve un indirizzo sicuro, che inizi con https://"),
            DavError::Network(_) => CommandError::new(ErrorKind::Network, "Il server non risponde"),
            _ => invalid(if ns == CALDAV {
                "A questo indirizzo non ci sono calendari"
            } else {
                "A questo indirizzo non ci sono contatti"
            }),
        })?;
        *slot = Some(url.to_string());
    }
    store
        .write(move |tx| servers::set_dav_urls(tx, id.0, &urls))
        .await?;
    state.mail()?.start(&account).await?;
    let pim = state.mail()?.pim();
    pim.changed(id.0, Kind::Calendar);
    pim.changed(id.0, Kind::Contacts);
    Ok(())
}
