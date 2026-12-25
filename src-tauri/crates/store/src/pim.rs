//! Calendars and events, and the queue of the changes to events and contacts
//! (`docs/ARCHITECTURE.md` §4.6).
//!
//! A change is applied here and queued in one transaction. The server's version of an object
//! replaces the local one only when nothing about it is left in the queue.

use std::collections::HashMap;

use flymail_core::mail::Address;
use flymail_core::pim::{
    Answer, Attendee, Call, ContactFields, EventFields, EventPatch, EventRecord, EventStatus, When,
};
use rusqlite::{Connection, OptionalExtension, Row, Transaction, params};
use serde::{Deserialize, Serialize};

use crate::StoreError;
use crate::mail::now_ms;

type Result<T> = std::result::Result<T, StoreError>;

// ---------------------------------------------------------------------------------------------
// Calendars

/// A calendar as the server lists it.
#[allow(clippy::struct_excessive_bools, reason = "independent facts about it")]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalendarRecord {
    pub remote_id: String,
    pub name: String,
    pub color: Option<String>,
    pub time_zone: Option<String>,
    pub primary: bool,
    pub read_only: bool,
    /// Shown the first time it is seen; afterwards it is up to the user.
    pub visible: bool,
    /// The server tells the guests.
    pub schedules: bool,
}

#[allow(clippy::struct_excessive_bools, reason = "independent facts about it")]
#[derive(Debug, Clone)]
pub struct CalendarRow {
    pub id: i64,
    pub account_id: i64,
    pub remote_id: String,
    pub name: String,
    pub color: Option<String>,
    pub time_zone: Option<String>,
    pub primary: bool,
    pub read_only: bool,
    pub visible: bool,
    pub schedules: bool,
    pub sync_token: Option<String>,
    pub ctag: Option<String>,
}

const CALENDAR_COLUMNS: &str = "c.id, c.account_id, c.remote_id, c.name,
    COALESCE(c.own_color, c.color), c.timezone, c.is_primary, c.read_only, c.visible, c.schedules,
    c.sync_token, c.ctag";

fn calendar_row(r: &Row<'_>) -> rusqlite::Result<CalendarRow> {
    Ok(CalendarRow {
        id: r.get(0)?,
        account_id: r.get(1)?,
        remote_id: r.get(2)?,
        name: r.get(3)?,
        color: r.get(4)?,
        time_zone: r.get(5)?,
        primary: r.get(6)?,
        read_only: r.get(7)?,
        visible: r.get(8)?,
        schedules: r.get(9)?,
        sync_token: r.get(10)?,
        ctag: r.get(11)?,
    })
}

/// Every calendar, in the order of the accounts; the main one of each account first.
pub fn calendars(conn: &Connection) -> Result<Vec<CalendarRow>> {
    let mut stmt = conn.prepare_cached(&format!(
        "SELECT {CALENDAR_COLUMNS} FROM calendars c JOIN accounts a ON a.id = c.account_id
         WHERE a.use_calendar
         ORDER BY a.sort_order, a.id, c.is_primary DESC, c.read_only, c.name COLLATE NOCASE"
    ))?;
    let rows = stmt.query_map([], calendar_row)?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub fn calendar(conn: &Connection, id: i64) -> Result<Option<CalendarRow>> {
    Ok(conn
        .prepare_cached(&format!(
            "SELECT {CALENDAR_COLUMNS} FROM calendars c WHERE c.id = ?1"
        ))?
        .query_row([id], calendar_row)
        .optional()?)
}

/// Saves what the server lists and forgets the calendars that are gone.
pub fn save_calendars(tx: &Transaction<'_>, account: i64, all: &[CalendarRecord]) -> Result<bool> {
    let before = calendars(tx)?;
    let mut changed = false;
    for c in all {
        changed |= tx.execute(
            "INSERT INTO calendars (account_id, remote_id, name, color, timezone, is_primary,
                                    read_only, visible, schedules)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
             ON CONFLICT (account_id, remote_id) DO UPDATE SET name = ?3, color = ?4,
               timezone = ?5, is_primary = ?6, read_only = ?7, schedules = ?9
             WHERE (name, color, timezone, is_primary, read_only, schedules)
                   IS NOT (?3, ?4, ?5, ?6, ?7, ?9)",
            params![
                account,
                c.remote_id,
                c.name,
                c.color,
                c.time_zone,
                c.primary,
                c.read_only,
                c.visible,
                c.schedules
            ],
        )? > 0;
    }
    for old in before.iter().filter(|c| c.account_id == account) {
        if !all.iter().any(|c| c.remote_id == old.remote_id) {
            tx.execute(
                "DELETE FROM pim_ops WHERE kind = 'event' AND container = ?1",
                [old.id],
            )?;
            tx.execute("DELETE FROM calendars WHERE id = ?1", [old.id])?;
            changed = true;
        }
    }
    Ok(changed)
}

