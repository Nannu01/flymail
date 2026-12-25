//! What the user does to events: applied here at once and queued for the server, in one
//! transaction.

use chrono_tz::Tz;
use flymail_core::mail::Address;
use flymail_core::pim::{
    Answer, Call, EventFields, EventPatch, EventRecord, EventStatus, Scope, When,
};
use flymail_store::StoreError;
use flymail_store::pim::{self, CalendarRow, Change, EventRow};
use flymail_store::rusqlite::{Connection, Transaction};

use crate::time::{self, from_local, in_zone};
use crate::{google, ics, recur};

#[derive(Debug, thiserror::Error)]
pub enum EditError {
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error("the event is no longer there")]
    Gone,
    #[error("the calendar cannot be changed")]
    ReadOnly,
    #[error("the event ends before it starts")]
    Backwards,
    #[error("only Google calendars make Google Meet calls")]
    NoMeet,
}

type Result<T> = std::result::Result<T, EditError>;

/// An event as the user opens it: one occurrence of a series, or an event of its own.
#[derive(Debug)]
pub struct Opened {
    pub row: EventRow,
    pub calendar: CalendarRow,
    /// The repeating event it belongs to; the row itself if it is not a changed occurrence.
    pub series: Option<EventRow>,
    /// Which occurrence, by when it was planned.
    pub at: Option<i64>,
    /// What to show and edit: the times of the occurrence, the rules of the series.
    pub fields: EventFields,
}

impl Opened {
    fn target(&self) -> &str {
        self.row
            .record
            .series
            .as_deref()
            .unwrap_or(&self.row.record.remote_id)
    }
}

/// `at` is when the occurrence was planned (ignored for events that do not repeat).
pub fn open(conn: &Connection, id: i64, at: Option<i64>) -> Result<Opened> {
    let mut row = pim::event(conn, id)?.ok_or(EditError::Gone)?;
    let calendar = pim::calendar(conn, row.calendar_id)?.ok_or(EditError::Gone)?;
    if let Some(series) = row.record.series.clone() {
        let master = pim::event_at(conn, calendar.id, &series, None)?;
        let mut fields = row.record.fields.clone();
        if let Some(m) = &master {
            fields.recurrence.clone_from(&m.record.fields.recurrence);
        }
        return Ok(Opened {
            at: row.record.recurrence_id,
            fields,
            series: master,
            calendar,
            row,
        });
    }
    let repeats = recur::repeats(&row.record.fields.recurrence);
    let at = at.filter(|_| repeats);
    let master = repeats.then(|| row.clone());
    if let Some(t) = at {
        // Changed meanwhile: what is shown is the occurrence as it is now.
        if let Some(own) = pim::event_at(conn, calendar.id, &row.record.remote_id, Some(t))? {
            let mut fields = own.record.fields.clone();
            fields.recurrence.clone_from(&row.record.fields.recurrence);
            row = own;
            return Ok(Opened {
                row,
                calendar,
                series: master,
                at,
                fields,
            });
        }
    }
    let mut fields = row.record.fields.clone();
    if let Some(t) = at {
        fields.when.end = t + fields.when.end - fields.when.start;
        fields.when.start = t;
    }
    Ok(Opened {
        row,
        calendar,
        series: master,
        at,
        fields,
    })
}

/// CalDAV collections are addresses, Google's calendars are not.
#[must_use]
pub fn makes_meet(c: &CalendarRow) -> bool {
    !c.remote_id.starts_with("http")
}

/// The fields as they are saved: a link the user gave goes in the notes, where every calendar
/// and every guest finds it, in place of the one before.
fn with_call(
    calendar: &CalendarRow,
    old: Option<&EventFields>,
    new: &EventFields,
) -> Result<EventFields> {
    let mut f = new.clone();
    let before = old.and_then(EventFields::call_url);
    let changed = old.is_none_or(|o| o.call != f.call);
    if changed && f.call == Some(Call::Meet) && !makes_meet(calendar) {
        return Err(EditError::NoMeet);
    }
    if let Some(url) = before.filter(|_| changed) {
        let line = format!("{}{url}", ics::CALL_LABEL);
        if f.description.contains(&line) {
            let rest = f.description.replace(&line, "");
            rest.trim().clone_into(&mut f.description);
        }
    }
    let written =
        |f: &EventFields, url: &str| f.location.contains(url) || f.description.contains(url);
    if let Some(url) = f.call_url().map(str::to_owned)
        && !written(&f, &url)
        && (changed || old.is_some_and(|o| written(o, &url)))
    {
        let gap = if f.description.is_empty() { "" } else { "\n\n" };
        f.description = format!("{}{gap}{}{url}", f.description, ics::CALL_LABEL);
    }
    Ok(f)
}

fn writable(c: &CalendarRow) -> Result<()> {
    if c.read_only {
        return Err(EditError::ReadOnly);
    }
    Ok(())
}

