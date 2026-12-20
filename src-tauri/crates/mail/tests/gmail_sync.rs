//! Gmail sync against a mock Gmail API: initial sync, incremental history, resync, bodies.
#![allow(clippy::unwrap_used, reason = "test setup")]
#![allow(
    clippy::too_many_lines,
    reason = "each test tells one story end to end"
)]

use std::sync::{Arc, Mutex};

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use flymail_auth::google::{ClientCredentials, Endpoints, TokenManager};
use flymail_mail::gmail::{GmailClient, GmailSync, SyncEvent};
use flymail_store::mail::{self as repo, NewAccount, ThreadQuery};
use flymail_store::{DbKey, Store};
use serde_json::{Value, json};
use url::Url;
use wiremock::matchers::{method, path, path_regex, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn meta(id: &str, thread: &str, labels: &[&str], from: &str, subject: &str, at: i64) -> Value {
    json!({
        "id": id, "threadId": thread, "labelIds": labels, "snippet": format!("snippet {id}"),
        "historyId": "100", "internalDate": at.to_string(), "sizeEstimate": 2048,
        "payload": {
            "partId": "", "mimeType": "multipart/alternative", "filename": "",
            "headers": [
                {"name": "From", "value": from},
                {"name": "To", "value": "me@gmail.com"},
                {"name": "Subject", "value": subject},
                {"name": "Message-ID", "value": format!("<{id}@mail>")}
            ],
            "parts": [
                {"partId": "0", "mimeType": "text/plain", "filename": "", "body": {"size": 10}},
                {"partId": "1", "mimeType": "text/html", "filename": "", "body": {"size": 20}}
            ]
        }
    })
}

/// A time `k` minutes into the last ten: inside the sync window.
fn t(k: i64) -> i64 {
    repo::now_ms() - (10 - k) * 60_000
}

async fn mount_json(server: &MockServer, p: &str, body: Value) {
    Mock::given(method("GET"))
        .and(path(p))
        .respond_with(ResponseTemplate::new(200).set_body_json(body))
        .mount(server)
        .await;
}

struct Fixture {
    _dir: tempfile::TempDir,
    server: MockServer,
    store: Store,
    sync: GmailSync,
    events: Arc<Mutex<Vec<SyncEvent>>>,
}

async fn fixture() -> Fixture {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/token"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "access_token": "ya29.test", "expires_in": 3600, "token_type": "Bearer"
        })))
        .mount(&server)
        .await;
    let base = Url::parse(&server.uri()).unwrap();
    let tokens = TokenManager::new(
        flymail_net::http_client(),
        Endpoints {
            authorize: base.join("/auth").unwrap(),
            token: base.join("/token").unwrap(),
            userinfo: base.join("/userinfo").unwrap(),
        },
        ClientCredentials::parse("1-x.apps.googleusercontent.com", "GOCSPX-secret").unwrap(),
        "1//refresh".to_owned().into(),
        None,
    );
    let client = GmailClient::new(
        flymail_net::http_client(),
        base.join("/gmail/v1/users/me/").unwrap(),
        Arc::new(tokens),
    );
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("f.db"), &DbKey::from_bytes([1; 32])).unwrap();
    let account = store
        .write(|tx| {
            repo::insert_account(
                tx,
                &NewAccount {
                    provider: "gmail".into(),
                    email: "me@gmail.com".into(),
                    display_name: "Me".into(),
                    label: "Gmail".into(),
                    color: "palette:red".into(),
                },
            )
        })
        .await
        .unwrap();
    let events: Arc<Mutex<Vec<SyncEvent>>> = Arc::default();
    let sink = events.clone();
    let sync = GmailSync {
        store: store.clone(),
        client,
        account,
        account_email: "me@gmail.com".into(),
        window_days: 90,
        events: Arc::new(move |e| sink.lock().unwrap().push(e)),
    };
    mount_json(
        &server,
        "/gmail/v1/users/me/profile",
        json!({"emailAddress": "me@gmail.com", "historyId": "100", "threadsTotal": 3}),
    )
    .await;
    mount_json(
        &server,
        "/gmail/v1/users/me/labels",
        json!({"labels": [
            {"id": "INBOX", "name": "INBOX", "type": "system"},
            {"id": "SENT", "name": "SENT", "type": "system"},
            {"id": "UNREAD", "name": "UNREAD", "type": "system"},
            {"id": "CATEGORY_PROMOTIONS", "name": "CATEGORY_PROMOTIONS", "type": "system"},
            {"id": "Label_7", "name": "Università", "type": "user",
             "color": {"backgroundColor": "#16a766", "textColor": "#ffffff"}}
        ]}),
    )
    .await;
    for (id, total, unread) in [("INBOX", 2, 1), ("SENT", 1, 0), ("Label_7", 1, 0)] {
        mount_json(
            &server,
            &format!("/gmail/v1/users/me/labels/{id}"),
            json!({"id": id, "name": id, "threadsTotal": total, "threadsUnread": unread}),
        )
        .await;
    }
    Fixture {
        _dir: dir,
        server,
        store,
        sync,
        events,
    }
}

