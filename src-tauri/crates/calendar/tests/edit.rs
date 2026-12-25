//! Changes to events and series, as they are saved and queued for the server.
#![allow(clippy::unwrap_used, reason = "test helpers panic on setup errors")]

use flymail_calendar::edit::{self, EditError};
use flymail_calendar::recur;
use flymail_calendar::time::parse_value;
use flymail_core::mail::Address;
use flymail_core::pim::{Call, EventFields, EventStatus, Scope, When};
use flymail_store::mail::{NewAccount, insert_account};
use flymail_store::pim::{self, CalendarRecord, CalendarRow, Change};
use flymail_store::rusqlite::{Connection, Transaction};
use flymail_store::{DbKey, Store, StoreError};

fn rome(s: &str) -> i64 {
    parse_value(s, Some("Europe/Rome".parse().unwrap()))
        .unwrap()
        .ms
}

fn when(start: &str, end: &str) -> When {
    When {
        start: rome(start),
        end: rome(end),
        all_day: false,
        time_zone: Some("Europe/Rome".into()),
    }
}

/// Mondays at half past ten, across the change of the clocks (29 March 2026).
fn lesson() -> EventFields {
    EventFields {
        summary: "Analisi".into(),
        description: String::new(),
        location: "Aula 7".into(),
        when: when("20260316T103000", "20260316T120000"),
        recurrence: vec!["RRULE:FREQ=WEEKLY;COUNT=4".into()],
        attendees: vec![],
        reminders: None,
        busy: true,
        call: None,
    }
}

fn me() -> Address {
    Address {
        name: None,
        email: "anna@example.it".into(),
    }
}

async fn with_calendar<T: Send + 'static>(
    read_only: bool,
    f: impl FnOnce(&Transaction<'_>, CalendarRow) -> T + Send + 'static,
) -> T {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("f.db"), &DbKey::from_bytes([3; 32])).unwrap();
    store
        .write(move |tx| {
            let account = insert_account(
                tx,
                &NewAccount {
                    provider: "gmail".into(),
                    email: me().email,
                    display_name: "Anna".into(),
                    label: "Prova".into(),
                    color: "palette:blue".into(),
                },
            )?;
            pim::save_calendars(
                tx,
                account,
                &[CalendarRecord {
                    remote_id: "anna@example.it".into(),
                    name: "Anna".into(),
                    color: None,
                    time_zone: Some("Europe/Rome".into()),
                    primary: true,
                    read_only,
                    visible: true,
                    schedules: true,
                }],
            )?;
            let calendar = pim::calendars(tx)?.remove(0);
            Ok::<_, StoreError>(f(tx, calendar))
        })
        .await
        .unwrap()
}

/// What the user would see: start and title.
fn shown(c: &Connection) -> Vec<(i64, String)> {
    let (from, to) = (rome("20260301T000000"), rome("20260501T000000"));
    let but = pim::exceptions(c).unwrap();
    let mut out = Vec::new();
    for e in pim::events_between(c, from, to).unwrap() {
        if e.record.status == EventStatus::Cancelled {
            continue;
        }
        let f = &e.record.fields;
        if f.recurrence.is_empty() {
            out.push((f.when.start, f.summary.clone()));
            continue;
        }
        let skip = but.get(&(e.calendar_id, e.record.remote_id.clone()));
        for at in recur::occurrences(&f.when, &f.recurrence, from, to) {
            if !skip.is_some_and(|s| s.contains(&at)) {
                out.push((at, f.summary.clone()));
            }
        }
    }
    out.sort();
    out
}

fn starts(c: &Connection) -> Vec<i64> {
    shown(c).into_iter().map(|(at, _)| at).collect()
}

fn queued(tx: &Transaction<'_>, account: i64) -> Vec<Change> {
    let mut out = Vec::new();
    while let Some(op) = pim::next_op(tx, account, "event").unwrap() {
        pim::finish_op(tx, op.id).unwrap();
        out.push(op.change);
    }
    out
}

#[tokio::test]
async fn moves_one_occurrence_only() {
    with_calendar(false, |tx, c| {
        let id = edit::create(tx, &c, &lesson(), &me()).unwrap();
        let at = Some(rome("20260323T103000"));
        let mut f = edit::open(tx, id, at).unwrap().fields;
        assert_eq!(f.when, when("20260323T103000", "20260323T120000"));
        f.when = when("20260324T083000", "20260324T100000");
        let moved = edit::update(tx, id, at, Scope::One, &f, &me()).unwrap();
        assert_ne!(moved, id);
        assert_eq!(
            starts(tx),
            [
                rome("20260316T103000"),
                rome("20260324T083000"),
                rome("20260330T103000"),
                rome("20260406T103000")
            ]
        );
        let all = queued(tx, c.account_id);
        assert_eq!(all.len(), 2);
        assert!(
            matches!(&all[1], Change::UpdateEvent { at: a, patch } if *a == at && patch.when.is_some() && patch.recurrence.is_none())
        );
        // Opened again from where it was, it is the moved one.
        assert_eq!(edit::open(tx, id, at).unwrap().row.id, moved);
    })
    .await;
}

