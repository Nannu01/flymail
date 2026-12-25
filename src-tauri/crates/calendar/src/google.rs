//! Google Calendar API v3.

use chrono::{DateTime, SecondsFormat};
use chrono_tz::Tz;
use flymail_auth::api::{ApiError, GoogleApi};
use flymail_core::mail::Address;
use flymail_core::pim::{
    Answer, Attendee, Call, EventFields, EventPatch, EventRecord, EventStatus, When,
};
use flymail_store::pim::CalendarRecord;
use reqwest::Method;
use serde_json::{Map, Value, json};
use url::Url;

use crate::ics::call_link;
use crate::time::{self, date_stamp, in_zone, utc_stamp};

#[derive(Debug, Clone)]
pub struct GoogleCalendar {
    api: GoogleApi,
    base: Url,
}

/// A page of what changed in a calendar.
#[derive(Debug, Default)]
pub struct Page {
    pub items: Vec<Item>,
    pub next_page: Option<String>,
    pub sync_token: Option<String>,
}

#[derive(Debug)]
pub enum Item {
    Event(Box<EventRecord>),
    /// The event, with all its occurrences, is no longer there.
    Gone(String),
}

fn text(v: &Value, key: &str) -> String {
    v[key].as_str().unwrap_or_default().to_owned()
}

/// `{"date": …}` or `{"dateTime": …, "timeZone": …}`: milliseconds, all day, zone.
fn moment(v: &Value) -> Option<(i64, bool, Option<String>)> {
    if let Some(date) = v["date"].as_str() {
        let m = time::parse_value(&date.replace('-', ""), None)?;
        return Some((m.ms, true, None));
    }
    let at = DateTime::parse_from_rfc3339(v["dateTime"].as_str()?).ok()?;
    let zone = v["timeZone"].as_str().and_then(time::zone);
    Some((
        at.timestamp_millis(),
        false,
        zone.filter(|z| *z != Tz::UTC).map(|z| z.name().to_owned()),
    ))
}

fn answer_of(status: &str) -> Answer {
    match status {
        "accepted" => Answer::Accepted,
        "tentative" => Answer::Tentative,
        "declined" => Answer::Declined,
        _ => Answer::NeedsAction,
    }
}

fn answer_name(a: Answer) -> &'static str {
    match a {
        Answer::NeedsAction => "needsAction",
        Answer::Accepted => "accepted",
        Answer::Tentative => "tentative",
        Answer::Declined => "declined",
    }
}

fn person(v: &Value) -> Option<Address> {
    Some(Address {
        name: v["displayName"].as_str().map(str::to_owned),
        email: v["email"].as_str()?.to_owned(),
    })
}

fn attendee(v: &Value) -> Option<Attendee> {
    let a = person(v)?;
    Some(Attendee {
        name: a.name,
        email: a.email,
        answer: answer_of(v["responseStatus"].as_str().unwrap_or_default()),
        optional: v["optional"] == true,
    })
}

/// An event of the API. `None` for what cannot be shown.
#[must_use]
pub fn read(v: &Value) -> Option<Item> {
    let id = v["id"].as_str()?.to_owned();
    let series = v["recurringEventId"].as_str().map(str::to_owned);
    let planned = moment(&v["originalStartTime"]);
    let cancelled = v["status"] == "cancelled";
    if cancelled && series.is_none() {
        return Some(Item::Gone(id));
    }
    // A cancelled occurrence may come with nothing but when it was planned.
    let (start, all_day, time_zone) = moment(&v["start"]).or_else(|| planned.clone())?;
    let end = moment(&v["end"]).map_or(start, |m| m.0).max(start);
    let attendees: Vec<Attendee> = v["attendees"]
        .as_array()
        .map(|all| all.iter().filter_map(attendee).collect())
        .unwrap_or_default();
    let me = v["attendees"]
        .as_array()
        .and_then(|all| all.iter().find(|a| a["self"] == true));
    let mine = v["organizer"]["self"] == true;
    let description = text(v, "description");
    let location = text(v, "location");
    let video = v["conferenceData"]["entryPoints"]
        .as_array()
        .and_then(|all| all.iter().find(|e| e["entryPointType"] == "video"))
        .and_then(|e| e["uri"].as_str())
        .or_else(|| v["hangoutLink"].as_str())
        .map(str::to_owned)
        .or_else(|| call_link([location.as_str(), description.as_str()]))
        .map(Call::from)
        // Google answers before the call is ready; the next changes bring the link.
        .or_else(|| {
            (v["conferenceData"]["createRequest"]["status"]["statusCode"] == "pending")
                .then_some(Call::Meet)
        });
    let reminders = (v["reminders"]["useDefault"] != true).then(|| {
        v["reminders"]["overrides"]
            .as_array()
            .map(|all| {
                all.iter()
                    .filter_map(|r| u32::try_from(r["minutes"].as_u64()?).ok())
                    .collect()
            })
            .unwrap_or_default()
    });
    Some(Item::Event(Box::new(EventRecord {
        uid: text(v, "iCalUID"),
        etag: v["etag"].as_str().map(str::to_owned),
        recurrence_id: series.as_ref().and(planned).map(|p| p.0),
        series,
        status: if cancelled {
            EventStatus::Cancelled
        } else {
            EventStatus::parse(v["status"].as_str().unwrap_or_default())
        },
        organizer: person(&v["organizer"]),
        my_answer: me
            .filter(|_| !mine)
            .map(|a| answer_of(a["responseStatus"].as_str().unwrap_or_default())),
        remote_id: id,
        fields: EventFields {
            summary: text(v, "summary"),
            description,
            location,
            when: When {
                start,
                end,
                all_day,
                time_zone,
            },
            recurrence: v["recurrence"]
                .as_array()
                .map(|all| {
                    all.iter()
                        .filter_map(|l| l.as_str().map(str::to_owned))
                        .collect()
                })
                .unwrap_or_default(),
            attendees,
            reminders,
            busy: v["transparency"] != "transparent",
            call: video,
        },
    })))
}

