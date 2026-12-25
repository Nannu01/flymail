//! iCalendar files: reading events, and changing only what the user changed.

use chrono::{Datelike, Utc};
use chrono_tz::Tz;
use flymail_core::mail::Address;
use flymail_core::pim::{
    Answer, Attendee, Call, EventFields, EventPatch, EventRecord, EventStatus, When,
};
use flymail_core::vobject::{Component, Property};

use crate::recur;
use crate::time::{self, DAY_MS, Moment, in_zone};

const PRODUCT: &str = "-//Flymail//Flymail//IT";
const RULES: [&str; 4] = ["RRULE", "RDATE", "EXDATE", "EXRULE"];

/// Hosts of video calls, to offer a "join" button whatever field the link is in.
const CALLS: [&str; 8] = [
    "meet.google.com",
    "zoom.us",
    "teams.microsoft.com",
    "teams.live.com",
    "webex.com",
    "facetime.apple.com",
    "whereby.com",
    "meet.jit.si",
];

/// Before the link in the notes of an event, so that every calendar shows it and any address
/// is recognized.
pub const CALL_LABEL: &str = "Videochiamata: ";

fn address_at(rest: &str) -> Option<url::Url> {
    let end = rest
        .find(|c: char| c.is_whitespace() || matches!(c, '"' | '<' | '>' | '\'' | ')'))
        .unwrap_or(rest.len());
    url::Url::parse(&rest[..end]).ok()
}

/// The first link to a video call in some texts.
#[must_use]
pub fn call_link<'a>(texts: impl IntoIterator<Item = &'a str>) -> Option<String> {
    for text in texts {
        for (at, _) in text.match_indices(CALL_LABEL) {
            let found = address_at(&text[at + CALL_LABEL.len()..]);
            if let Some(url) = found.filter(|u| u.scheme() == "https") {
                return Some(url.to_string());
            }
        }
        for (at, _) in text.match_indices("https://") {
            let Some(url) = address_at(&text[at..]) else {
                continue;
            };
            let host = url.host_str().unwrap_or_default();
            if url.path().len() > 1
                && CALLS
                    .iter()
                    .any(|c| host == *c || host.ends_with(&format!(".{c}")))
            {
                return Some(url.to_string());
            }
        }
    }
    None
}

fn events(file: &Component) -> impl Iterator<Item = &Component> {
    file.children.iter().filter(|c| c.name == "VEVENT")
}

/// The calendar in a file.
#[must_use]
pub fn open(text: &str) -> Option<Component> {
    Component::parse(text)
        .into_iter()
        .find(|c| c.name == "VCALENDAR")
}

fn moment(event: &Component, file: &Component, name: &str) -> Option<Moment> {
    time::moments(event.get(name)?, file).into_iter().next()
}

fn when_of(event: &Component, file: &Component) -> Option<When> {
    let start = moment(event, file, "DTSTART")?;
    let end = moment(event, file, "DTEND").map(|m| m.ms).or_else(|| {
        let length = time::parse_duration(&event.get("DURATION")?.value)?;
        Some(start.ms + length)
    });
    let shortest = if start.date { DAY_MS } else { 0 };
    Some(When {
        start: start.ms,
        end: end.unwrap_or(start.ms + shortest).max(start.ms + shortest),
        all_day: start.date,
        time_zone: start.zone.map(|z| z.name().to_owned()),
    })
}

fn address_of(p: &Property) -> Option<Address> {
    let value = p.value.trim();
    let mail = value
        .get(..7)
        .filter(|s| s.eq_ignore_ascii_case("mailto:"))
        .map(|_| &value[7..]);
    let email = mail.or_else(|| p.param("EMAIL"))?.trim();
    email.contains('@').then(|| Address {
        name: p
            .param("CN")
            .map(str::trim)
            .filter(|n| !n.is_empty() && !n.eq_ignore_ascii_case(email))
            .map(str::to_owned),
        email: email.to_owned(),
    })
}

