//! Calendars and events.

use std::collections::HashMap;
use std::collections::hash_map::Entry;

use chrono::{DateTime, Local, NaiveDate, NaiveDateTime, TimeZone};
use flymail_calendar::edit::{self, Opened};
use flymail_calendar::time;
use flymail_core::agents::{Area, Details, Level};
use flymail_core::pim::{Answer, Attendee, Call, EventFields, EventPatch, Scope, When};
use flymail_mcp_server::{Handle, Limit, Plan, Prefix, Reply, ToolError, ToolResult};
use flymail_store::pim::{self, CalendarRow, EventRow};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::ctx::{Ctx, args, cut, iso, plain};
use crate::commands::calendar as commands;

const DAY: i64 = 86_400_000;
const MAX_RANGE: i64 = 400 * DAY;
/// Characters of the notes in a list.
const MAX_NOTES: usize = 400;

/// A moment, or a whole day, as the agents write it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Moment {
    Day(NaiveDate),
    At(i64),
}

impl Moment {
    /// Without an offset, in `zone`: by default the user's.
    fn parse(text: &str, zone: chrono_tz::Tz) -> ToolResult<Self> {
        let text = text.trim();
        if let Ok(day) = text.parse::<NaiveDate>() {
            return Ok(Self::Day(day));
        }
        if let Ok(at) = DateTime::parse_from_rfc3339(text) {
            return Ok(Self::At(at.timestamp_millis()));
        }
        let local = ["%Y-%m-%dT%H:%M:%S", "%Y-%m-%dT%H:%M", "%Y-%m-%d %H:%M"]
            .iter()
            .find_map(|f| NaiveDateTime::parse_from_str(text, f).ok());
        local
            .map(|t| Self::At(time::from_local(zone, t).timestamp_millis()))
            .ok_or_else(|| ToolError::invalid(format!("\"{text}\" is not an ISO 8601 moment")))
    }

    /// For a stretch of time: a day starts at the user's midnight.
    fn ms(self) -> i64 {
        match self {
            Self::At(ms) => ms,
            Self::Day(d) => {
                let midnight = d.and_time(chrono::NaiveTime::MIN);
                time::from_local(time::local_zone(), midnight).timestamp_millis()
            }
        }
    }
}

fn day(ms: i64) -> String {
    DateTime::from_timestamp_millis(ms)
        .unwrap_or_default()
        .format("%Y-%m-%d")
        .to_string()
}

/// `(start, end)`: for whole days, the last one included.
fn span(start: i64, end: i64, all_day: bool) -> (String, String) {
    if all_day {
        (day(start), day((end - DAY).max(start)))
    } else {
        (iso(start), iso(end))
    }
}

/// "ven 6 marzo 2026, 15:00 – 16:00", for the user.
fn told(w: &When) -> String {
    if w.all_day {
        let (a, b) = span(w.start, w.end, true);
        return if a == b { a } else { format!("{a} – {b}") };
    }
    let at = |ms: i64| Local.timestamp_millis_opt(ms).single().unwrap_or_default();
    let (a, b) = (at(w.start), at(w.end));
    let end = if a.date_naive() == b.date_naive() {
        b.format("%H:%M")
    } else {
        b.format("%d/%m/%Y %H:%M")
    };
    format!("{} – {end}", a.format("%d/%m/%Y %H:%M"))
}

fn answer(a: Answer) -> &'static str {
    match a {
        Answer::NeedsAction => "not_answered",
        Answer::Accepted => "accepted",
        Answer::Tentative => "tentative",
        Answer::Declined => "declined",
    }
}

fn guests(f: &EventFields) -> Vec<Value> {
    f.attendees
        .iter()
        .map(|a| json!({ "email": a.email, "name": a.name, "answer": answer(a.answer) }))
        .collect()
}

/// The calendars the profile can see.
async fn visible(ctx: &Ctx, account: Option<&str>) -> ToolResult<Vec<CalendarRow>> {
    let accounts = ctx.among(Area::Calendar, account).await?;
    let all = ctx.store()?.read(pim::calendars).await?;
    Ok(all
        .into_iter()
        .filter(|c| accounts.contains(&c.account_id))
        .collect())
}

