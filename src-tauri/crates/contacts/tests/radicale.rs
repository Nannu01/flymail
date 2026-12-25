//! Calendars and contacts against a real CalDAV/CardDAV server: `tests/dav/run.sh`.
#![allow(clippy::unwrap_used, reason = "test helpers panic on setup errors")]

use flymail_calendar::sync::{CalendarSync, DavCalendars, Source as CalendarSource};
use flymail_calendar::time::parse_value;
use flymail_calendar::{edit as events, recur};
use flymail_contacts::sync::{ContactSync, DavBooks, Source as ContactSource};
use flymail_contacts::{edit, vcard};
use flymail_core::mail::Address;
use flymail_core::pim::{ContactFields, EventFields, EventStatus, Labeled, Scope, When};
use flymail_net::dav::Dav;
use flymail_store::mail::{NewAccount, insert_account};
use flymail_store::{DbKey, Store, contacts, pim};
use url::Url;
use zeroize::Zeroizing;

fn base() -> Url {
    Url::parse(&std::env::var("FLYMAIL_DAV").expect("run tests/dav/run.sh")).unwrap()
}

/// Makes a collection as another program would.
async fn make(user: &str, name: &str, body: &str) {
    let url = base().join(&format!("{user}/{name}/")).unwrap();
    let method = reqwest::Method::from_bytes(b"MKCOL").unwrap();
    let answer = flymail_net::http_client()
        .request(method, url)
        .basic_auth(user, Some("x"))
        .body(body.to_owned())
        .send()
        .await
        .unwrap();
    assert!(answer.status().is_success(), "{}", answer.status());
}

async fn account(user: &str) -> (tempfile::TempDir, Store, i64, Dav) {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("f.db"), &DbKey::from_bytes([3; 32])).unwrap();
    let email = format!("{user}@example.it");
    let id = store
        .write(move |tx| {
            insert_account(
                tx,
                &NewAccount {
                    provider: "imap".into(),
                    email,
                    display_name: "Anna".into(),
                    label: "Prova".into(),
                    color: "palette:blue".into(),
                },
            )
        })
        .await
        .unwrap();
    let dav = Dav::new(user, Zeroizing::new("x".into()));
    (dir, store, id, dav)
}

fn rome(s: &str) -> i64 {
    parse_value(s, Some("Europe/Rome".parse().unwrap()))
        .unwrap()
        .ms
}

fn lesson() -> EventFields {
    EventFields {
        summary: "Analisi".into(),
        description: String::new(),
        location: "Aula 7".into(),
        when: When {
            start: rome("20260302T103000"),
            end: rome("20260302T120000"),
            all_day: false,
            time_zone: Some("Europe/Rome".into()),
        },
        recurrence: vec!["RRULE:FREQ=WEEKLY;BYDAY=MO".into()],
        attendees: vec![],
        reminders: Some(vec![15]),
        busy: true,
        call: None,
    }
}

const CALENDAR: &str = r#"<?xml version="1.0"?><create xmlns="DAV:" xmlns:C="urn:ietf:params:xml:ns:caldav" xmlns:I="http://apple.com/ns/ical/"><set><prop><resourcetype><collection/><C:calendar/></resourcetype><displayname>Lezioni</displayname><I:calendar-color>#34aadcff</I:calendar-color></prop></set></create>"#;
const BOOK: &str = r#"<?xml version="1.0"?><create xmlns="DAV:" xmlns:R="urn:ietf:params:xml:ns:carddav"><set><prop><resourcetype><collection/><R:addressbook/></resourcetype><displayname>Rubrica</displayname></prop></set></create>"#;