pub fn set_calendar(
    tx: &Transaction<'_>,
    id: i64,
    visible: bool,
    color: Option<&str>,
) -> Result<bool> {
    Ok(tx.execute(
        "UPDATE calendars SET visible = ?2, own_color = COALESCE(?3, own_color) WHERE id = ?1",
        params![id, visible, color],
    )? == 1)
}

pub fn set_calendar_sync(
    tx: &Transaction<'_>,
    id: i64,
    token: Option<&str>,
    ctag: Option<&str>,
) -> Result<()> {
    tx.execute(
        "UPDATE calendars SET sync_token = ?2, ctag = ?3 WHERE id = ?1",
        params![id, token, ctag],
    )?;
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Events

#[derive(Debug, Clone)]
pub struct EventRow {
    pub id: i64,
    pub calendar_id: i64,
    pub record: EventRecord,
    /// The whole file it comes from (CalDAV).
    pub raw: Option<String>,
}

const EVENT_COLUMNS: &str = "e.id, e.calendar_id, e.remote_id, e.uid, e.recurrence_id, e.etag,
    e.ical_raw, e.summary, e.description, e.location, e.start_at, e.end_at, e.start_tz, e.all_day,
    e.rrule, e.status, e.transparency, e.organizer, e.attendees, e.my_partstat, e.reminders,
    e.conference_url, e.series";

/// In place of the address of a call that is still to be made.
const MEET: &str = "meet";

/// JSON columns written by us; unreadable ones count as empty.
fn json<T: serde::de::DeserializeOwned + Default>(text: Option<String>) -> T {
    text.and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

fn event_row(r: &Row<'_>) -> rusqlite::Result<EventRow> {
    let answer: Option<String> = r.get(19)?;
    let rules: Option<String> = r.get(14)?;
    Ok(EventRow {
        id: r.get(0)?,
        calendar_id: r.get(1)?,
        raw: r.get(6)?,
        record: EventRecord {
            remote_id: r.get(2)?,
            uid: r.get(3)?,
            recurrence_id: r.get(4)?,
            etag: r.get(5)?,
            series: r.get(22)?,
            fields: EventFields {
                summary: r.get(7)?,
                description: r.get::<_, Option<String>>(8)?.unwrap_or_default(),
                location: r.get::<_, Option<String>>(9)?.unwrap_or_default(),
                when: When {
                    start: r.get(10)?,
                    end: r.get(11)?,
                    time_zone: r.get(12)?,
                    all_day: r.get(13)?,
                },
                recurrence: rules
                    .map(|t| t.lines().map(str::to_owned).collect())
                    .unwrap_or_default(),
                attendees: json::<Vec<Attendee>>(r.get(18)?),
                reminders: json::<Option<Vec<u32>>>(r.get(20)?),
                busy: r.get::<_, Option<String>>(16)?.as_deref() != Some("transparent"),
                call: r.get::<_, Option<String>>(21)?.map(|c| match c.as_str() {
                    MEET => Call::Meet,
                    _ => Call::Link { url: c },
                }),
            },
            status: EventStatus::parse(&r.get::<_, Option<String>>(15)?.unwrap_or_default()),
            organizer: json::<Option<Address>>(r.get(17)?),
            my_answer: answer.map(|a| Answer::from_partstat(&a)),
        },
    })
}

fn events_where(
    conn: &Connection,
    condition: &str,
    params: impl rusqlite::Params,
) -> Result<Vec<EventRow>> {
    let mut stmt = conn.prepare_cached(&format!(
        "SELECT {EVENT_COLUMNS} FROM events e WHERE {condition}"
    ))?;
    let rows = stmt.query_map(params, event_row)?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// What may take place in `[from, to)` in the visible calendars: single events and changed
/// occurrences in it, and every repeating event that has begun, to be expanded.
pub fn events_between(conn: &Connection, from: i64, to: i64) -> Result<Vec<EventRow>> {
    events_where(
        conn,
        "e.calendar_id IN (SELECT c.id FROM calendars c JOIN accounts a
                             ON a.id = c.account_id WHERE c.visible AND a.use_calendar)
           AND e.start_at < ?2
           AND (e.rrule IS NOT NULL OR e.end_at > ?1 OR (e.end_at = e.start_at AND e.start_at >= ?1))
           AND e.status IS NOT 'cancelled'",
        params![from, to],
    )
}

/// The occurrences of repeating events that were changed or cancelled one by one: when they
/// were planned, by calendar and series.
pub fn exceptions(conn: &Connection) -> Result<HashMap<(i64, String), Vec<i64>>> {
    let mut stmt = conn.prepare_cached(
        "SELECT calendar_id, series, recurrence_id FROM events
         WHERE series IS NOT NULL AND recurrence_id IS NOT NULL",
    )?;
    let mut out: HashMap<(i64, String), Vec<i64>> = HashMap::new();
    let mut rows = stmt.query([])?;
    while let Some(r) = rows.next()? {
        out.entry((r.get(0)?, r.get(1)?))
            .or_default()
            .push(r.get(2)?);
    }
    Ok(out)
}

pub fn event(conn: &Connection, id: i64) -> Result<Option<EventRow>> {
    Ok(events_where(conn, "e.id = ?1", [id])?.into_iter().next())
}

/// The event with this id on the server, or one occurrence of it.
pub fn event_at(
    conn: &Connection,
    calendar: i64,
    series: &str,
    recurrence: Option<i64>,
) -> Result<Option<EventRow>> {
    let found = match recurrence {
        None => events_where(
            conn,
            "e.calendar_id = ?1 AND e.remote_id = ?2 AND e.recurrence_id IS NULL",
            params![calendar, series],
        ),
        Some(at) => events_where(
            conn,
            "e.calendar_id = ?1 AND e.series = ?2 AND e.recurrence_id = ?3",
            params![calendar, series, at],
        ),
    };
    Ok(found?.into_iter().next())
}

/// Events with this iCalendar id in any calendar that can be written, the series first.
pub fn events_by_uid(conn: &Connection, account: i64, uid: &str) -> Result<Vec<EventRow>> {
    events_where(
        conn,
        "e.uid = ?2 AND e.calendar_id IN
           (SELECT c.id FROM calendars c JOIN accounts a ON a.id = c.account_id
            WHERE c.account_id = ?1 AND NOT c.read_only AND a.use_calendar)
         ORDER BY e.recurrence_id IS NOT NULL, e.recurrence_id",
        params![account, uid],
    )
}

/// What the user did about an invitation, whatever is in the calendars.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct InviteMemory {
    pub answer: Option<Answer>,
    /// The copy of the event the user keeps.
    pub copy: Option<i64>,
}

pub fn invite(conn: &Connection, account: i64, uid: &str, at: Option<i64>) -> Result<InviteMemory> {
    let found = conn
        .prepare_cached(
            "SELECT answer, event_id FROM invites
             WHERE account_id = ?1 AND uid = ?2 AND occurrence = ?3",
        )?
        .query_row(params![account, uid, at.unwrap_or(0)], |r| {
            Ok(InviteMemory {
                answer: r
                    .get::<_, Option<String>>(0)?
                    .map(|a| Answer::from_partstat(&a)),
                copy: r.get(1)?,
            })
        })
        .optional()?;
    Ok(found.unwrap_or_default())
}

pub fn remember_invite(
    tx: &Transaction<'_>,
    account: i64,
    uid: &str,
    at: Option<i64>,
    memory: InviteMemory,
) -> Result<()> {
    tx.execute(
        "INSERT INTO invites (account_id, uid, occurrence, answer, event_id)
         VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT (account_id, uid, occurrence)
         DO UPDATE SET answer = excluded.answer, event_id = excluded.event_id",
        params![
            account,
            uid,
            at.unwrap_or(0),
            memory.answer.map(Answer::as_partstat),
            memory.copy
        ],
    )?;
    Ok(())
}

/// Saves an event: a new one, or in the place of the one it updates. Returns its id.
pub fn put_event(
    tx: &Transaction<'_>,
    calendar: i64,
    e: &EventRecord,
    raw: Option<&str>,
) -> Result<i64> {
    let f = &e.fields;
    let known: Option<i64> = tx
        .prepare_cached(
            "SELECT id FROM events WHERE calendar_id = ?1 AND remote_id = ?2
               AND recurrence_id IS ?3",
        )?
        .query_row(params![calendar, e.remote_id, e.recurrence_id], |r| {
            r.get(0)
        })
        .optional()?;
    let rules = (!f.recurrence.is_empty()).then(|| f.recurrence.join("\n"));
    let values = params![
        calendar,
        e.remote_id,
        e.uid,
        e.recurrence_id,
        e.etag,
        raw,
        f.summary,
        f.description,
        f.location,
        f.when.start,
        f.when.end,
        f.when.time_zone,
        f.when.all_day,
        rules,
        e.status.as_str(),
        if f.busy { "opaque" } else { "transparent" },
        e.organizer
            .as_ref()
            .map(serde_json::to_string)
            .transpose()?,
        serde_json::to_string(&f.attendees)?,
        e.my_answer.map(Answer::as_partstat),
        serde_json::to_string(&f.reminders)?,
        f.call.as_ref().map(|c| c.url().unwrap_or(MEET)),
        e.series,
        now_ms(),
        known,
    ];
    if let Some(id) = known {
        tx.prepare_cached(
            "UPDATE events SET uid = ?3, etag = ?5, ical_raw = ?6, summary = ?7, description = ?8,
               location = ?9, start_at = ?10, end_at = ?11, start_tz = ?12, end_tz = ?12,
               all_day = ?13, rrule = ?14, status = ?15, transparency = ?16, organizer = ?17,
               attendees = ?18, my_partstat = ?19, reminders = ?20, conference_url = ?21,
               series = ?22, updated_at = ?23
             WHERE id = ?24 AND calendar_id = ?1 AND remote_id = ?2 AND recurrence_id IS ?4",
        )?
        .execute(values)?;
        return Ok(id);
    }
    tx.prepare_cached(
        "INSERT INTO events (calendar_id, remote_id, uid, recurrence_id, etag, ical_raw, summary,
           description, location, start_at, end_at, start_tz, end_tz, all_day, rrule, status,
           transparency, organizer, attendees, my_partstat, reminders, conference_url, series,
           updated_at, id)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?12, ?13, ?14, ?15, ?16, ?17,
                 ?18, ?19, ?20, ?21, ?22, ?23, ?24)",
    )?
    .execute(values)?;
    Ok(tx.last_insert_rowid())
}