pub async fn list_calendars(ctx: Ctx, raw: Map<String, Value>) -> ToolResult<Plan> {
    #[derive(Deserialize)]
    struct Args {
        account_id: Option<String>,
    }
    let a: Args = args(raw)?;
    let all = visible(&ctx, a.account_id.as_deref()).await?;
    Ok(Plan::new(move || async move {
        let all: Vec<Value> = all
            .iter()
            .map(|c| {
                json!({
                    "calendar_id": Prefix::Calendar.id(c.id),
                    "account_id": Prefix::Account.id(c.account_id),
                    "name": c.name,
                    "primary": c.primary,
                    "read_only": c.read_only,
                    "google_meet": edit::makes_meet(c),
                })
            })
            .collect();
        plain(&all)
    }))
}

pub async fn list_events(ctx: Ctx, raw: Map<String, Value>) -> ToolResult<Plan> {
    #[derive(Deserialize)]
    struct Args {
        start: String,
        end: String,
        #[serde(default)]
        calendar_ids: Vec<String>,
        query: Option<String>,
        limit: Option<usize>,
    }
    let a: Args = args(raw)?;
    let zone = time::local_zone();
    let (from, to) = (
        Moment::parse(&a.start, zone)?.ms(),
        Moment::parse(&a.end, zone)?.ms(),
    );
    if to <= from || to - from > MAX_RANGE {
        return Err(ToolError::invalid(
            "end must come after start, by 400 days at most",
        ));
    }
    let mut calendars: Vec<i64> = visible(&ctx, None).await?.iter().map(|c| c.id).collect();
    if !a.calendar_ids.is_empty() {
        let mut asked = Vec::new();
        for id in &a.calendar_ids {
            let id = Prefix::Calendar.parse(id)?;
            if !calendars.contains(&id) {
                return Err(ToolError::not_found("Calendar"));
            }
            asked.push(id);
        }
        calendars = asked;
    }
    let words: Vec<String> = a
        .query
        .iter()
        .flat_map(|q| q.split_whitespace())
        .map(commands::plain)
        .collect();
    let limit = a.limit.unwrap_or(100).clamp(1, 500);
    Ok(Plan::new(move || async move {
        let (mut events, more) = ctx
            .store()?
            .read(move |c| {
                let days = (time::in_zone(from, zone), time::in_zone(to - 1, zone));
                let days = (days.0.date_naive(), days.1.date_naive());
                let (first, last) = (time::date_ms(days.0), time::date_ms(days.1) + DAY);
                let mut rows: HashMap<i64, Option<EventRow>> = HashMap::new();
                let mut out = Vec::new();
                // Whole days are in UTC: a little more, and then what really falls inside.
                for o in commands::occurrences(c, from - DAY, to + DAY)? {
                    let (from, to) = if o.all_day { (first, last) } else { (from, to) };
                    let inside = o.start.0 < to && (o.end.0 > from || o.start.0 >= from);
                    if !inside || !calendars.contains(&o.calendar_id.0) {
                        continue;
                    }
                    let row = match rows.entry(o.id.0) {
                        Entry::Occupied(e) => e.into_mut(),
                        Entry::Vacant(e) => e.insert(pim::event(c, o.id.0)?),
                    };
                    let Some(row) = row else {
                        continue;
                    };
                    let f = &row.record.fields;
                    if !matches(f, &words) {
                        continue;
                    }
                    if out.len() == limit {
                        return Ok((out, true));
                    }
                    let (start, end) = span(o.start.0, o.end.0, o.all_day);
                    out.push(json!({
                        "event_id": Handle { id: o.id.0, at: o.at.map(|a| a.0) }.to_string(),
                        "calendar_id": Prefix::Calendar.id(o.calendar_id.0),
                        "summary": o.summary, "start": start, "end": end, "all_day": o.all_day,
                        "location": o.location, "notes": cut(&f.description, MAX_NOTES).0,
                        "attendees": guests(f), "video_call": o.conference_url,
                        "my_answer": o.my_answer.map(answer), "status": o.status,
                        "repeats": o.at.is_some(), "editable": o.editable,
                    }));
                }
                Ok((out, false))
            })
            .await?;
        // What says nothing is left out.
        for e in &mut events {
            if let Some(e) = e.as_object_mut() {
                e.retain(|_, v| !v.is_null() && v != "" && v != &json!([]));
            }
        }
        let note = if more {
            format!("The first {} events; there are more.", events.len())
        } else {
            format!("{} events.", events.len())
        };
        ctx.found(&note, &events)
    }))
}

