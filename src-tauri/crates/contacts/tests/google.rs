//! Google Calendar and People against a pretend Google.
#![allow(clippy::unwrap_used, reason = "test helpers panic on setup errors")]

use std::sync::Arc;

use flymail_auth::api::GoogleApi;
use flymail_auth::google::{ClientCredentials, Endpoints, TokenManager};
use flymail_calendar::google::GoogleCalendar;
use flymail_calendar::sync::{CalendarSync, Source as CalendarSource};
use flymail_calendar::{PimError, edit as events};
use flymail_contacts::edit;
use flymail_contacts::people::People;
use flymail_contacts::sync::{ContactSync, Source as ContactSource};
use flymail_core::mail::Address;
use flymail_core::pim::{Answer, Call, ContactFields, Labeled, Scope};
use flymail_store::mail::{NewAccount, insert_account};
use flymail_store::{DbKey, Store, contacts, pim};
use serde_json::{Value, json};
use url::Url;
use wiremock::matchers::{body_partial_json, method, path, query_param, query_param_is_missing};
use wiremock::{Mock, MockServer, ResponseTemplate};
use zeroize::Zeroizing;

struct World {
    server: MockServer,
    store: Store,
    account: i64,
    api: GoogleApi,
    _dir: tempfile::TempDir,
}

async fn world() -> World {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/token"))
        .respond_with(ok(
            json!({"access_token": "t", "expires_in": 3600, "token_type": "Bearer"}),
        ))
        .mount(&server)
        .await;
    let base = Url::parse(&server.uri()).unwrap();
    let endpoints = Endpoints {
        authorize: base.join("/auth").unwrap(),
        token: base.join("/token").unwrap(),
        userinfo: base.join("/userinfo").unwrap(),
    };
    let client =
        ClientCredentials::parse("1-a.apps.googleusercontent.com", "GOCSPX-secret-value").unwrap();
    let http = flymail_net::http_client();
    let refresh = Zeroizing::new("r".to_owned());
    let tokens = TokenManager::new(http.clone(), endpoints, client, refresh, None);
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("f.db"), &DbKey::from_bytes([3; 32])).unwrap();
    let account = store
        .write(|tx| {
            insert_account(
                tx,
                &NewAccount {
                    provider: "gmail".into(),
                    email: "me@gmail.com".into(),
                    display_name: "Io".into(),
                    label: "Gmail".into(),
                    color: "palette:blue".into(),
                },
            )
        })
        .await
        .unwrap();
    World {
        server,
        store,
        account,
        api: GoogleApi::new(http, Arc::new(tokens)),
        _dir: dir,
    }
}

fn ok(body: Value) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_json(body)
}

impl World {
    fn base(&self) -> Url {
        Url::parse(&self.server.uri()).unwrap().join("/").unwrap()
    }

    fn calendar(&self) -> CalendarSync {
        CalendarSync {
            store: self.store.clone(),
            account: self.account,
            me: Address {
                name: None,
                email: "me@gmail.com".into(),
            },
            source: CalendarSource::Google(GoogleCalendar::with_base(
                self.api.clone(),
                self.base(),
            )),
        }
    }

    fn contacts(&self) -> ContactSync {
        ContactSync {
            store: self.store.clone(),
            account: self.account,
            email: "me@gmail.com".into(),
            source: ContactSource::Google(People::with_base(self.api.clone(), self.base())),
        }
    }

    async fn calendar_list(&self) {
        Mock::given(path("/users/me/calendarList"))
            .respond_with(ok(json!({"items": [
                {"id": "me@gmail.com", "summary": "Io", "primary": true, "accessRole": "owner",
                 "backgroundColor": "#9fe1e7"},
                {"id": "solo-occupato", "summary": "x", "accessRole": "freeBusyReader"},
            ]})))
            .mount(&self.server)
            .await;
    }
}

const EVENTS: &str = "/calendars/me@gmail.com/events";

fn meeting() -> Value {
    json!({
        "id": "riunione", "iCalUID": "riunione@google.com", "status": "confirmed", "etag": "1",
        "summary": "Riunione", "organizer": {"email": "capo@x.it"},
        "start": {"dateTime": "2026-03-02T10:00:00+01:00", "timeZone": "Europe/Rome"},
        "end": {"dateTime": "2026-03-02T11:00:00+01:00", "timeZone": "Europe/Rome"},
        "recurrence": ["RRULE:FREQ=WEEKLY"],
        "attendees": [
            {"email": "capo@x.it", "responseStatus": "accepted"},
            {"email": "me@gmail.com", "self": true, "responseStatus": "needsAction"},
        ],
    })
}