fn attendee_of(p: &Property) -> Option<Attendee> {
    let a = address_of(p)?;
    Some(Attendee {
        name: a.name,
        email: a.email,
        answer: p
            .param("PARTSTAT")
            .map_or(Answer::NeedsAction, Answer::from_partstat),
        optional: p.param("ROLE") == Some("OPT-PARTICIPANT"),
    })
}

/// Minutes before the start; `None` for an alarm at a fixed time, or after.
fn alarm_minutes(alarm: &Component) -> Option<u32> {
    let trigger = alarm.get("TRIGGER")?;
    if alarm
        .text("ACTION")
        .is_some_and(|a| a.eq_ignore_ascii_case("NONE"))
        || trigger.param("RELATED") == Some("END")
    {
        return None;
    }
    u32::try_from(-time::parse_duration(&trigger.value)? / 60_000).ok()
}

fn record(event: &Component, file: &Component, remote_id: &str, me: &str) -> Option<EventRecord> {
    let when = when_of(event, file)?;
    let at = moment(event, file, "RECURRENCE-ID");
    let attendees: Vec<Attendee> = event.all("ATTENDEE").filter_map(attendee_of).collect();
    let organizer = event.get("ORGANIZER").and_then(address_of);
    let summary = event.text("SUMMARY").unwrap_or_default();
    let description = event.text("DESCRIPTION").unwrap_or_default();
    let location = event.text("LOCATION").unwrap_or_default();
    let mine = organizer
        .as_ref()
        .is_some_and(|o| o.email.eq_ignore_ascii_case(me));
    let conference = ["X-GOOGLE-CONFERENCE", "CONFERENCE", "URL"]
        .iter()
        .filter_map(|n| event.get(n))
        .map(|p| p.value.clone())
        .collect::<Vec<_>>();
    let conference_url = call_link(
        conference
            .iter()
            .map(String::as_str)
            .chain([location.as_str(), description.as_str()]),
    );
    let mut reminders: Vec<u32> = event
        .children
        .iter()
        .filter(|c| c.name == "VALARM")
        .filter_map(alarm_minutes)
        .collect();
    reminders.sort_unstable();
    reminders.dedup();
    Some(EventRecord {
        remote_id: remote_id.to_owned(),
        uid: event.text("UID").unwrap_or_default(),
        etag: None,
        series: at.map(|_| remote_id.to_owned()),
        recurrence_id: at.map(|m| m.ms),
        status: event
            .text("STATUS")
            .map_or(EventStatus::Confirmed, |s| EventStatus::parse(&s)),
        my_answer: attendees
            .iter()
            .find(|a| a.email.eq_ignore_ascii_case(me))
            .map(|a| a.answer)
            .filter(|_| !mine),
        organizer,
        fields: EventFields {
            summary,
            description,
            location,
            when,
            recurrence: if at.is_some() {
                Vec::new()
            } else {
                event
                    .props
                    .iter()
                    .filter(|p| RULES.contains(&p.name.as_str()))
                    .map(recur::line)
                    .collect()
            },
            attendees,
            reminders: Some(reminders),
            busy: !event
                .text("TRANSP")
                .is_some_and(|t| t.eq_ignore_ascii_case("TRANSPARENT")),
            call: conference_url.map(Call::from),
        },
    })
}

/// The events of a file: the event itself first, then its changed occurrences.
#[must_use]
pub fn read(file: &Component, remote_id: &str, me: &str) -> Vec<EventRecord> {
    let mut all: Vec<EventRecord> = events(file)
        .filter_map(|e| record(e, file, remote_id, me))
        .collect();
    all.sort_by_key(|r| r.recurrence_id);
    all
}

// ---------------------------------------------------------------------------------------------
// Writing