fn matches(f: &EventFields, words: &[String]) -> bool {
    if words.is_empty() {
        return true;
    }
    let mut all = format!("{} {} {}", f.summary, f.location, f.description);
    for a in &f.attendees {
        all.push(' ');
        all.push_str(a.name.as_deref().unwrap_or_default());
        all.push(' ');
        all.push_str(&a.email);
    }
    let all = commands::plain(&all);
    words.iter().all(|w| all.contains(w.as_str()))
}

/// An event the profile can see.
async fn open(ctx: &Ctx, id: &str) -> ToolResult<(Handle, Opened)> {
    let h = Handle::parse(id)?;
    let opened = ctx.edit(move |tx| edit::open(tx, h.id, h.at)).await?;
    ctx.visible(Area::Calendar, opened.calendar.account_id, "Event")
        .await?;
    // Without the occurrence, "this" would mean the first of the series.
    if h.at.is_none() && opened.series.is_some() && opened.row.record.recurrence_id.is_none() {
        return Err(ToolError::invalid(
            "this event repeats: use the event_id of an occurrence, from list_events",
        ));
    }
    Ok((h, opened))
}

pub async fn get_event(ctx: Ctx, raw: Map<String, Value>) -> ToolResult<Plan> {
    #[derive(Deserialize)]
    struct Args {
        event_id: String,
    }
    let asked: Args = args(raw)?;
    let (h, o) = open(&ctx, &asked.event_id).await?;
    let account = o.calendar.account_id;
    Ok(Plan::new(move || async move {
        let f = &o.fields;
        let r = &o.row.record;
        let organizer = r
            .organizer
            .as_ref()
            .or_else(|| o.series.as_ref()?.record.organizer.as_ref());
        let (start, end) = span(f.when.start, f.when.end, f.when.all_day);
        ctx.found(
            "One event.",
            &json!({
                "event_id": h.to_string(),
                "calendar_id": Prefix::Calendar.id(o.calendar.id),
                "summary": f.summary, "start": start, "end": end, "all_day": f.when.all_day,
                "time_zone": f.when.time_zone, "location": f.location,
                "description": f.description, "attendees": guests(f),
                "organizer": organizer.map(|o| &o.email),
                "my_answer": r.my_answer.map(answer), "status": r.status,
                "recurrence": f.recurrence, "reminders": f.reminders,
                "video_call": f.call_url(),
            }),
        )
    })
    .need(account, Area::Calendar, Level::Read)
    .touching(vec![h.to_string()]))
}

// ---------------------------------------------------------------------------------------------
// Changes

#[derive(Deserialize)]
struct Fields {
    summary: Option<String>,
    start: Option<String>,
    end: Option<String>,
    all_day: Option<bool>,
    time_zone: Option<String>,
    location: Option<String>,
    description: Option<String>,
    attendees: Option<Vec<String>>,
    recurrence: Option<Vec<String>>,
    reminders: Option<Vec<u32>>,
    video_call: Option<bool>,
    // The tools' own.
    calendar_id: Option<String>,
    event_id: Option<String>,
    scope: Option<ScopeArg>,
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum ScopeArg {
    This,
    Following,
    All,
}

fn scope(s: Option<ScopeArg>) -> Scope {
    match s {
        None | Some(ScopeArg::This) => Scope::One,
        Some(ScopeArg::Following) => Scope::Following,
        Some(ScopeArg::All) => Scope::All,
    }
}

impl Fields {
    /// Writes over `f` what was given.
    fn over(&self, f: &mut EventFields) -> ToolResult<()> {
        for (new, old) in [
            (&self.summary, &mut f.summary),
            (&self.location, &mut f.location),
            (&self.description, &mut f.description),
        ] {
            if let Some(new) = new {
                old.clone_from(new);
            }
        }
        self.when(&mut f.when)?;
        if let Some(all) = &self.attendees {
            let mut list = Vec::with_capacity(all.len());
            for email in all {
                let email = email.trim();
                if !flymail_mail::compose::valid_address(email) {
                    return Err(ToolError::invalid(format!("\"{email}\" is not an address")));
                }
                // Who was there keeps their answer.
                let known = f
                    .attendees
                    .iter()
                    .find(|a| a.email.eq_ignore_ascii_case(email));
                list.push(known.cloned().unwrap_or_else(|| Attendee {
                    name: None,
                    email: email.to_owned(),
                    answer: Answer::NeedsAction,
                    optional: false,
                }));
            }
            f.attendees = list;
        }
        if let Some(r) = &self.recurrence {
            f.recurrence.clone_from(r);
        }
        if let Some(r) = &self.reminders {
            f.reminders = Some(r.clone());
        }
        match self.video_call {
            Some(true) if f.call.is_none() => f.call = Some(Call::Meet),
            Some(false) => f.call = None,
            _ => {}
        }
        Ok(())
    }