fn write_moment(ms: i64, when: &When) -> Value {
    // The form not used is cleared: an all-day event may become a timed one.
    if when.all_day {
        let d = in_zone(ms, Tz::UTC).format("%Y-%m-%d").to_string();
        return json!({ "date": d, "dateTime": null, "timeZone": null });
    }
    let tz = when
        .time_zone
        .as_deref()
        .and_then(time::zone)
        .unwrap_or(Tz::UTC);
    json!({
        "date": null,
        "dateTime": in_zone(ms, tz).to_rfc3339_opts(SecondsFormat::Secs, true),
        "timeZone": tz.name(),
    })
}

fn write_attendee(a: &Attendee) -> Value {
    json!({
        "email": a.email,
        "displayName": a.name,
        "optional": a.optional,
        "responseStatus": answer_name(a.answer),
    })
}

/// The body of a change. `current` is the event on the server, needed to change the guests
/// without losing what Google knows about them.
#[must_use]
pub fn write(p: &EventPatch, current: Option<&Value>) -> Value {
    let mut out = Map::new();
    for (key, value) in [
        ("summary", &p.summary),
        ("description", &p.description),
        ("location", &p.location),
    ] {
        if let Some(v) = value {
            out.insert(key.into(), json!(v));
        }
    }
    if let Some(w) = &p.when {
        out.insert("start".into(), write_moment(w.start, w));
        out.insert("end".into(), write_moment(w.end, w));
    }
    if let Some(lines) = &p.recurrence {
        out.insert("recurrence".into(), json!(lines));
    }
    if let Some(guests) = &p.attendees {
        let old = current.and_then(|c| c["attendees"].as_array());
        let all: Vec<Value> = guests
            .iter()
            .map(|g| {
                let known = old.and_then(|all| {
                    all.iter().find(|a| {
                        a["email"]
                            .as_str()
                            .is_some_and(|e| e.eq_ignore_ascii_case(&g.email))
                    })
                });
                known.map_or_else(
                    || write_attendee(g),
                    |a| {
                        let mut a = a.clone();
                        a["optional"] = json!(g.optional);
                        a
                    },
                )
            })
            .collect();
        out.insert("attendees".into(), json!(all));
    }
    if let Some(r) = &p.reminders {
        let overrides: Vec<Value> = r
            .iter()
            .flatten()
            .map(|m| json!({ "method": "popup", "minutes": m }))
            .collect();
        out.insert(
            "reminders".into(),
            json!({ "useDefault": r.is_none(), "overrides": overrides }),
        );
    }
    if let Some(busy) = p.busy {
        let v = if busy { "opaque" } else { "transparent" };
        out.insert("transparency".into(), json!(v));
    }
    if let Some(call) = &p.call {
        // Links to other calls are in the notes (`edit.rs`): Google only makes its own.
        let data = if *call == Some(Call::Meet) {
            json!({ "createRequest": {
                "requestId": new_id(),
                "conferenceSolutionKey": { "type": "hangoutsMeet" },
            }})
        } else {
            Value::Null
        };
        out.insert("conferenceData".into(), data);
    }
    Value::Object(out)
}

/// The id Google gives to an occurrence of a series.
#[must_use]
pub fn instance_id(series: &str, at: i64, all_day: bool) -> String {
    let stamp = if all_day {
        date_stamp(at)
    } else {
        utc_stamp(at)
    };
    format!("{series}_{stamp}")
}