/// A new event in a file of its own. The user is its organizer if there are guests.
#[must_use]
pub fn create(fields: &EventFields, uid: &str, me: &Address) -> Component {
    let mut file = Component::new("VCALENDAR");
    file.props = vec![
        Property::new("VERSION", "2.0"),
        Property::new("PRODID", PRODUCT),
        Property::new("CALSCALE", "GREGORIAN"),
    ];
    let mut event = Component::new("VEVENT");
    event.props.push(Property::text("UID", uid));
    apply(&mut event, &whole(fields), me);
    touch(&mut event, false);
    file.children.push(event);
    describe_zones(&mut file);
    file
}

fn whole(f: &EventFields) -> EventPatch {
    EventPatch {
        summary: Some(f.summary.clone()),
        description: Some(f.description.clone()),
        location: Some(f.location.clone()),
        when: Some(f.when.clone()),
        recurrence: Some(f.recurrence.clone()),
        attendees: Some(f.attendees.clone()),
        reminders: Some(f.reminders.clone()),
        busy: Some(f.busy),
        call: Some(f.call.clone()),
    }
}

/// `DTSTAMP`, and one more revision when the guests must look again.
fn touch(event: &mut Component, revised: bool) {
    let now = time::utc_stamp(Utc::now().timestamp_millis());
    for name in ["DTSTAMP", "LAST-MODIFIED"] {
        event.set(name, [Property::new(name, now.clone())]);
    }
    if revised {
        let n: u32 = event
            .get("SEQUENCE")
            .and_then(|p| p.value.trim().parse().ok())
            .unwrap_or(0);
        event.set("SEQUENCE", [Property::new("SEQUENCE", (n + 1).to_string())]);
    }
}

fn apply(event: &mut Component, patch: &EventPatch, me: &Address) {
    for (name, value) in [
        ("SUMMARY", &patch.summary),
        ("DESCRIPTION", &patch.description),
        ("LOCATION", &patch.location),
    ] {
        if let Some(v) = value {
            event.set_text(name, v);
            if name == "DESCRIPTION" {
                // Outlook's copy in HTML would show the old text.
                event.set("X-ALT-DESC", []);
            }
        }
    }
    if let Some(when) = &patch.when {
        let tz = when.time_zone.as_deref().and_then(time::zone);
        for (name, ms) in [("DTSTART", when.start), ("DTEND", when.end)] {
            event.set(name, [time::property(name, ms, when.all_day, tz)]);
        }
        event.set("DURATION", []);
    }
    if let Some(rules) = &patch.recurrence {
        event.props.retain(|p| !RULES.contains(&p.name.as_str()));
        let text = format!("BEGIN:X\n{}\nEND:X", rules.join("\n"));
        event.props.extend(
            Component::parse(&text)
                .into_iter()
                .flat_map(|c| c.props)
                .filter(|p| RULES.contains(&p.name.as_str())),
        );
    }
    if let Some(guests) = &patch.attendees {
        set_guests(event, guests, me);
    }
    if let Some(reminders) = &patch.reminders {
        event
            .children
            .retain(|c| c.name != "VALARM" || alarm_minutes(c).is_none());
        for minutes in reminders.iter().flatten() {
            let mut alarm = Component::new("VALARM");
            alarm.props = vec![
                Property::new("ACTION", "DISPLAY"),
                Property::new("TRIGGER", format!("-PT{minutes}M")),
                Property::text("DESCRIPTION", "Promemoria"),
            ];
            event.children.push(alarm);
        }
    }
    if let Some(busy) = patch.busy {
        let value = if busy { "OPAQUE" } else { "TRANSPARENT" };
        event.set("TRANSP", [Property::new("TRANSP", value)]);
    }
    if patch.call.is_some() {
        // The new link is in the notes: the old one must not win over it.
        event.set("CONFERENCE", []);
        event.set("X-GOOGLE-CONFERENCE", []);
        if event
            .get("URL")
            .is_some_and(|p| call_link([p.value.as_str()]).is_some())
        {
            event.set("URL", []);
        }
    }
}