    fn when(&self, w: &mut When) -> ToolResult<()> {
        if let Some(name) = &self.time_zone {
            let zone = time::zone(name)
                .ok_or_else(|| ToolError::invalid(format!("unknown time zone \"{name}\"")))?;
            w.time_zone = Some(zone.name().to_owned());
        }
        if self.start.is_none() && self.end.is_none() && self.all_day.is_none() {
            return Ok(());
        }
        let zone = w
            .time_zone
            .as_deref()
            .and_then(time::zone)
            .unwrap_or_else(time::local_zone);
        let read = |t: &Option<String>| t.as_ref().map(|t| Moment::parse(t, zone)).transpose();
        let (start, end) = (read(&self.start)?, read(&self.end)?);
        let days = self
            .all_day
            .unwrap_or_else(|| start.map_or(w.all_day, |s| matches!(s, Moment::Day(_))));
        if days != w.all_day && (start.is_none() || end.is_none()) {
            return Err(ToolError::invalid("give both start and end"));
        }
        let ms = |m: Moment| match (m, days) {
            (Moment::Day(d), true) => Ok(time::date_ms(d)),
            (Moment::At(at), true) => Ok(time::date_ms(time::in_zone(at, zone).date_naive())),
            (Moment::At(at), false) => Ok(at),
            (Moment::Day(_), false) => Err(ToolError::invalid("a time is missing in start or end")),
        };
        let length = w.end - w.start;
        if let Some(s) = start {
            w.start = ms(s)?;
            // Only moved: it lasts as before.
            w.end = w.start + length;
        }
        if let Some(e) = end {
            w.end = ms(e)? + if days { DAY } else { 0 };
        }
        w.all_day = days;
        if w.end < w.start || (days && w.end == w.start) {
            return Err(ToolError::invalid("the event ends before it starts"));
        }
        Ok(())
    }
}

/// The people told of a change, apart from the user.
fn others<'a>(all: impl IntoIterator<Item = &'a Attendee>, me: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for a in all {
        if !a.email.eq_ignore_ascii_case(me) && !out.contains(&a.email) {
            out.push(a.email.clone());
        }
    }
    out
}

fn details(f: &EventFields, calendar: &str, guests: &[String]) -> Details {
    let mut d = Details::default()
        .fact("Quando", told(&f.when))
        .fact("Dove", f.location.clone())
        .fact("Calendario", calendar.to_owned())
        .fact("Invitati", guests.join(", "))
        .fact(
            "Videochiamata",
            match &f.call {
                Some(Call::Meet) => "Google Meet".to_owned(),
                Some(Call::Link { url }) => url.clone(),
                None => String::new(),
            },
        );
    d.text = Some(f.description.clone()).filter(|t| !t.trim().is_empty());
    d
}

fn title(f: &EventFields) -> String {
    if f.summary.trim().is_empty() {
        "un evento senza titolo".into()
    } else {
        format!("«{}»", cut(&f.summary, 80).0)
    }
}

/// People are told: at the level "with confirmation" the user decides.
fn ask_if(plan: Plan, others: &[String]) -> Plan {
    if others.is_empty() {
        plan
    } else {
        plan.sensitive(Limit::Changes)
    }
}

fn done(id: &str) -> ToolResult<Reply> {
    let mut reply = plain(&json!({ "done": true, "event_id": id }))?;
    reply.targets.push(id.to_owned());
    Ok(reply)
}

fn changed(ctx: &Ctx, account: i64) {
    commands::told(&ctx.app, Some(account));
    ctx.app.emit("calendar-changed", account);
}