#[tokio::test]
async fn splits_a_series() {
    with_calendar(false, |tx, c| {
        let id = edit::create(tx, &c, &lesson(), &me()).unwrap();
        let at = Some(rome("20260330T103000"));
        let mut f = edit::open(tx, id, at).unwrap().fields;
        f.summary = "Esercitazione".into();
        f.when = when("20260330T143000", "20260330T160000");
        edit::update(tx, id, at, Scope::Following, &f, &me()).unwrap();
        let expected = [
            ("20260316T103000", "Analisi"),
            ("20260323T103000", "Analisi"),
            ("20260330T143000", "Esercitazione"),
            ("20260406T143000", "Esercitazione"),
        ]
        .map(|(s, t)| (rome(s), t.to_owned()));
        // Still four in all: the count goes on, it does not start again.
        assert_eq!(shown(tx), expected);
    })
    .await;
}

#[tokio::test]
async fn moves_a_series_on_the_clock() {
    with_calendar(false, |tx, c| {
        let id = edit::create(tx, &c, &lesson(), &me()).unwrap();
        // From an occurrence in summer time: the ones in winter follow the clock too.
        let at = Some(rome("20260406T103000"));
        let mut f = edit::open(tx, id, at).unwrap().fields;
        f.when = when("20260406T140000", "20260406T153000");
        edit::update(tx, id, at, Scope::All, &f, &me()).unwrap();
        assert_eq!(
            starts(tx),
            [
                rome("20260316T140000"),
                rome("20260323T140000"),
                rome("20260330T140000"),
                rome("20260406T140000")
            ]
        );
    })
    .await;
}

#[tokio::test]
async fn deletes_one_some_or_all() {
    with_calendar(false, |tx, c| {
        let id = edit::create(tx, &c, &lesson(), &me()).unwrap();
        edit::delete(tx, id, Some(rome("20260323T103000")), Scope::One).unwrap();
        assert_eq!(starts(tx).len(), 3);
        edit::delete(tx, id, Some(rome("20260406T103000")), Scope::Following).unwrap();
        assert_eq!(
            starts(tx),
            [rome("20260316T103000"), rome("20260330T103000")]
        );
        edit::delete(tx, id, None, Scope::All).unwrap();
        assert!(shown(tx).is_empty());
        assert!(matches!(edit::open(tx, id, None), Err(EditError::Gone)));
    })
    .await;
}

#[tokio::test]
async fn refuses_what_cannot_be() {
    with_calendar(true, |tx, c| {
        let answer = edit::create(tx, &c, &lesson(), &me());
        assert!(matches!(answer, Err(EditError::ReadOnly)));
    })
    .await;
    with_calendar(false, |tx, c| {
        let mut f = lesson();
        f.when.end = f.when.start - 1;
        let answer = edit::create(tx, &c, &f, &me());
        assert!(matches!(answer, Err(EditError::Backwards)));
        assert!(queued(tx, c.account_id).is_empty());
    })
    .await;
}

fn link(url: &str) -> Call {
    Call::Link { url: url.into() }
}

#[tokio::test]
async fn calls_are_made_by_google_or_written_in_the_notes() {
    with_calendar(false, |tx, c| {
        let mut f = lesson();
        f.recurrence.clear();
        f.call = Some(Call::Meet);
        let id = edit::create(tx, &c, &f, &me()).unwrap();
        let saved = pim::event(tx, id).unwrap().unwrap().record.fields;
        assert_eq!(saved.call, Some(Call::Meet), "still to be made");

        // A link of the user's instead, on a server nobody knows.
        let own = "https://video.example.it/stanza";
        f.description = "Portare il libro".into();
        f.call = Some(link(own));
        edit::update(tx, id, None, Scope::All, &f, &me()).unwrap();
        let saved = pim::event(tx, id).unwrap().unwrap().record.fields;
        assert_eq!(
            saved.description,
            format!("Portare il libro\n\nVideochiamata: {own}")
        );
        assert_eq!(
            flymail_calendar::ics::call_link([saved.description.as_str()]).as_deref(),
            Some(own)
        );

        // Another one takes its place, and none leaves nothing behind.
        let mut g = saved.clone();
        g.call = Some(link("https://us02web.zoom.us/j/1"));
        edit::update(tx, id, None, Scope::All, &g, &me()).unwrap();
        let mut g = pim::event(tx, id).unwrap().unwrap().record.fields;
        assert!(!g.description.contains(own) && g.description.contains("zoom.us/j/1"));
        g.call = None;
        edit::update(tx, id, None, Scope::All, &g, &me()).unwrap();
        let last = pim::event(tx, id).unwrap().unwrap().record.fields;
        assert_eq!(
            (last.description.as_str(), last.call),
            ("Portare il libro", None)
        );

        // Apple's calendars cannot make a Meet.
        let apple = CalendarRow {
            remote_id: "https://caldav.example.it/casa/".into(),
            ..c
        };
        f.call = Some(Call::Meet);
        let refused = edit::create(tx, &apple, &f, &me());
        assert!(matches!(refused, Err(EditError::NoMeet)));
    })
    .await;
}