/// A new event id: chosen here, so that sending it twice does not make two events.
#[must_use]
pub fn new_id() -> String {
    let mut bytes = [0_u8; 26];
    // Without random numbers the operating system itself does not work.
    getrandom::fill(&mut bytes).expect("the system gives random numbers");
    bytes
        .iter()
        .map(|b| char::from(b"0123456789abcdefghijklmnopqrstuv"[usize::from(b % 32)]))
        .collect()
}

impl GoogleCalendar {
    #[must_use]
    pub fn new(api: GoogleApi) -> Self {
        let base = Url::parse("https://www.googleapis.com/calendar/v3/").expect("static URL");
        Self::with_base(api, base)
    }

    #[must_use]
    pub fn with_base(api: GoogleApi, base: Url) -> Self {
        Self { api, base }
    }

    fn url(&self, path: &[&str], query: &[(&str, &str)]) -> Url {
        let mut url = self.base.clone();
        if let Ok(mut segments) = url.path_segments_mut() {
            segments.pop_if_empty().extend(path);
        }
        if !query.is_empty() {
            url.query_pairs_mut().extend_pairs(query);
        }
        url
    }

    pub async fn calendars(&self) -> Result<Vec<CalendarRecord>, ApiError> {
        let mut out = Vec::new();
        let mut page = String::new();
        loop {
            let mut query = vec![("maxResults", "250")];
            if !page.is_empty() {
                query.push(("pageToken", &page));
            }
            let url = self.url(&["users", "me", "calendarList"], &query);
            let answer: Value = self.api.get(url).await?;
            for c in answer["items"].as_array().into_iter().flatten() {
                let role = c["accessRole"].as_str().unwrap_or_default();
                // Only when others are busy: nothing to show.
                if role == "freeBusyReader" || c["deleted"] == true {
                    continue;
                }
                let name = c["summaryOverride"].as_str().or(c["summary"].as_str());
                out.push(CalendarRecord {
                    remote_id: text(c, "id"),
                    name: name.unwrap_or("Calendario").to_owned(),
                    color: c["backgroundColor"].as_str().map(str::to_owned),
                    time_zone: c["timeZone"].as_str().map(str::to_owned),
                    primary: c["primary"] == true,
                    read_only: !matches!(role, "owner" | "writer"),
                    visible: c["selected"] == true || c["primary"] == true,
                    schedules: true,
                });
            }
            match answer["nextPageToken"].as_str() {
                Some(t) => t.clone_into(&mut page),
                None => return Ok(out),
            }
        }
    }

    pub async fn changes(
        &self,
        calendar: &str,
        token: Option<&str>,
        page: Option<&str>,
    ) -> Result<Page, ApiError> {
        let mut query = vec![("maxResults", "2500")];
        if let Some(t) = token {
            query.push(("syncToken", t));
        }
        if let Some(p) = page {
            query.push(("pageToken", p));
        }
        let url = self.url(&["calendars", calendar, "events"], &query);
        let answer: Value = self.api.get(url).await?;
        Ok(Page {
            items: answer["items"]
                .as_array()
                .into_iter()
                .flatten()
                // Where one works from is not something to do.
                .filter(|e| e["eventType"] != "workingLocation")
                .filter_map(read)
                .collect(),
            next_page: answer["nextPageToken"].as_str().map(str::to_owned),
            sync_token: answer["nextSyncToken"].as_str().map(str::to_owned),
        })
    }

    pub async fn event(&self, calendar: &str, id: &str) -> Result<Value, ApiError> {
        self.api
            .get(self.url(&["calendars", calendar, "events", id], &[]))
            .await
    }

    pub async fn create(
        &self,
        calendar: &str,
        id: &str,
        fields: &EventFields,
    ) -> Result<Value, ApiError> {
        let mut body = write(
            &EventPatch {
                summary: Some(fields.summary.clone()),
                description: Some(fields.description.clone()),
                location: Some(fields.location.clone()),
                when: Some(fields.when.clone()),
                recurrence: (!fields.recurrence.is_empty()).then(|| fields.recurrence.clone()),
                attendees: (!fields.attendees.is_empty()).then(|| fields.attendees.clone()),
                reminders: Some(fields.reminders.clone()),
                busy: Some(fields.busy),
                call: (fields.call == Some(Call::Meet)).then_some(Some(Call::Meet)),
            },
            None,
        );
        body["id"] = json!(id);
        let url = self.url(
            &["calendars", calendar, "events"],
            &[("sendUpdates", "all"), ("conferenceDataVersion", "1")],
        );
        match self.api.send(Method::POST, url, Some(&body)).await {
            // It had arrived the first time.
            Err(ApiError::Exists) => self.event(calendar, id).await,
            other => other,
        }
    }