#[tokio::test]
async fn pages_tokens_and_answers() {
    let w = world().await;
    w.calendar_list().await;
    Mock::given(path(EVENTS))
        .and(query_param_is_missing("syncToken"))
        .and(query_param_is_missing("pageToken"))
        .respond_with(ok(json!({"items": [meeting()], "nextPageToken": "p2"})))
        .mount(&w.server)
        .await;
    Mock::given(path(EVENTS))
        .and(query_param("pageToken", "p2"))
        .respond_with(ok(json!({
            "items": [{"id": "riunione_20260309T090000Z", "status": "cancelled",
                       "recurringEventId": "riunione",
                       "originalStartTime": {"dateTime": "2026-03-09T10:00:00+01:00"}}],
            "nextSyncToken": "s1",
        })))
        .mount(&w.server)
        .await;
    // The token expired: everything again, and what is no longer there goes away.
    Mock::given(path(EVENTS))
        .and(query_param("syncToken", "s1"))
        .respond_with(ResponseTemplate::new(410).set_body_json(json!({"error": {}})))
        .expect(1)
        .mount(&w.server)
        .await;
    let sync = w.calendar();
    sync.run().await.unwrap();
    let all = w.store.read(pim::calendars).await.unwrap();
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].sync_token.as_deref(), Some("s1"));
    let id = all[0].id;
    assert_eq!(w.store.read(pim::exceptions).await.unwrap().len(), 1);
    w.store
        .write(move |tx| {
            let mut old = pim::event_at(tx, id, "riunione", None)?.unwrap().record;
            old.remote_id = "vecchio".into();
            pim::put_event(tx, id, &old, None)
        })
        .await
        .unwrap();

    Mock::given(method("GET"))
        .and(path(format!("{EVENTS}/riunione")))
        .respond_with(ok(meeting()))
        .mount(&w.server)
        .await;
    let mut accepted = meeting();
    accepted["attendees"][1]["responseStatus"] = json!("accepted");
    Mock::given(method("PATCH"))
        .and(path(format!("{EVENTS}/riunione")))
        .and(query_param("sendUpdates", "all"))
        .and(body_partial_json(
            json!({"attendees": accepted["attendees"]}),
        ))
        .respond_with(ok(accepted))
        .expect(1)
        .mount(&w.server)
        .await;
    w.store
        .write(move |tx| {
            let e = pim::event_at(tx, id, "riunione", None)?.unwrap();
            events::respond(tx, e.id, None, Scope::All, Answer::Accepted, "me@gmail.com").unwrap();
            Ok(())
        })
        .await
        .unwrap();
    let round = sync.run().await.unwrap();
    assert!(round.refused.is_empty(), "{:?}", round.refused);
    let (event, old) = w
        .store
        .read(move |c| {
            Ok((
                pim::event_at(c, id, "riunione", None)?.unwrap(),
                pim::event_at(c, id, "vecchio", None)?,
            ))
        })
        .await
        .unwrap();
    assert!(old.is_none());
    // The list, which is the last answer, still says no answer was given: the pretend Google
    // does not remember. What counts is that nothing is left to send.
    assert_eq!(event.record.uid, "riunione@google.com");
    let left = w
        .store
        .read(move |c| pim::waiting(c, "event", id))
        .await
        .unwrap();
    assert!(left.is_empty());
}

#[tokio::test]
async fn a_refused_change_is_undone() {
    let w = world().await;
    w.calendar_list().await;
    Mock::given(path(EVENTS))
        .respond_with(ok(json!({"items": [meeting()], "nextSyncToken": "s"})))
        .mount(&w.server)
        .await;
    Mock::given(method("GET"))
        .and(path(format!("{EVENTS}/riunione")))
        .respond_with(ok(meeting()))
        .mount(&w.server)
        .await;
    Mock::given(method("PATCH"))
        .respond_with(ResponseTemplate::new(403).set_body_json(
            json!({"error": {"message": "Forbidden", "errors": [{"reason": "forbidden"}]}}),
        ))
        .mount(&w.server)
        .await;
    let sync = w.calendar();
    sync.run().await.unwrap();
    let me = sync.me.clone();
    let id = w
        .store
        .write(move |tx| {
            let e = pim::events_between(tx, 0, i64::MAX)?.remove(0);
            let mut f = e.record.fields.clone();
            f.summary = "Altro".into();
            events::update(tx, e.id, None, Scope::All, &f, &me).unwrap();
            Ok(e.calendar_id)
        })
        .await
        .unwrap();
    let round = sync.run().await.unwrap();
    assert_eq!(round.refused.len(), 1);
    let e = w
        .store
        .read(move |c| pim::event_at(c, id, "riunione", None))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(e.record.fields.summary, "Riunione");
}

#[tokio::test]
async fn says_when_the_api_is_off() {
    let w = world().await;
    Mock::given(path("/users/me/calendarList"))
        .respond_with(
            ResponseTemplate::new(403)
                .set_body_json(json!({"error": {"errors": [{"reason": "accessNotConfigured"}]}})),
        )
        .mount(&w.server)
        .await;
    let e = w.calendar().run().await.unwrap_err();
    assert!(e.blocks_account());
    assert!(matches!(
        e,
        PimError::Google(flymail_auth::api::ApiError::Disabled)
    ));
}