pub async fn create_event(ctx: Ctx, raw: Map<String, Value>) -> ToolResult<Plan> {
    let a: Fields = args(raw)?;
    let all = visible(&ctx, None).await?;
    let calendar = if let Some(id) = &a.calendar_id {
        let id = Prefix::Calendar.parse(id)?;
        let found = all.into_iter().find(|c| c.id == id);
        found.ok_or_else(|| ToolError::not_found("Calendar"))?
    } else {
        let settings = ctx.store()?.read(flymail_store::settings::load).await?;
        let chosen = settings.calendar.default_calendar;
        all.iter()
            .find(|c| Some(c.id) == chosen && !c.read_only)
            .or_else(|| all.iter().find(|c| c.primary && !c.read_only))
            .or_else(|| all.iter().find(|c| !c.read_only))
            .cloned()
            .ok_or_else(|| ToolError::not_found("A calendar to write in"))?
    };
    let mut f = EventFields {
        summary: String::new(),
        description: String::new(),
        location: String::new(),
        when: When {
            start: 0,
            end: 0,
            all_day: false,
            time_zone: Some(time::local_zone().name().to_owned()),
        },
        recurrence: Vec::new(),
        attendees: Vec::new(),
        reminders: None,
        busy: true,
        call: None,
    };
    a.over(&mut f)?;
    if f.when.start == 0 {
        return Err(ToolError::invalid("start and end are needed"));
    }
    let f = commands::clean(f)?;
    let account = calendar.account_id;
    let me = ctx
        .store()?
        .read(move |c| flymail_store::mail::get_account(c, account));
    let me = me.await?.map(|a| a.email).unwrap_or_default();
    let others = others(&f.attendees, &me);
    let about = details(&f, &calendar.name, &others);
    let summary = format!("Creare l’evento {}", title(&f));
    let plan = Plan::new(move || async move {
        let id = ctx
            .edit(move |tx| {
                let me = commands::account_of(tx, calendar.id)?;
                edit::create(tx, &calendar, &f, &me)
            })
            .await?;
        changed(&ctx, account);
        done(&Handle { id, at: None }.to_string())
    })
    .need(account, Area::Calendar, Level::Confirm)
    .about(summary, about);
    Ok(ask_if(plan, &others))
}

/// The email of the account of an event.
async fn owner(ctx: &Ctx, o: &Opened) -> ToolResult<String> {
    let calendar = o.calendar.id;
    let me = ctx
        .edit(move |tx| commands::account_of(tx, calendar))
        .await?;
    Ok(me.email)
}

fn only_guest(o: &Opened, me: &str) -> ToolResult<()> {
    if commands::editable(&o.calendar, o.row.record.organizer.as_ref(), me) {
        Ok(())
    } else if o.calendar.read_only {
        Err(ToolError::invalid("this calendar can only be read"))
    } else {
        Err(ToolError::invalid(
            "only who organizes the event can change it: the user is a guest",
        ))
    }
}

pub async fn update_event(ctx: Ctx, raw: Map<String, Value>) -> ToolResult<Plan> {
    let a: Fields = args(raw)?;
    let (h, o) = open(&ctx, a.event_id.as_deref().unwrap_or_default()).await?;
    let me = owner(&ctx, &o).await?;
    let account = o.calendar.account_id;
    let mut f = o.fields.clone();
    a.over(&mut f)?;
    let f = commands::clean(f)?;
    // Only what was asked, on the event as it is when the user has decided.
    let patch = EventPatch::between(&o.fields, &f);
    if patch.is_empty() {
        return Err(ToolError::invalid("nothing to change"));
    }
    let others = others(o.fields.attendees.iter().chain(&f.attendees), &me);
    let about = details(&f, &o.calendar.name, &others);
    let summary = format!("Modificare l’evento {}", title(&o.fields));
    let scope = scope(a.scope);
    let allowed = only_guest(&o, &me);
    let plan = Plan::new(move || async move {
        allowed?;
        let id = ctx
            .edit(move |tx| {
                let now = edit::open(tx, h.id, h.at)?;
                let me = commands::account_of(tx, now.calendar.id)?;
                let mut fields = now.fields.clone();
                patch.apply(&mut fields);
                edit::update(tx, h.id, h.at, scope, &fields, &me)
            })
            .await?;
        changed(&ctx, account);
        if id == h.id {
            done(&h.to_string())
        } else {
            done(&Handle { id, at: None }.to_string())
        }
    })
    .need(account, Area::Calendar, Level::Confirm)
    .touching(vec![h.to_string()])
    .about(summary, about);
    Ok(ask_if(plan, &others))
}