pub fn create(
    tx: &Transaction<'_>,
    calendar: &CalendarRow,
    fields: &EventFields,
    me: &Address,
) -> Result<i64> {
    writable(calendar)?;
    if fields.when.end < fields.when.start {
        return Err(EditError::Backwards);
    }
    let mut fields = with_call(calendar, None, fields)?;
    find_call(&mut fields);
    let uid = google::new_id();
    let remote_id = if makes_meet(calendar) {
        uid.clone()
    } else {
        format!("{}/{uid}.ics", calendar.remote_id.trim_end_matches('/'))
    };
    let record = EventRecord {
        remote_id: remote_id.clone(),
        uid: uid.clone(),
        etag: None,
        series: None,
        recurrence_id: None,
        status: EventStatus::Confirmed,
        organizer: (!fields.attendees.is_empty()).then(|| me.clone()),
        my_answer: None,
        fields: fields.clone(),
    };
    let id = pim::put_event(tx, calendar.id, &record, None)?;
    pim::queue(
        tx,
        calendar.account_id,
        calendar.id,
        &remote_id,
        &Change::CreateEvent { fields, uid },
    )?;
    Ok(id)
}

fn queue(tx: &Transaction<'_>, o: &Opened, change: &Change) -> Result<()> {
    Ok(pim::queue(
        tx,
        o.calendar.account_id,
        o.calendar.id,
        o.target(),
        change,
    )?)
}

/// The record of one occurrence, as it is or as the series makes it.
fn occurrence(o: &Opened, at: i64) -> EventRecord {
    if o.row.record.series.is_some() {
        return o.row.record.clone();
    }
    let series = &o.row.record.remote_id;
    let mut fields = o.fields.clone();
    fields.recurrence.clear();
    EventRecord {
        remote_id: if makes_meet(&o.calendar) {
            google::instance_id(series, at, o.row.record.fields.when.all_day)
        } else {
            series.clone()
        },
        series: Some(series.clone()),
        recurrence_id: Some(at),
        fields,
        etag: None,
        ..o.row.record.clone()
    }
}

/// The times of a series after one of its occurrences went from `old` to `new`: the same move
/// on the clock, whatever the season.
fn move_series(series: &When, old: &When, new: &When) -> When {
    let zone = |w: &When| {
        w.time_zone
            .as_deref()
            .filter(|_| !w.all_day)
            .and_then(time::zone)
            .unwrap_or(Tz::UTC)
    };
    let clock = |ms: i64, w: &When| in_zone(ms, zone(w)).naive_local();
    let moved = clock(series.start, old) + (clock(new.start, new) - clock(old.start, old));
    let start = from_local(zone(new), moved).timestamp_millis();
    When {
        start,
        end: start + new.end - new.start,
        ..new.clone()
    }
}

/// Rules after a change of time: as the user wrote them, or moved along with the event.
fn move_rules(
    old: &When,
    new: &When,
    lines: &[String],
    chosen: Option<&Vec<String>>,
) -> Vec<String> {
    let Some(chosen) = chosen else {
        return recur::shift(old, new, lines);
    };
    let (rules, days): (Vec<String>, Vec<String>) = chosen
        .iter()
        .cloned()
        .partition(|l| l.to_uppercase().starts_with("RRULE"));
    [rules, recur::shift(old, new, &days)].concat()
}

/// Saves what the user changed. Returns the event to show afterwards.
pub fn update(
    tx: &Transaction<'_>,
    id: i64,
    at: Option<i64>,
    scope: Scope,
    new: &EventFields,
    me: &Address,
) -> Result<i64> {
    let o = open(tx, id, at)?;
    writable(&o.calendar)?;
    if new.when.end < new.when.start {
        return Err(EditError::Backwards);
    }
    let new = &with_call(&o.calendar, Some(&o.fields), new)?;
    let mut patch = EventPatch::between(&o.fields, new);
    if patch.is_empty() {
        return Ok(id);
    }
    let (Some(series), Some(at)) = (&o.series, o.at) else {
        // An event on its own (which may begin to repeat now).
        let mut record = o.row.record.clone();
        patch.apply(&mut record.fields);
        find_call(&mut record.fields);
        let saved = pim::put_event(tx, o.calendar.id, &record, o.row.raw.as_deref())?;
        queue(tx, &o, &Change::UpdateEvent { at: o.at, patch })?;
        return Ok(saved);
    };
    let master = &series.record;
    let first = at <= master.fields.when.start;
    match scope {
        Scope::One => {
            patch.recurrence = None;
            let mut record = occurrence(&o, at);
            patch.apply(&mut record.fields);
            find_call(&mut record.fields);
            let saved = pim::put_event(tx, o.calendar.id, &record, None)?;
            queue(
                tx,
                &o,
                &Change::UpdateEvent {
                    at: Some(at),
                    patch,
                },
            )?;
            Ok(saved)
        }
        Scope::Following if !first => {
            let mut fields = master.fields.clone();
            let old = When {
                start: at,
                end: at + fields.when.end - fields.when.start,
                ..fields.when.clone()
            };
            let rest = recur::go_on_from(&master.fields.when, &fields.recurrence, at);
            patch.apply(&mut fields);
            fields.when = new.when.clone();
            // Nobody has answered the new event yet.
            for a in &mut fields.attendees {
                a.answer = Answer::NeedsAction;
            }
            fields.recurrence = move_rules(&old, &new.when, &rest, patch.recurrence.as_ref());
            end_series(tx, &o, series, at)?;
            create(tx, &o.calendar, &fields, me)
        }
        Scope::Following | Scope::All => {
            let mut record = master.clone();
            if patch.when.is_some() || patch.recurrence.is_some() {
                let when = move_series(&master.fields.when, &o.fields.when, &new.when);
                patch.recurrence = Some(move_rules(
                    &master.fields.when,
                    &when,
                    &master.fields.recurrence,
                    patch.recurrence.as_ref(),
                ));
                patch.when = Some(when);
            }
            patch.apply(&mut record.fields);
            find_call(&mut record.fields);
            let patch = EventPatch::between(&master.fields, &record.fields);
            let saved = pim::put_event(tx, o.calendar.id, &record, series.raw.as_deref())?;
            forget_orphans(tx, &o.calendar, &record)?;
            queue(tx, &o, &Change::UpdateEvent { at: None, patch })?;
            Ok(saved)
        }
    }
}