    pub async fn update(
        &self,
        calendar: &str,
        id: &str,
        patch: &EventPatch,
    ) -> Result<Value, ApiError> {
        let current = if patch.attendees.is_some() {
            Some(self.event(calendar, id).await?)
        } else {
            None
        };
        self.patch(calendar, id, &write(patch, current.as_ref()))
            .await
    }

    async fn patch(&self, calendar: &str, id: &str, body: &Value) -> Result<Value, ApiError> {
        let url = self.url(
            &["calendars", calendar, "events", id],
            // The call changes only if the body says so.
            &[("sendUpdates", "all"), ("conferenceDataVersion", "1")],
        );
        self.api.send(Method::PATCH, url, Some(body)).await
    }

    pub async fn delete(&self, calendar: &str, id: &str) -> Result<(), ApiError> {
        let url = self.url(
            &["calendars", calendar, "events", id],
            &[("sendUpdates", "all")],
        );
        match self.api.send::<Value>(Method::DELETE, url, None).await {
            Ok(_) | Err(ApiError::NotFound) => Ok(()),
            Err(e) => Err(e),
        }
    }

    pub async fn respond(
        &self,
        calendar: &str,
        id: &str,
        me: &str,
        answer: Answer,
    ) -> Result<Value, ApiError> {
        let current = self.event(calendar, id).await?;
        let mut guests = current["attendees"].as_array().cloned().unwrap_or_default();
        let mut found = false;
        for g in &mut guests {
            if g["self"] == true
                || g["email"]
                    .as_str()
                    .is_some_and(|e| e.eq_ignore_ascii_case(me))
            {
                g["responseStatus"] = json!(answer_name(answer));
                found = true;
            }
        }
        if !found {
            return Err(ApiError::NotFound);
        }
        self.patch(calendar, id, &json!({ "attendees": guests }))
            .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(v: &Value) -> EventRecord {
        match read(v) {
            Some(Item::Event(e)) => *e,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn reads_series_occurrences_and_cancellations() {
        let series = event(&json!({
            "id": "abc", "iCalUID": "abc@google.com", "status": "confirmed", "summary": "Lezione",
            "start": {"dateTime": "2026-03-02T10:30:00+01:00", "timeZone": "Europe/Rome"},
            "end": {"dateTime": "2026-03-02T12:00:00+01:00", "timeZone": "Europe/Rome"},
            "recurrence": ["RRULE:FREQ=WEEKLY"], "reminders": {"useDefault": true},
            "organizer": {"email": "prof@x.it"},
            "attendees": [{"email": "me@gmail.com", "self": true, "responseStatus": "tentative"}],
            "hangoutLink": "https://meet.google.com/aaa",
        }));
        assert_eq!(series.fields.when.time_zone.as_deref(), Some("Europe/Rome"));
        assert_eq!(series.fields.reminders, None);
        assert_eq!(series.my_answer, Some(Answer::Tentative));
        let gone = event(&json!({
            "id": "abc_20260309T093000Z", "status": "cancelled", "recurringEventId": "abc",
            "originalStartTime": {"dateTime": "2026-03-09T10:30:00+01:00"},
        }));
        assert_eq!(gone.status, EventStatus::Cancelled);
        let at = gone.recurrence_id.unwrap();
        assert_eq!(instance_id("abc", at, false), "abc_20260309T093000Z");
        assert!(matches!(
            read(&json!({"id": "x", "status": "cancelled"})),
            Some(Item::Gone(id)) if id == "x"
        ));
    }

    #[test]
    fn writes_only_the_changes_and_keeps_what_google_knows() {
        let patch = EventPatch {
            when: Some(When {
                start: 1_767_571_200_000,
                end: 1_767_657_600_000,
                all_day: true,
                time_zone: None,
            }),
            attendees: Some(vec![
                Attendee {
                    name: None,
                    email: "Luca@x.it".into(),
                    answer: Answer::NeedsAction,
                    optional: true,
                },
                Attendee {
                    name: None,
                    email: "nuovo@x.it".into(),
                    answer: Answer::NeedsAction,
                    optional: false,
                },
            ]),
            reminders: Some(None),
            ..EventPatch::default()
        };
        let current = json!({"attendees": [
            {"email": "luca@x.it", "responseStatus": "accepted", "comment": "porto i dolci"},
            {"email": "via@x.it"},
        ]});
        let body = write(&patch, Some(&current));
        assert_eq!(
            body["start"],
            json!({"date": "2026-01-05", "dateTime": null, "timeZone": null})
        );
        assert_eq!(body["attendees"][0]["comment"], "porto i dolci");
        assert_eq!(body["attendees"][0]["optional"], true);
        assert_eq!(body["attendees"].as_array().unwrap().len(), 2);
        assert_eq!(body["reminders"]["useDefault"], true);
        assert!(body.get("summary").is_none());
        assert_eq!(new_id().len(), 26);
    }
}