/// Guests already there keep their own properties (answers, delegations…).
fn set_guests(event: &mut Component, guests: &[Attendee], me: &Address) {
    let old: Vec<Property> = event.all("ATTENDEE").cloned().collect();
    let new = guests.iter().map(|g| {
        let mut p = old
            .iter()
            .find(|p| address_of(p).is_some_and(|a| a.email.eq_ignore_ascii_case(&g.email)))
            .cloned()
            .unwrap_or_else(|| {
                let mut p = Property::new("ATTENDEE", format!("mailto:{}", g.email));
                p.set_param("CN", Some(g.name.as_deref().unwrap_or(&g.email)));
                p.set_param("PARTSTAT", Some(g.answer.as_partstat()));
                p.set_param("RSVP", Some("TRUE"));
                p
            });
        p.set_param(
            "ROLE",
            Some(if g.optional {
                "OPT-PARTICIPANT"
            } else {
                "REQ-PARTICIPANT"
            }),
        );
        p
    });
    let new: Vec<Property> = new.collect();
    if new.is_empty() {
        event.set("ATTENDEE", []);
        event.set("ORGANIZER", []);
        return;
    }
    event.set("ATTENDEE", new);
    if event.get("ORGANIZER").is_none() {
        let mut p = Property::new("ORGANIZER", format!("mailto:{}", me.email));
        p.set_param("CN", Some(me.name.as_deref().unwrap_or(&me.email)));
        event.props.push(p);
    }
}

fn at_of(event: &Component, file: &Component) -> Option<i64> {
    moment(event, file, "RECURRENCE-ID").map(|m| m.ms)
}

fn position(file: &Component, at: Option<i64>) -> Option<usize> {
    file.children
        .iter()
        .position(|c| c.name == "VEVENT" && at_of(c, file) == at)
}

/// The occurrence at `at` as an event of its own, made from the series if it is not there yet.
fn occurrence(file: &mut Component, at: i64) -> Option<usize> {
    if let Some(i) = position(file, Some(at)) {
        return Some(i);
    }
    let master = &file.children[position(file, None)?];
    let when = when_of(master, file)?;
    let mut one = master.clone();
    one.props.retain(|p| !RULES.contains(&p.name.as_str()));
    let tz = when.time_zone.as_deref().and_then(time::zone);
    let day = &when;
    for (name, ms) in [
        ("DTSTART", at),
        ("DTEND", at + day.end - day.start),
        ("RECURRENCE-ID", at),
    ] {
        one.set(name, [time::property(name, ms, day.all_day, tz)]);
    }
    one.set("DURATION", []);
    file.children.push(one);
    Some(file.children.len() - 1)
}

/// Changes an event, or one occurrence of it. False if it is not there.
pub fn update(file: &mut Component, at: Option<i64>, patch: &EventPatch, me: &Address) -> bool {
    let index = match at {
        Some(t) => occurrence(file, t),
        None => {
            position(file, None).or_else(|| file.children.iter().position(|c| c.name == "VEVENT"))
        }
    };
    let Some(index) = index else {
        return false;
    };
    let event = &mut file.children[index];
    apply(event, patch, me);
    let revised = patch.when.is_some() || patch.recurrence.is_some() || patch.location.is_some();
    touch(event, revised);
    if at.is_none() && (patch.when.is_some() || patch.recurrence.is_some()) {
        drop_orphans(file);
    }
    describe_zones(file);
    true
}

/// Changed occurrences whose day is no longer one of the series'.
fn drop_orphans(file: &mut Component) {
    let Some((when, lines)) = position(file, None).and_then(|i| {
        let r = record(&file.children[i], file, "", "")?;
        Some((r.fields.when, r.fields.recurrence))
    }) else {
        return;
    };
    let keep: Vec<bool> = file
        .children
        .iter()
        .map(|c| {
            c.name != "VEVENT" || at_of(c, file).is_none_or(|t| is_occurrence(&when, &lines, t))
        })
        .collect();
    let mut keep = keep.into_iter();
    file.children.retain(|_| keep.next().unwrap_or(true));
}