fn find_call(f: &mut EventFields) {
    if f.call.is_none() {
        f.call = ics::call_link([f.location.as_str(), f.description.as_str()]).map(Call::from);
    }
}

/// Changed occurrences of days the series no longer has.
fn forget_orphans(
    tx: &Transaction<'_>,
    calendar: &CalendarRow,
    series: &EventRecord,
) -> Result<()> {
    let all = pim::exceptions(tx)?;
    let f = &series.fields;
    for at in all
        .get(&(calendar.id, series.remote_id.clone()))
        .into_iter()
        .flatten()
    {
        if !ics::is_occurrence(&f.when, &f.recurrence, *at) {
            tx.execute(
                "DELETE FROM events WHERE calendar_id = ?1 AND series = ?2 AND recurrence_id = ?3",
                flymail_store::rusqlite::params![calendar.id, series.remote_id, at],
            )
            .map_err(StoreError::from)?;
        }
    }
    Ok(())
}

/// Ends a series just before an occurrence.
fn end_series(tx: &Transaction<'_>, o: &Opened, series: &EventRow, at: i64) -> Result<()> {
    let mut record = series.record.clone();
    let f = &mut record.fields;
    f.recurrence = recur::stop_before(&f.when, &f.recurrence, at);
    let patch = EventPatch {
        recurrence: Some(f.recurrence.clone()),
        ..EventPatch::default()
    };
    pim::put_event(tx, o.calendar.id, &record, series.raw.as_deref())?;
    pim::delete_exceptions(tx, o.calendar.id, &record.remote_id, at)?;
    queue(tx, o, &Change::UpdateEvent { at: None, patch })
}

pub fn delete(tx: &Transaction<'_>, id: i64, at: Option<i64>, scope: Scope) -> Result<()> {
    let o = open(tx, id, at)?;
    writable(&o.calendar)?;
    if let (Some(series), Some(at)) = (&o.series, o.at) {
        let first = at <= series.record.fields.when.start;
        if scope == Scope::One {
            let mut record = occurrence(&o, at);
            record.status = EventStatus::Cancelled;
            pim::put_event(tx, o.calendar.id, &record, None)?;
            return queue(tx, &o, &Change::DeleteEvent { at: Some(at) });
        }
        if scope == Scope::Following && !first {
            return end_series(tx, &o, series, at);
        }
    }
    pim::delete_event(tx, o.calendar.id, o.target())?;
    // Only one occurrence of someone else's series is here: that is all there is to delete.
    let at = o.at.filter(|_| o.series.is_none());
    queue(tx, &o, &Change::DeleteEvent { at })
}

/// The user's answer to an invitation; for a whole series, unless `scope` is one occurrence.
pub fn respond(
    tx: &Transaction<'_>,
    id: i64,
    at: Option<i64>,
    scope: Scope,
    answer: Answer,
    me: &str,
) -> Result<()> {
    let o = open(tx, id, at)?;
    writable(&o.calendar)?;
    let set = |record: &mut EventRecord| {
        record.my_answer = Some(answer);
        for a in &mut record.fields.attendees {
            if a.email.eq_ignore_ascii_case(me) {
                a.answer = answer;
            }
        }
    };
    match (&o.series, o.at) {
        (Some(_), Some(at)) if scope == Scope::One => {
            let mut record = occurrence(&o, at);
            set(&mut record);
            pim::put_event(tx, o.calendar.id, &record, None)?;
            queue(
                tx,
                &o,
                &Change::Respond {
                    at: Some(at),
                    answer,
                },
            )
        }
        (series, _) => {
            let row = series.as_ref().unwrap_or(&o.row);
            let mut record = row.record.clone();
            set(&mut record);
            pim::put_event(tx, o.calendar.id, &record, row.raw.as_deref())?;
            let at = record.recurrence_id;
            queue(tx, &o, &Change::Respond { at, answer })
        }
    }
}