/// Replaces an event and its changed occurrences with what the server has.
pub fn replace_event(
    tx: &Transaction<'_>,
    calendar: i64,
    remote: &str,
    parts: &[EventRecord],
    raw: Option<&str>,
) -> Result<()> {
    let mut keep = Vec::with_capacity(parts.len());
    for p in parts {
        // The file is kept once, with the event itself.
        let raw = raw.filter(|_| p.recurrence_id.is_none() || parts.len() == 1);
        keep.push(put_event(tx, calendar, p, raw)?);
    }
    tx.execute(
        "DELETE FROM events WHERE calendar_id = ?1 AND (remote_id = ?2 OR series = ?2)
           AND id NOT IN (SELECT value FROM json_each(?3))",
        params![calendar, remote, serde_json::to_string(&keep)?],
    )?;
    Ok(())
}

/// Deletes an event; with a repeating one, all of it.
pub fn delete_event(tx: &Transaction<'_>, calendar: i64, remote: &str) -> Result<bool> {
    Ok(tx.execute(
        "DELETE FROM events WHERE calendar_id = ?1 AND (remote_id = ?2 OR series = ?2)",
        params![calendar, remote],
    )? > 0)
}

/// Forgets the changed occurrences of a series from a moment on.
pub fn delete_exceptions(
    tx: &Transaction<'_>,
    calendar: i64,
    series: &str,
    from: i64,
) -> Result<()> {
    tx.execute(
        "DELETE FROM events WHERE calendar_id = ?1 AND series = ?2 AND recurrence_id >= ?3",
        params![calendar, series, from],
    )?;
    Ok(())
}