/// The answer to a creation is lost: the contact is found by its mark, not made twice.
#[tokio::test]
async fn a_contact_is_never_made_twice() {
    let w = world().await;
    Mock::given(path("/otherContacts"))
        .respond_with(ok(json!({
            "otherContacts": [{"names": [{"displayName": "Zia"}],
                               "emailAddresses": [{"value": "zia@x.it"}]}],
            "nextSyncToken": "o",
        })))
        .mount(&w.server)
        .await;
    Mock::given(path("/people/me/connections"))
        .and(query_param_is_missing("syncToken"))
        .respond_with(ok(json!({"connections": [], "nextSyncToken": "s1"})))
        .mount(&w.server)
        .await;
    Mock::given(path("/people:createContact"))
        .respond_with(ResponseTemplate::new(503))
        .expect(1)
        .mount(&w.server)
        .await;
    let sync = w.contacts();
    sync.run().await.unwrap();
    let suggested = w
        .store
        .read(|c| flymail_store::compose::suggest_addresses(c, "zi", 5))
        .await
        .unwrap();
    assert_eq!(suggested[0].email, "zia@x.it");

    let book = w.store.read(contacts::books).await.unwrap()[0].id;
    let made = w
        .store
        .write(move |tx| {
            let f = ContactFields {
                given_name: "Luca".into(),
                emails: vec![Labeled {
                    label: "home".into(),
                    value: "luca@x.it".into(),
                }],
                ..ContactFields::default()
            };
            Ok(edit::create(tx, book, &f).unwrap())
        })
        .await
        .unwrap();
    assert!(sync.run().await.unwrap_err().is_transient());

    let mark = w
        .store
        .read(move |c| contacts::contact(c, made))
        .await
        .unwrap()
        .unwrap()
        .remote_id;
    Mock::given(path("/people/me/connections"))
        .and(query_param("syncToken", "s1"))
        .respond_with(ok(json!({
            "connections": [{
                "resourceName": "people/c9", "etag": "e", "names": [{"givenName": "Luca"}],
                "emailAddresses": [{"value": "luca@x.it", "type": "home"}],
                "clientData": [{"key": "flymail", "value": mark}],
            }],
            "nextSyncToken": "s2",
        })))
        .mount(&w.server)
        .await;
    Mock::given(path("/people/me/connections"))
        .and(query_param("syncToken", "s2"))
        .respond_with(ok(json!({"nextSyncToken": "s2"})))
        .mount(&w.server)
        .await;
    assert!(sync.run().await.unwrap().refused.is_empty());
    let all = w.store.read(contacts::contacts).await.unwrap();
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].remote_id, "people/c9");
    assert_eq!(all[0].id, made, "the same contact on screen");
}

#[tokio::test]
async fn makes_a_meet_and_brings_its_link() {
    let w = world().await;
    w.calendar_list().await;
    let mut saved = meeting();
    saved["conferenceData"] = json!({"createRequest": {"status": {"statusCode": "pending"}}});
    Mock::given(method("PATCH"))
        .and(path(format!("{EVENTS}/riunione")))
        .and(query_param("conferenceDataVersion", "1"))
        .and(body_partial_json(
            json!({"conferenceData": {"createRequest": {
            "conferenceSolutionKey": {"type": "hangoutsMeet"}}}}),
        ))
        .respond_with(ok(saved))
        .expect(1)
        .mount(&w.server)
        .await;
    Mock::given(path(EVENTS))
        .and(query_param_is_missing("syncToken"))
        .respond_with(ok(json!({"items": [meeting()], "nextSyncToken": "s1"})))
        .mount(&w.server)
        .await;
    let mut ready = meeting();
    ready["conferenceData"] = json!({"entryPoints": [
        {"entryPointType": "video", "uri": "https://meet.google.com/abc-defg-hij"}]});
    Mock::given(path(EVENTS))
        .and(query_param("syncToken", "s1"))
        .respond_with(ok(json!({"items": [ready], "nextSyncToken": "s2"})))
        .mount(&w.server)
        .await;
    let sync = w.calendar();
    sync.run().await.unwrap();
    let me = sync.me.clone();
    let id = w
        .store
        .write(move |tx| {
            let e = pim::events_between(tx, 0, i64::MAX)?.remove(0);
            let mut f = e.record.fields.clone();
            f.call = Some(Call::Meet);
            Ok(events::update(tx, e.id, None, Scope::All, &f, &me).unwrap())
        })
        .await
        .unwrap();
    let round = sync.run().await.unwrap();
    assert!(round.refused.is_empty(), "{:?}", round.refused);
    let e = w.store.read(move |c| pim::event(c, id)).await.unwrap();
    assert_eq!(
        e.unwrap().record.fields.call_url(),
        Some("https://meet.google.com/abc-defg-hij")
    );
}