#[derive(Deserialize)]
struct One {
    event_id: String,
    scope: Option<ScopeArg>,
    response: Option<Response>,
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Response {
    Accepted,
    Tentative,
    Declined,
}

pub async fn delete_event(ctx: Ctx, raw: Map<String, Value>) -> ToolResult<Plan> {
    let a: One = args(raw)?;
    let (h, o) = open(&ctx, &a.event_id).await?;
    let me = owner(&ctx, &o).await?;
    let account = o.calendar.account_id;
    let others = others(&o.fields.attendees, &me);
    let about = details(&o.fields, &o.calendar.name, &others);
    let summary = format!("Eliminare l’evento {}", title(&o.fields));
    let scope = scope(a.scope);
    let plan = Plan::new(move || async move {
        ctx.edit(move |tx| edit::delete(tx, h.id, h.at, scope))
            .await?;
        changed(&ctx, account);
        plain(&json!({ "done": true }))
    });
    Ok(plan
        .need(account, Area::Calendar, Level::Confirm)
        .touching(vec![h.to_string()])
        .about(summary, about)
        .sensitive(Limit::Changes))
}

pub async fn respond_to_event(ctx: Ctx, raw: Map<String, Value>) -> ToolResult<Plan> {
    let a: One = args(raw)?;
    let (h, o) = open(&ctx, &a.event_id).await?;
    let me = owner(&ctx, &o).await?;
    let account = o.calendar.account_id;
    let (answer, verb) = match a.response {
        Some(Response::Accepted) => (Answer::Accepted, "Accettare"),
        Some(Response::Tentative) => (Answer::Tentative, "Rispondere «forse» a"),
        Some(Response::Declined) => (Answer::Declined, "Rifiutare"),
        None => return Err(ToolError::invalid("response is missing")),
    };
    if !o
        .fields
        .attendees
        .iter()
        .any(|g| g.email.eq_ignore_ascii_case(&me))
    {
        return Err(ToolError::invalid("the user is not a guest of this event"));
    }
    let organizer = o.row.record.organizer.as_ref().map(|o| o.email.clone());
    let about =
        details(&o.fields, &o.calendar.name, &[]).fact("Organizza", organizer.unwrap_or_default());
    let summary = format!("{verb} l’invito {}", title(&o.fields));
    let scope = scope(a.scope);
    Ok(Plan::new(move || async move {
        ctx.edit(move |tx| edit::respond(tx, h.id, h.at, scope, answer, &me))
            .await?;
        changed(&ctx, account);
        done(&h.to_string())
    })
    .need(account, Area::Calendar, Level::Confirm)
    .touching(vec![h.to_string()])
    .about(summary, about)
    .sensitive(Limit::Changes))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fields(v: Value) -> Fields {
        serde_json::from_value(v).unwrap()
    }

    #[test]
    fn times_as_agents_write_them() {
        let rome = chrono_tz::Europe::Rome;
        let at = |t: &str| Moment::parse(t, rome).unwrap();
        assert_eq!(at("2026-03-02T15:00:00+01:00"), at("2026-03-02T15:00"));
        assert_eq!(at("2026-03-02T14:00:00Z"), at("2026-03-02 15:00"));
        assert!(matches!(at("2026-03-02"), Moment::Day(_)));
        assert!(Moment::parse("domani", rome).is_err());

        let mut w = When {
            start: 0,
            end: 3_600_000,
            all_day: false,
            time_zone: Some("Europe/Rome".into()),
        };
        // Moved: it lasts as before.
        fields(json!({ "start": "2026-03-02T15:00" }))
            .when(&mut w)
            .unwrap();
        assert_eq!((iso(w.start).len(), w.end - w.start), (25, 3_600_000));
        // Whole days: the last one is included, and comes back the same.
        let days = json!({ "start": "2026-03-02", "end": "2026-03-04" });
        fields(days).when(&mut w).unwrap();
        assert!(w.all_day);
        assert_eq!(w.end - w.start, 3 * DAY);
        assert_eq!(
            span(w.start, w.end, true),
            ("2026-03-02".into(), "2026-03-04".into())
        );
        for wrong in [
            json!({ "start": "2026-03-02T15:00" }),
            json!({ "end": "2026-03-01" }),
            json!({ "time_zone": "Marte/Olympus" }),
        ] {
            assert!(
                fields(wrong.clone()).when(&mut w.clone()).is_err(),
                "{wrong}"
            );
        }
    }
}