/// Version of every object of a calendar, by its id on the server.
pub fn event_etags(conn: &Connection, calendar: i64) -> Result<HashMap<String, String>> {
    let mut stmt = conn.prepare_cached(
        "SELECT DISTINCT remote_id, COALESCE(etag, '') FROM events WHERE calendar_id = ?1",
    )?;
    let rows = stmt.query_map([calendar], |r| Ok((r.get(0)?, r.get(1)?)))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Empties a calendar before reading it again from the beginning, except what is still to send.
pub fn forget_events(tx: &Transaction<'_>, calendar: i64, keep: &[String]) -> Result<()> {
    tx.execute(
        "DELETE FROM events WHERE calendar_id = ?1
           AND remote_id NOT IN (SELECT value FROM json_each(?2))
           AND COALESCE(series, '') NOT IN (SELECT value FROM json_each(?2))",
        params![calendar, serde_json::to_string(keep)?],
    )?;
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Queue

/// A change to send to the server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
#[allow(
    clippy::large_enum_variant,
    reason = "a few at a time, and not for long"
)]
pub enum Change {
    CreateEvent {
        fields: EventFields,
        uid: String,
    },
    /// The whole event, or one occurrence.
    UpdateEvent {
        at: Option<i64>,
        patch: EventPatch,
    },
    DeleteEvent {
        at: Option<i64>,
    },
    Respond {
        at: Option<i64>,
        answer: Answer,
    },
    CreateContact {
        fields: ContactFields,
        /// It may have arrived without us knowing: look before sending it again.
        tried: bool,
    },
    UpdateContact {
        old: ContactFields,
        new: ContactFields,
    },
    DeleteContact,
}