async fn inbox_subjects(f: &Fixture) -> Vec<String> {
    let account = f.sync.account;
    f.store
        .read(move |c| {
            let folders = repo::folder_ids(c, account)?;
            repo::list_threads(
                c,
                &ThreadQuery {
                    folders: vec![folders["INBOX"]],
                    limit: 50,
                    ..ThreadQuery::default()
                },
            )
        })
        .await
        .unwrap()
        .into_iter()
        .map(|t| t.subject)
        .collect()
}

#[tokio::test]
async fn initial_then_incremental_then_resync() {
    let f = fixture().await;
    Mock::given(method("GET"))
        .and(path("/gmail/v1/users/me/messages"))
        .and(query_param("q", "newer_than:90d"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "messages": [{"id": "m1", "threadId": "t1"}, {"id": "m2", "threadId": "t2"},
                         {"id": "m3", "threadId": "t1"}]
        })))
        .mount(&f.server)
        .await;
    for (id, body) in [
        (
            "m1",
            meta(
                "m1",
                "t1",
                &["INBOX", "UNREAD"],
                "Anna <anna@polito.it>",
                "Esame",
                t(1),
            ),
        ),
        (
            "m3",
            meta("m3", "t1", &["SENT"], "me@gmail.com", "Re: Esame", t(2)),
        ),
        (
            "m2",
            meta(
                "m2",
                "t2",
                &["INBOX", "CATEGORY_PROMOTIONS", "Label_7"],
                "Shop <offerte@shop.it>",
                "Saldi",
                t(3),
            ),
        ),
    ] {
        mount_json(
            &f.server,
            &format!("/gmail/v1/users/me/messages/{id}"),
            body,
        )
        .await;
    }

    assert!(f.sync.run_once().await.unwrap());
    assert_eq!(inbox_subjects(&f).await, ["Saldi", "Esame"]);

    let account = f.sync.account;
    let (folders, counts) = f
        .store
        .read(move |c| {
            let folders = repo::list_folders(c)?;
            let inbox = folders.iter().find(|x| x.remote_id == "INBOX").unwrap().id;
            Ok((folders, repo::category_counts(c, &[inbox])?))
        })
        .await
        .unwrap();
    let inbox = folders.iter().find(|x| x.remote_id == "INBOX").unwrap();
    assert_eq!((inbox.name.as_str(), inbox.unread), ("Posta in arrivo", 1));
    let label = folders.iter().find(|x| x.remote_id == "Label_7").unwrap();
    assert_eq!(label.color.as_deref(), Some("#16a766"));
    assert!(
        folders
            .iter()
            .any(|x| x.remote_id == "__ALL__" && x.total == 3)
    );
    assert!(
        folders
            .iter()
            .any(|x| x.remote_id == "CATEGORY_PROMOTIONS" && x.hidden)
    );
    // The promotion is a newsletter; the thread with my reply stays with People.
    assert!(counts.contains(&(flymail_core::mail::Category::Newsletters, 1, 0)));
    assert!(counts.contains(&(flymail_core::mail::Category::People, 1, 1)));
    let progress = f
        .events
        .lock()
        .unwrap()
        .iter()
        .filter(|e| {
            matches!(
                e,
                SyncEvent::Progress {
                    done: 3,
                    total: 3,
                    ..
                }
            )
        })
        .count();
    assert_eq!(progress, 1);

    // --- Incremental: m4 arrives, m1 is read and archived, m2 is deleted.
    Mock::given(method("GET"))
        .and(path("/gmail/v1/users/me/history"))
        .and(query_param("startHistoryId", "100"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "historyId": "150",
            "history": [
                {"messagesAdded": [{"message": {"id": "m4", "threadId": "t4"}}]},
                {"labelsRemoved": [{"message": {"id": "m1", "threadId": "t1", "labelIds": []},
                                    "labelIds": ["INBOX", "UNREAD"]}]},
                {"messagesDeleted": [{"message": {"id": "m2", "threadId": "t2"}}]}
            ]
        })))
        .expect(1)
        .mount(&f.server)
        .await;
    mount_json(
        &f.server,
        "/gmail/v1/users/me/messages/m4",
        meta(
            "m4",
            "t4",
            &["INBOX", "UNREAD"],
            "Luca <luca@gmail.com>",
            "Pizza stasera?",
            t(4),
        ),
    )
    .await;
    assert!(f.sync.run_once().await.unwrap());
    assert_eq!(inbox_subjects(&f).await, ["Pizza stasera?"]);
    let history: Option<String> = f
        .store
        .read(move |c| repo::sync_state_get(c, account, "gmail", "history_id"))
        .await
        .unwrap();
    assert_eq!(history.as_deref(), Some("150"));

    // --- The history id expired: full resync from the listing (only m1 and m4 left).
    f.server.reset().await;
    let f2 = &f;
    Mock::given(method("POST"))
        .and(path("/token"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "access_token": "ya29.test", "expires_in": 3600, "token_type": "Bearer"
        })))
        .mount(&f2.server)
        .await;
    Mock::given(method("GET"))
        .and(path("/gmail/v1/users/me/history"))
        .respond_with(
            ResponseTemplate::new(404)
                .set_body_json(json!({"error": {"message": "Requested entity was not found."}})),
        )
        .mount(&f2.server)
        .await;
    mount_json(
        &f2.server,
        "/gmail/v1/users/me/profile",
        json!({"emailAddress": "me@gmail.com", "historyId": "900", "threadsTotal": 1}),
    )
    .await;
    mount_json(
        &f2.server,
        "/gmail/v1/users/me/labels",
        json!({"labels": [{"id": "INBOX", "name": "INBOX"}]}),
    )
    .await;
    mount_json(
        &f2.server,
        "/gmail/v1/users/me/labels/INBOX",
        json!({"id": "INBOX", "name": "INBOX", "threadsTotal": 1, "threadsUnread": 1}),
    )
    .await;
    Mock::given(method("GET"))
        .and(path("/gmail/v1/users/me/messages"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "messages": [{"id": "m4", "threadId": "t4"}]
        })))
        .mount(&f2.server)
        .await;
    mount_json(
        &f2.server,
        "/gmail/v1/users/me/messages/m4",
        meta(
            "m4",
            "t4",
            &["INBOX", "UNREAD"],
            "Luca <luca@gmail.com>",
            "Pizza stasera?",
            t(4),
        ),
    )
    .await;
    assert!(f.sync.run_once().await.unwrap());
    let left: Vec<String> = f
        .store
        .read(move |c| Ok(repo::message_remote_ids(c, account)?.into_iter().collect()))
        .await
        .unwrap();
    // m1 and m3 are inside the window but no longer listed: removed.
    assert_eq!(left, ["m4"]);
    let history: Option<String> = f
        .store
        .read(move |c| repo::sync_state_get(c, account, "gmail", "history_id"))
        .await
        .unwrap();
    assert_eq!(history.as_deref(), Some("900"));
}