#[tokio::test]
#[ignore = "needs tests/dav/run.sh"]
#[allow(clippy::too_many_lines, reason = "one story, told in order")]
async fn events_go_and_come_back() {
    make("anna", "lezioni", CALENDAR).await;
    make("anna", "rubrica", BOOK).await;
    // Two computers with the same account.
    let (_a, here, id, dav) = account("anna").await;
    let (_b, there, id2, _) = account("anna").await;
    let sync = |store: &Store, account| CalendarSync {
        store: store.clone(),
        account,
        me: Address {
            name: Some("Anna".into()),
            email: "anna@example.it".into(),
        },
        source: CalendarSource::Dav(DavCalendars::new(dav.clone(), base())),
    };
    let (one, two) = (sync(&here, id), sync(&there, id2));
    one.run().await.unwrap();
    let calendar = here.read(pim::calendars).await.unwrap().remove(0);
    assert_eq!(calendar.name, "Lezioni");
    assert_eq!(calendar.color.as_deref(), Some("#34aadc"));
    assert!(!calendar.read_only);

    // A weekly lesson, one of them moved, one cancelled.
    let me = one.me.clone();
    let made = here
        .write(move |tx| {
            let at = |s| Some(rome(s));
            let e = events::create(tx, &calendar, &lesson(), &me).unwrap();
            let mut moved = events::open(tx, e, at("20260309T103000")).unwrap().fields;
            moved.when.start = rome("20260310T083000");
            moved.when.end = rome("20260310T100000");
            events::update(tx, e, at("20260309T103000"), Scope::One, &moved, &me).unwrap();
            events::delete(tx, e, at("20260316T103000"), Scope::One).unwrap();
            Ok(e)
        })
        .await
        .unwrap();
    let round = one.run().await.unwrap();
    assert!(round.refused.is_empty(), "{:?}", round.refused);
    two.run().await.unwrap();

    let show = |store: &Store| {
        let store = store.clone();
        async move {
            store
                .read(|c| {
                    let (from, to) = (rome("20260301T000000"), rome("20260406T000000"));
                    let but = pim::exceptions(c)?;
                    let mut out = Vec::new();
                    for e in pim::events_between(c, from, to)? {
                        let f = &e.record.fields;
                        let skip = but.get(&(e.calendar_id, e.record.remote_id.clone()));
                        for at in recur::occurrences(&f.when, &f.recurrence, from, to) {
                            if !skip.is_some_and(|s| s.contains(&at)) {
                                out.push((at, f.summary.clone()));
                            }
                        }
                    }
                    out.sort();
                    Ok(out)
                })
                .await
                .unwrap()
        }
    };
    let a = show(&here).await;
    assert_eq!(a, show(&there).await);
    let days: Vec<i64> = a.iter().map(|(at, _)| *at).collect();
    assert_eq!(
        days,
        [
            rome("20260302T103000"),
            rome("20260310T083000"),
            rome("20260323T103000"),
            rome("20260330T103000")
        ]
    );

    // From here on another title, while the other computer renames the whole series.
    let me = one.me.clone();
    here.write(move |tx| {
        let at = Some(rome("20260323T103000"));
        let mut f = events::open(tx, made, at).unwrap().fields;
        f.summary = "Esercitazione".into();
        events::update(tx, made, at, Scope::Following, &f, &me).unwrap();
        Ok(())
    })
    .await
    .unwrap();
    let me = two.me.clone();
    there
        .write(move |tx| {
            let all = pim::events_between(tx, 0, i64::MAX)?;
            let series = all
                .iter()
                .find(|e| !e.record.fields.recurrence.is_empty())
                .unwrap();
            let mut f = series.record.fields.clone();
            f.location = "Aula 1".into();
            events::update(tx, series.id, None, Scope::All, &f, &me).unwrap();
            Ok(())
        })
        .await
        .unwrap();
    for s in [&one, &two, &one] {
        assert!(s.run().await.unwrap().refused.is_empty());
    }
    let (a, b) = (show(&here).await, show(&there).await);
    assert_eq!(a, b);
    assert_eq!(a.iter().filter(|e| e.1 == "Esercitazione").count(), 2);
    let first = here
        .read(move |c| pim::event(c, made))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(first.record.fields.location, "Aula 1");
    assert_eq!(first.record.status, EventStatus::Confirmed);

    // Deleted on one side, gone on the other.
    here.write(move |tx| {
        events::delete(tx, made, None, Scope::All).unwrap();
        Ok(())
    })
    .await
    .unwrap();
    one.run().await.unwrap();
    two.run().await.unwrap();
    assert_eq!(show(&there).await.len(), 2);
}

#[tokio::test]
#[ignore = "needs tests/dav/run.sh"]
async fn contacts_go_and_come_back() {
    make("luca", "rubrica", BOOK).await;
    let (_a, here, id, dav) = account("luca").await;
    let (_b, there, id2, _) = account("luca").await;
    let sync = |store: &Store, account| ContactSync {
        store: store.clone(),
        account,
        email: "luca@example.it".into(),
        source: ContactSource::Dav(DavBooks::new(dav.clone(), base())),
    };
    let (one, two) = (sync(&here, id), sync(&there, id2));
    one.run().await.unwrap();
    let book = here.read(contacts::books).await.unwrap().remove(0);
    assert_eq!(book.name, "Rubrica");

    let fields = ContactFields {
        given_name: "Anna".into(),
        family_name: "Bruni".into(),
        emails: vec![Labeled {
            label: "Ateneo".into(),
            value: "anna@polito.it".into(),
        }],
        birthday: "--05-31".into(),
        ..ContactFields::default()
    };
    let f = fields.clone();
    let made = here
        .write(move |tx| Ok(edit::create(tx, book.id, &f).unwrap()))
        .await
        .unwrap();
    assert!(one.run().await.unwrap().refused.is_empty());
    two.run().await.unwrap();
    let mut seen = there.read(contacts::contacts).await.unwrap();
    assert_eq!(seen.len(), 1);
    let theirs = seen.remove(0);
    assert_eq!(theirs.fields, fields);
    assert_eq!(theirs.display_name, "Anna Bruni");

    // Both change it, in different places.
    here.write(move |tx| {
        let mut f = contacts::contact(tx, made)?.unwrap().fields;
        f.phones.push(Labeled {
            label: "mobile".into(),
            value: "+39 333 1".into(),
        });
        edit::update(tx, made, &f).unwrap();
        Ok(())
    })
    .await
    .unwrap();
    there
        .write(move |tx| {
            let mut f = theirs.fields.clone();
            f.notes = "Compagna di corso".into();
            edit::update(tx, theirs.id, &f).unwrap();
            Ok(())
        })
        .await
        .unwrap();
    for s in [&one, &two, &one] {
        assert!(s.run().await.unwrap().refused.is_empty());
    }
    let both = here
        .read(move |c| contacts::contact(c, made))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(both.fields.notes, "Compagna di corso");
    assert_eq!(both.fields.phones[0].value, "+39 333 1");
    assert!(vcard::open(both.raw.as_deref().unwrap()).is_some());

    here.write(move |tx| {
        edit::delete(tx, made).unwrap();
        Ok(())
    })
    .await
    .unwrap();
    one.run().await.unwrap();
    two.run().await.unwrap();
    assert!(there.read(contacts::contacts).await.unwrap().is_empty());
}