impl Change {
    fn kind(&self) -> &'static str {
        match self {
            Self::CreateEvent { .. }
            | Self::UpdateEvent { .. }
            | Self::DeleteEvent { .. }
            | Self::Respond { .. } => "event",
            _ => "contact",
        }
    }
}

#[derive(Debug, Clone)]
pub struct Op {
    pub id: i64,
    /// The calendar or address book.
    pub container: i64,
    pub target: String,
    pub change: Change,
}

pub fn queue(
    tx: &Transaction<'_>,
    account: i64,
    container: i64,
    target: &str,
    change: &Change,
) -> Result<()> {
    tx.execute(
        "INSERT INTO pim_ops (account_id, kind, container, target, payload, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![
            account,
            change.kind(),
            container,
            target,
            serde_json::to_string(change)?,
            now_ms()
        ],
    )?;
    Ok(())
}

/// The first change waiting of a kind (`event` or `contact`).
pub fn next_op(conn: &Connection, account: i64, kind: &str) -> Result<Option<Op>> {
    let row: Option<(i64, i64, String, String)> = conn
        .query_row(
            "SELECT id, container, target, payload FROM pim_ops
             WHERE account_id = ?1 AND kind = ?2 ORDER BY id LIMIT 1",
            params![account, kind],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()?;
    row.map(|(id, container, target, payload)| {
        Ok(Op {
            id,
            container,
            target,
            change: serde_json::from_str(&payload)?,
        })
    })
    .transpose()
}

pub fn finish_op(tx: &Transaction<'_>, id: i64) -> Result<()> {
    tx.execute("DELETE FROM pim_ops WHERE id = ?1", [id])?;
    Ok(())
}

pub fn rewrite_op(tx: &Transaction<'_>, id: i64, change: &Change) -> Result<()> {
    tx.execute(
        "UPDATE pim_ops SET payload = ?2 WHERE id = ?1",
        params![id, serde_json::to_string(change)?],
    )?;
    Ok(())
}

/// Gives up on every change to an object.
pub fn drop_ops(tx: &Transaction<'_>, kind: &str, container: i64, target: &str) -> Result<()> {
    tx.execute(
        "DELETE FROM pim_ops WHERE kind = ?1 AND container = ?2 AND target = ?3",
        params![kind, container, target],
    )?;
    Ok(())
}

/// Objects with changes still to send.
pub fn waiting(conn: &Connection, kind: &str, container: i64) -> Result<Vec<String>> {
    let mut stmt = conn
        .prepare_cached("SELECT DISTINCT target FROM pim_ops WHERE kind = ?1 AND container = ?2")?;
    let rows = stmt.query_map(params![kind, container], |r| r.get(0))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}