/// True if a series takes place at that moment.
#[must_use]
pub fn is_occurrence(when: &When, lines: &[String], at: i64) -> bool {
    recur::occurrences(when, lines, at, at + 1).contains(&at)
}

/// Takes one occurrence away.
pub fn cancel(file: &mut Component, at: i64) -> bool {
    let Some(master) = position(file, None) else {
        // Invited to a single occurrence: nothing is left without it.
        return false;
    };
    let Some(when) = when_of(&file.children[master], file) else {
        return false;
    };
    let tz = when.time_zone.as_deref().and_then(time::zone);
    let event = &mut file.children[master];
    event
        .props
        .push(time::property("EXDATE", at, when.all_day, tz));
    touch(event, true);
    if let Some(i) = position(file, Some(at)) {
        file.children.remove(i);
    }
    true
}

/// The user's answer to an invitation, for the whole event or one occurrence. False if they
/// are not among the guests.
pub fn respond(file: &mut Component, at: Option<i64>, me: &str, answer: Answer) -> bool {
    let set = |event: &mut Component| {
        let mut found = false;
        for p in event.props.iter_mut().filter(|p| p.name == "ATTENDEE") {
            if address_of(p).is_some_and(|a| a.email.eq_ignore_ascii_case(me)) {
                p.set_param("PARTSTAT", Some(answer.as_partstat()));
                p.set_param("RSVP", None);
                found = true;
            }
        }
        if found {
            touch(event, false);
        }
        found
    };
    if let Some(t) = at {
        return occurrence(file, t).is_some_and(|i| set(&mut file.children[i]));
    }
    let mut any = false;
    for event in file.children.iter_mut().filter(|c| c.name == "VEVENT") {
        any |= set(event);
    }
    any
}