#[tokio::test]
async fn bodies_are_decoded_sanitized_and_indexed() {
    let f = fixture().await;
    Mock::given(method("GET"))
        .and(path("/gmail/v1/users/me/messages"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "messages": [{"id": "m1", "threadId": "t1"}]
        })))
        .mount(&f.server)
        .await;
    Mock::given(method("GET"))
        .and(path("/gmail/v1/users/me/messages/m1"))
        .and(query_param("fields", "id,threadId,labelIds,snippet,historyId,internalDate,sizeEstimate,payload(partId,mimeType,filename,headers,body(size,attachmentId),parts(partId,mimeType,filename,headers,body(size,attachmentId),parts(partId,mimeType,filename,headers,body(size,attachmentId),parts(partId,mimeType,filename,headers,body(size,attachmentId),parts(partId,mimeType,filename,body(size,attachmentId))))))"))
        .respond_with(ResponseTemplate::new(200).set_body_json(meta(
            "m1",
            "t1",
            &["INBOX"],
            "Prof <prof@polito.it>",
            "Avviso",
            t(1),
        )))
        .mount(&f.server)
        .await;
    // Latin-1 HTML with a script and a remote image; the text part is large and stored by
    // reference.
    let html = b"<p>Lezione di luned\xec annullata</p><script>x()</script><img src=\"https://polito.it/a.png\">";
    let mut full = meta(
        "m1",
        "t1",
        &["INBOX"],
        "Prof <prof@polito.it>",
        "Avviso",
        t(1),
    );
    full["payload"]["parts"][0]["body"] = json!({"size": 999_999, "attachmentId": "BIG"});
    full["payload"]["parts"][0]["headers"] =
        json!([{"name": "Content-Type", "value": "text/plain; charset=utf-8"}]);
    full["payload"]["parts"][1]["body"] =
        json!({"size": html.len(), "data": URL_SAFE_NO_PAD.encode(html)});
    full["payload"]["parts"][1]["headers"] =
        json!([{"name": "Content-Type", "value": "text/html; charset=ISO-8859-1"}]);
    Mock::given(method("GET"))
        .and(path("/gmail/v1/users/me/messages/m1"))
        .and(query_param("format", "full"))
        .respond_with(ResponseTemplate::new(200).set_body_json(full))
        .mount(&f.server)
        .await;
    Mock::given(method("GET"))
        .and(path_regex(
            "/gmail/v1/users/me/messages/m1/attachments/BIG$",
        ))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "size": 30, "data": URL_SAFE_NO_PAD.encode("Lezione di lunedì annullata. Testo lungo.")
        })))
        .mount(&f.server)
        .await;
    f.sync.run_once().await.unwrap();
    let id: i64 = f
        .store
        .read(|c| {
            Ok(
                c.query_row("SELECT id FROM messages WHERE remote_id = 'm1'", [], |r| {
                    r.get(0)
                })?,
            )
        })
        .await
        .unwrap();
    f.sync.load_body(id).await.unwrap();
    let body = f
        .store
        .read(move |c| repo::get_body(c, id))
        .await
        .unwrap()
        .unwrap();
    let html = body.html_safe.unwrap();
    assert!(html.contains("lunedì"), "{html}");
    assert!(!html.contains("script"));
    assert!(html.contains(&format!("flymail-img:{id}/0")));
    assert_eq!(body.remote_images, ["https://polito.it/a.png"]);
    assert!(body.text_plain.unwrap().contains("Testo lungo"));
    let hits: i64 = f
        .store
        .read(|c| {
            Ok(c.query_row(
                "SELECT COUNT(*) FROM messages_fts WHERE messages_fts MATCH 'lungo'",
                [],
                |r| r.get(0),
            )?)
        })
        .await
        .unwrap();
    assert_eq!(hits, 1);
}