/// Every zone named in the events has its rules in the file.
fn describe_zones(file: &mut Component) {
    let named: Vec<(String, i32)> = events(file)
        .flat_map(|e| {
            let year = when_of(e, file).map_or(1970, |w| in_zone(w.start, Tz::UTC).year());
            e.props
                .iter()
                .filter_map(move |p| Some((p.param("TZID")?.to_owned(), year)))
        })
        .collect();
    for (name, year) in named {
        let there = file.children.iter().any(|c| {
            c.name == "VTIMEZONE" && c.get("TZID").is_some_and(|p| p.value.trim() == name)
        });
        if !there && let Ok(tz) = name.parse::<Tz>() {
            // Before the events, where simpler programs look for them.
            file.children.insert(0, time::vtimezone(tz, year));
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Invitations by mail (RFC 6047)

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    Request,
    Cancel,
    Reply,
    /// Something to look at: nobody waits for an answer.
    Publish,
}

#[derive(Debug, Clone)]
pub struct Invitation {
    pub method: Method,
    pub event: EventRecord,
}

/// Reads the calendar part of a message.
#[must_use]
pub fn invitation(text: &str, me: &str) -> Option<Invitation> {
    let file = open(text)?;
    let method = match file
        .text("METHOD")
        .unwrap_or_default()
        .to_uppercase()
        .as_str()
    {
        "REQUEST" => Method::Request,
        "CANCEL" => Method::Cancel,
        "REPLY" => Method::Reply,
        _ => Method::Publish,
    };
    let event = read(&file, "", me).into_iter().next()?;
    Some(Invitation { method, event })
}

/// The answer to send to who invited the user.
#[must_use]
pub fn reply(text: &str, me: &Address, answer: Answer) -> Option<String> {
    const KEPT: [&str; 7] = [
        "UID",
        "SEQUENCE",
        "RECURRENCE-ID",
        "DTSTART",
        "DTEND",
        "SUMMARY",
        "ORGANIZER",
    ];
    let mut file = open(text)?;
    file.props = vec![
        Property::new("VERSION", "2.0"),
        Property::new("PRODID", PRODUCT),
        Property::new("METHOD", "REPLY"),
    ];
    for event in file.children.iter_mut().filter(|c| c.name == "VEVENT") {
        event.props.retain(|p| KEPT.contains(&p.name.as_str()));
        event.children.clear();
        event.props.push(
            Property::new("ATTENDEE", format!("mailto:{}", me.email))
                .with("CN", me.name.as_deref().unwrap_or(&me.email))
                .with("PARTSTAT", answer.as_partstat()),
        );
        touch(event, false);
        event.set("LAST-MODIFIED", []);
    }
    events(&file).next()?;
    Some(file.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    const ME: &str = "anna@icloud.com";

    fn me() -> Address {
        Address {
            name: Some("Anna Bruni".into()),
            email: ME.into(),
        }
    }

    const LESSON: &str = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Apple//IT\r\n\
        BEGIN:VEVENT\r\nUID:lezione-1\r\nSUMMARY:Analisi\r\n\
        DTSTART;TZID=Europe/Rome:20260302T103000\r\nDURATION:PT1H30M\r\n\
        RRULE:FREQ=WEEKLY;BYDAY=MO\r\nX-APPLE-STRUCTURED-LOCATION;X-TITLE=\"Aula 7\":geo:45,7\r\n\
        BEGIN:VALARM\r\nACTION:DISPLAY\r\nTRIGGER:-PT15M\r\nEND:VALARM\r\nEND:VEVENT\r\n\
        BEGIN:VEVENT\r\nUID:lezione-1\r\nSUMMARY:Analisi (in aula 2)\r\n\
        RECURRENCE-ID;TZID=Europe/Rome:20260309T103000\r\n\
        DTSTART;TZID=Europe/Rome:20260310T083000\r\nDTEND;TZID=Europe/Rome:20260310T100000\r\n\
        END:VEVENT\r\nEND:VCALENDAR\r\n";

    fn at(s: &str) -> i64 {
        time::parse_value(s, Some(Tz::Europe__Rome)).unwrap().ms
    }

    #[test]
    fn reads_a_series_with_a_moved_day() {
        let all = read(&open(LESSON).unwrap(), "/c/1.ics", ME);
        assert_eq!(all.len(), 2);
        let f = &all[0].fields;
        assert_eq!(f.when.end - f.when.start, 90 * 60_000);
        assert_eq!(f.recurrence, ["RRULE:FREQ=WEEKLY;BYDAY=MO"]);
        assert_eq!(f.reminders, Some(vec![15]));
        assert_eq!(all[1].recurrence_id, Some(at("20260309T103000")));
        assert_eq!(all[1].series.as_deref(), Some("/c/1.ics"));
    }

    #[test]
    fn changes_only_what_it_is_told() {
        let mut file = open(LESSON).unwrap();
        let patch = EventPatch {
            summary: Some("Analisi 2; recupero".into()),
            ..EventPatch::default()
        };
        assert!(update(&mut file, None, &patch, &me()));
        let text = file.to_string();
        assert!(text.contains("SUMMARY:Analisi 2\\; recupero"));
        assert!(text.contains("X-APPLE-STRUCTURED-LOCATION;X-TITLE=\"Aula 7\":geo:45,7"));
        assert!(text.contains("DURATION:PT1H30M"));
        assert!(text.contains("SUMMARY:Analisi (in aula 2)"));
        assert_eq!(text.matches("BEGIN:VTIMEZONE").count(), 1);
    }

    #[test]
    fn one_occurrence_changes_or_goes_away_alone() {
        let mut file = open(LESSON).unwrap();
        let t = at("20260323T103000");
        let patch = EventPatch {
            location: Some("Aula 5".into()),
            ..EventPatch::default()
        };
        assert!(update(&mut file, Some(t), &patch, &me()));
        let all = read(&file, "x", ME);
        assert_eq!(all.len(), 3);
        assert_eq!(all[2].fields.location, "Aula 5");
        assert_eq!(all[2].fields.when.start, t);
        assert_eq!(all[2].fields.when.end, t + 90 * 60_000);
        assert_eq!(all[0].fields.location, "");

        assert!(cancel(&mut file, t));
        let all = read(&file, "x", ME);
        assert_eq!(all.len(), 2);
        assert!(!is_occurrence(
            &all[0].fields.when,
            &all[0].fields.recurrence,
            t
        ));
    }

    #[test]
    fn moving_the_series_forgets_days_it_no_longer_has() {
        let mut file = open(LESSON).unwrap();
        let old = read(&file, "", ME)[0].fields.when.clone();
        let new = When {
            start: old.start + DAY_MS,
            end: old.end + DAY_MS,
            ..old.clone()
        };
        let patch = EventPatch {
            recurrence: Some(recur::shift(
                &old,
                &new,
                &["RRULE:FREQ=WEEKLY;BYDAY=MO".into()],
            )),
            when: Some(new),
            ..EventPatch::default()
        };
        assert!(update(&mut file, None, &patch, &me()));
        let all = read(&file, "", ME);
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].fields.recurrence, ["RRULE:FREQ=WEEKLY;BYDAY=TU"]);
        assert!(!file.to_string().contains("DURATION"));
    }

    #[test]
    fn a_new_event_reads_back_the_same() {
        let fields = EventFields {
            summary: "Cena".into(),
            description: "Portare:\n- vino, pane".into(),
            location: "https://us02web.zoom.us/j/123".into(),
            when: When {
                start: at("20260724T200000"),
                end: at("20260724T230000"),
                all_day: false,
                time_zone: Some("Europe/Rome".into()),
            },
            recurrence: vec!["RRULE:FREQ=YEARLY".into()],
            attendees: vec![Attendee {
                name: Some("Luca".into()),
                email: "luca@x.it".into(),
                answer: Answer::NeedsAction,
                optional: true,
            }],
            reminders: Some(vec![30]),
            busy: false,
            call: Some("https://us02web.zoom.us/j/123".to_owned().into()),
        };
        let text = create(&fields, "u1", &me()).to_string();
        let back = &read(&open(&text).unwrap(), "", ME)[0];
        assert_eq!(back.fields, fields);
        assert_eq!(back.organizer.as_ref().unwrap().email, ME);
    }

    #[test]
    fn answers_an_invitation() {
        let invite = "BEGIN:VCALENDAR\nMETHOD:REQUEST\nBEGIN:VEVENT\nUID:i-1\nSEQUENCE:2\n\
            DTSTART:20260601T080000Z\nDTEND:20260601T090000Z\nSUMMARY:Colloquio\n\
            ORGANIZER;CN=Mario:mailto:mario@x.it\n\
            ATTENDEE;PARTSTAT=NEEDS-ACTION;RSVP=TRUE:MAILTO:Anna@iCloud.com\n\
            ATTENDEE;PARTSTAT=ACCEPTED:mailto:mario@x.it\nEND:VEVENT\nEND:VCALENDAR";
        let i = invitation(invite, ME).unwrap();
        assert_eq!(i.method, Method::Request);
        assert_eq!(i.event.my_answer, Some(Answer::NeedsAction));
        let text = reply(invite, &me(), Answer::Accepted).unwrap();
        assert!(text.contains("METHOD:REPLY"));
        assert!(text.contains("PARTSTAT=ACCEPTED:mailto:anna@icloud.com"));
        assert!(text.contains("SEQUENCE:2"));
        assert_eq!(text.matches("ATTENDEE").count(), 1);

        let mut file = open(invite).unwrap();
        assert!(respond(&mut file, None, ME, Answer::Declined));
        assert_eq!(read(&file, "", ME)[0].my_answer, Some(Answer::Declined));
        assert!(!respond(&mut file, None, "altri@x.it", Answer::Accepted));
    }

    #[test]
    fn finds_calls_but_not_lookalikes() {
        assert_eq!(
            call_link(["Entra: <a href=\"https://meet.google.com/abc-def\">qui</a>"]).as_deref(),
            Some("https://meet.google.com/abc-def")
        );
        assert!(call_link(["https://meet.google.com.evil.example/abc"]).is_none());
    }
}
