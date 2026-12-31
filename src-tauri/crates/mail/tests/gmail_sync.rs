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
use flymail_mail::gmail::{GmailClient, GmailSync};
use flymail_mail::sync::SyncEvent;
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
        imap: None,
        events: Arc::new(move |e| sink.lock().unwrap().push(e)),
    };
    mount_json(
        &server,
        "/gmail/v1/users/me/profile",
        json!({"emailAddress": "me@gmail.com", "historyId": "100", "threadsTotal": 3,
               "messagesTotal": 3}),
    )
    .await;
    mount_json(
        &server,
        "/gmail/v1/users/me/labels",
        json!({"labels": [
            {"id": "INBOX", "name": "INBOX", "type": "system"},
            {"id": "SENT", "name": "SENT", "type": "system"},
            {"id": "DRAFT", "name": "DRAFT", "type": "system"},
            {"id": "UNREAD", "name": "UNREAD", "type": "system"},
            {"id": "CATEGORY_PROMOTIONS", "name": "CATEGORY_PROMOTIONS", "type": "system"},
            {"id": "Label_7", "name": "Università", "type": "user",
             "color": {"backgroundColor": "#16a766", "textColor": "#ffffff"}}
        ]}),
    )
    .await;
    for (id, total, unread) in [
        ("INBOX", 2, 1),
        ("SENT", 1, 0),
        ("DRAFT", 0, 0),
        ("Label_7", 1, 0),
    ] {
        mount_json(
            &server,
            &format!("/gmail/v1/users/me/labels/{id}"),
            json!({"id": id, "name": if id == "Label_7" { "Università" } else { id },
                   "threadsTotal": total, "threadsUnread": unread}),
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
    f.sync.backfill(false).await.unwrap();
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
    assert_eq!(
        *f.events.lock().unwrap().last().unwrap(),
        SyncEvent::Idle { account }
    );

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
    // m1 and m3 are no longer listed: removed.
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
        .and(query_param("format", "metadata"))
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
    f.sync.backfill(false).await.unwrap();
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

/// A minimal Gmail IMAP server: one connection at a time, fixed answers chosen by a closure.
/// Returns its port and the commands received.
async fn imap_server(
    answer: impl Fn(&str) -> Vec<u8> + Send + Sync + 'static,
) -> (u16, Arc<Mutex<Vec<String>>>) {
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let log: Arc<Mutex<Vec<String>>> = Arc::default();
    let seen = log.clone();
    tokio::spawn(async move {
        loop {
            let (socket, _) = listener.accept().await.unwrap();
            let (read, mut write) = socket.into_split();
            write.write_all(b"* OK Gimap ready\r\n").await.unwrap();
            let mut lines = BufReader::new(read).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                let (tag, command) = line.split_once(' ').unwrap();
                seen.lock().unwrap().push(command.to_owned());
                let body = answer(command);
                if body == b"DROP" {
                    break;
                }
                write.write_all(&body).await.unwrap();
                write
                    .write_all(format!("{tag} OK done\r\n").as_bytes())
                    .await
                    .unwrap();
            }
        }
    });
    (port, log)
}

/// UIDs named by a `UID FETCH` command among `all`.
fn requested(command: &str, all: &[u32]) -> Vec<u32> {
    let set = command.split(' ').nth(2).unwrap();
    all.iter()
        .copied()
        .filter(|uid| {
            set.split(',').any(|range| {
                let (a, b) = range.split_once(':').unwrap_or((range, range));
                (a.parse::<u32>().unwrap()..=b.parse::<u32>().unwrap()).contains(uid)
            })
        })
        .collect()
}

/// All Mail with 100 messages: UID n has Gmail id 0x1000 + n. Trash with one.
fn gmail_mailbox(command: &str) -> Vec<u8> {
    let mut out = String::new();
    if command.starts_with("LIST") {
        out.push_str("* LIST (\\HasNoChildren) \"/\" \"INBOX\"\r\n");
        out.push_str("* LIST (\\All \\HasNoChildren) \"/\" \"[Gmail]/Tutti i messaggi\"\r\n");
        out.push_str("* LIST (\\HasNoChildren \\Trash) \"/\" \"[Gmail]/Cestino\"\r\n");
    } else if command.starts_with("EXAMINE") {
        out.push_str("* 100 EXISTS\r\n* OK [UIDVALIDITY 7] UIDs valid.\r\n");
    } else if command == "UID SEARCH ALL" {
        let uids: Vec<String> = (1..=100).map(|n: u32| n.to_string()).collect();
        out = format!("* SEARCH {}\r\n", uids.join(" "));
    } else if command == "UID SEARCH X-GM-RAW \"category:promotions\"" {
        out.push_str("* SEARCH 99\r\n");
    } else if command.starts_with("UID FETCH") {
        let all: Vec<u32> = (1..=100).collect();
        for uid in requested(command, &all) {
            use std::fmt::Write as _;
            let gm = 0x1000 + uid;
            write!(out, "* {uid} FETCH (UID {uid} X-GM-MSGID {gm}").unwrap();
            if command.contains("X-GM-THRID") {
                let headers = format!(
                    "From: Anna <anna@polito.it>\r\nSubject: Messaggio\r\n {uid}\r\nTo: me@gmail.com\r\n\r\n"
                );
                write!(
                    out,
                    " X-GM-THRID {gm} INTERNALDATE \"01-Jan-2020 10:{:02}:{:02} +0000\" \
                     RFC822.SIZE 900 BODY[HEADER.FIELDS (FROM)] {{{}}}\r\n{headers}",
                    uid / 60,
                    uid % 60,
                    headers.len()
                )
                .unwrap();
            }
            if command.contains("X-GM-LABELS") {
                let flags = if uid % 2 == 0 { "\\Seen" } else { "" };
                write!(
                    out,
                    " FLAGS ({flags}) X-GM-LABELS (\"\\\\Inbox\" \"Universit&AOA-\")"
                )
                .unwrap();
            }
            if command.contains("BODYSTRUCTURE") {
                out.push_str(
                    " BODYSTRUCTURE ((\"TEXT\" \"HTML\" (\"CHARSET\" \"iso-8859-1\") NIL NIL \
                     \"QUOTED-PRINTABLE\" 60 1 NIL NIL NIL)(\"APPLICATION\" \"PDF\" \
                     (\"NAME\" \"dispense.pdf\") NIL NIL \"BASE64\" 4000 NIL (\"ATTACHMENT\" \
                     (\"FILENAME\" \"dispense.pdf\")) NIL) \"MIXED\" (\"BOUNDARY\" \"b\") NIL NIL)",
                );
            }
            let body = "<p>Luned=EC lezione</p><script>x()</script>";
            if command.contains("BODY.PEEK[1]<0.") {
                write!(out, " BODY[1]<0> {{{}}}\r\n{body}", body.len()).unwrap();
            } else if command.contains("BODY.PEEK[1]") {
                write!(out, " BODY[1] {{{}}}\r\n{body}", body.len()).unwrap();
            }
            out.push_str(")\r\n");
        }
    }
    out.into_bytes()
}

#[tokio::test]
async fn the_history_comes_through_imap_and_resumes_after_a_drop() {
    let mut f = fixture().await;
    let account = f.sync.account;
    // The connection drops once, at the second batch of headers.
    let batches = std::sync::atomic::AtomicU32::new(0);
    let (port, log) = imap_server(move |command| {
        if command.contains("X-GM-THRID")
            && batches.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 1
        {
            return b"DROP".to_vec();
        }
        if command.starts_with("EXAMINE") && command.contains("Cestino") {
            return b"* 0 EXISTS\r\n* OK [UIDVALIDITY 3] ok\r\n".to_vec();
        }
        gmail_mailbox(command)
    })
    .await;
    f.sync.imap = Some(flymail_mail::imap::Target::local_test_server(port));
    f.sync.run_once().await.unwrap();

    let error = f.sync.backfill(false).await.unwrap_err();
    assert!(error.is_transient());
    // The newest messages are already there.
    let subjects = inbox_subjects(&f).await;
    assert_eq!(subjects[0], "Messaggio 100");
    let count = |f: &Fixture| {
        let store = f.store.clone();
        async move {
            store
                .read(move |c| repo::count_messages(c, account))
                .await
                .unwrap()
        }
    };
    assert_eq!(count(&f).await, 60);

    log.lock().unwrap().clear();
    f.sync.backfill(false).await.unwrap();
    assert_eq!(count(&f).await, 100);
    // It resumed below UID 41 instead of starting again.
    let first_fetch = log
        .lock()
        .unwrap()
        .iter()
        .find(|c| c.starts_with("UID FETCH"))
        .cloned()
        .unwrap();
    assert!(first_fetch.starts_with("UID FETCH 1:40 "), "{first_fetch}");

    let (labels, message, body, bodies) = f
        .store
        .read(move |c| {
            let id: i64 = c.query_row(
                "SELECT id FROM messages WHERE remote_id = '1063'",
                [],
                |r| r.get(0),
            )?;
            Ok((
                repo::message_labels(c, account, "1063")?.unwrap(),
                repo::get_message(c, id)?.unwrap(),
                repo::get_body(c, id)?.unwrap(),
                c.query_row(
                    "SELECT COUNT(*) FROM messages WHERE body_state = 'full'",
                    [],
                    |r| r.get::<_, i64>(0),
                )?,
            ))
        })
        .await
        .unwrap();
    for label in ["INBOX", "Label_7", "CATEGORY_PROMOTIONS", "__ALL__"] {
        assert!(labels.iter().any(|l| l == label), "{label} in {labels:?}");
    }
    assert_eq!(message.subject, "Messaggio 99");
    assert!(!message.is_read);
    assert_eq!(message.snippet, "Lunedì lezione");
    assert_eq!(
        message.attachments[0].filename.as_deref(),
        Some("dispense.pdf")
    );
    let html = body.html_safe.unwrap();
    assert!(
        html.contains("Lunedì") && !html.contains("script"),
        "{html}"
    );
    assert_eq!(bodies, 100);

    // Nothing left to do: no further connection.
    log.lock().unwrap().clear();
    f.sync.backfill(false).await.unwrap();
    assert!(log.lock().unwrap().is_empty());
}

#[tokio::test]
async fn quota_errors_are_retried_and_one_bad_message_does_not_stop_the_sync() {
    let f = fixture().await;
    Mock::given(method("GET"))
        .and(path("/gmail/v1/users/me/messages"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "messages": [{"id": "bad", "threadId": "t0"}, {"id": "ok", "threadId": "t1"}]
        })))
        .mount(&f.server)
        .await;
    Mock::given(method("GET"))
        .and(path("/gmail/v1/users/me/messages/bad"))
        .respond_with(
            ResponseTemplate::new(400).set_body_json(json!({"error": {"message": "Invalid id"}})),
        )
        .mount(&f.server)
        .await;
    // What Google answers when the per-minute quota is over.
    Mock::given(method("GET"))
        .and(path("/gmail/v1/users/me/messages/ok"))
        .respond_with(ResponseTemplate::new(403).set_body_json(json!({"error": {
            "code": 403, "status": "PERMISSION_DENIED",
            "message": "Quota exceeded for quota metric 'Queries' and limit 'Queries per minute per user'",
            "errors": [{"domain": "usageLimits", "reason": "rateLimitExceeded"}]
        }})))
        .up_to_n_times(1)
        .with_priority(1)
        .mount(&f.server)
        .await;
    mount_json(
        &f.server,
        "/gmail/v1/users/me/messages/ok",
        meta("ok", "t1", &["INBOX"], "a@b.it", "Arrivato", t(1)),
    )
    .await;
    f.sync.run_once().await.unwrap();
    f.sync.backfill(false).await.unwrap();
    assert_eq!(inbox_subjects(&f).await, ["Arrivato"]);
}

// ---------------------------------------------------------------------------------------------
// Writing

/// One message in the inbox, cached, and a history without news.
async fn with_inbox(f: &Fixture) {
    Mock::given(method("GET"))
        .and(path("/gmail/v1/users/me/messages"))
        .and(wiremock::matchers::query_param_is_missing("q"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "messages": [{"id": "m1", "threadId": "t1"}, {"id": "m2", "threadId": "t2"}]
        })))
        .mount(&f.server)
        .await;
    for (id, thread, subject) in [("m1", "t1", "Esame"), ("m2", "t2", "Pizza")] {
        mount_json(
            &f.server,
            &format!("/gmail/v1/users/me/messages/{id}"),
            meta(
                id,
                thread,
                &["INBOX", "UNREAD"],
                "Anna <anna@polito.it>",
                subject,
                t(1),
            ),
        )
        .await;
    }
    f.sync.run_once().await.unwrap();
    f.sync.backfill(false).await.unwrap();
}

async fn act(f: &Fixture, action: flymail_store::ops::Action) {
    f.store
        .write(move |tx| {
            let ids: Vec<i64> = tx
                .prepare("SELECT id FROM threads ORDER BY id")?
                .query_map([], |r| r.get(0))?
                .collect::<Result<_, _>>()?;
            flymail_store::ops::act(tx, &ids, &action)
        })
        .await
        .unwrap();
}

async fn requests(f: &Fixture, verb: &str, ending: &str) -> Vec<wiremock::Request> {
    f.server
        .received_requests()
        .await
        .unwrap()
        .into_iter()
        .filter(|r| r.method.as_str() == verb && r.url.path().ends_with(ending))
        .collect()
}

async fn new_draft(f: &Fixture, reply_to: Option<&'static str>) -> i64 {
    use flymail_store::compose::{self, DraftRow};
    let account = f.sync.account;
    f.store
        .write(move |tx| {
            let source = match reply_to {
                Some(h) => compose::message_by_header(tx, account, h)?,
                None => None,
            };
            compose::insert_draft(
                tx,
                &DraftRow {
                    account_id: account,
                    mode: if source.is_some() { "reply" } else { "new" }.into(),
                    source_message_id: source,
                    to: vec![flymail_core::mail::Address {
                        name: None,
                        email: "anna@polito.it".into(),
                    }],
                    subject: "Re: Esame".into(),
                    body_html: "<p>Grazie</p>".into(),
                    quote_html: if source.is_some() {
                        "<p>originale</p>"
                    } else {
                        ""
                    }
                    .into(),
                    ..DraftRow::default()
                },
            )
        })
        .await
        .unwrap()
}

async fn queue_send(f: &Fixture, draft: i64) {
    use flymail_store::{compose, ops};
    let account = f.sync.account;
    f.store
        .write(move |tx| {
            compose::set_draft_state(tx, draft, "queued", None, None)?;
            let send = ops::Payload::Send {
                draft,
                message_id: "unico@gmail.com".into(),
                started: None,
            };
            ops::enqueue(tx, account, &send, 0)
        })
        .await
        .unwrap();
}

#[tokio::test]
async fn label_changes_reach_gmail_in_order_and_refusals_are_undone() {
    use flymail_store::ops::Action;
    let f = fixture().await;
    with_inbox(&f).await;
    let batch = "/gmail/v1/users/me/messages/batchModify";
    // Offline first: nothing is lost, and the inbox is already empty.
    let down = Mock::given(method("POST"))
        .and(path(batch))
        .respond_with(ResponseTemplate::new(503))
        .mount_as_scoped(&f.server)
        .await;
    act(&f, Action::Read).await;
    act(&f, Action::Archive).await;
    assert!(inbox_subjects(&f).await.is_empty());
    assert!(f.sync.drain().await.unwrap_err().is_transient());
    drop(down);
    f.server.reset().await;
    Mock::given(method("POST"))
        .and(path(batch))
        .respond_with(ResponseTemplate::new(204))
        .mount(&f.server)
        .await;
    let round = f.sync.drain().await.unwrap();
    assert_eq!((round.ran, round.next), (2, None));
    let sent: Vec<Value> = requests(&f, "POST", "batchModify")
        .await
        .iter()
        .map(|r| serde_json::from_slice(&r.body).unwrap())
        .collect();
    assert_eq!(sent.len(), 2);
    assert_eq!(sent[0]["ids"], json!(["m1", "m2"]));
    assert_eq!(sent[0]["removeLabelIds"], json!(["UNREAD"]));
    assert_eq!(sent[1]["removeLabelIds"], json!(["INBOX"]));

    // Gmail refuses one of two: only that one goes back.
    f.server.reset().await;
    let refused = ResponseTemplate::new(400)
        .set_body_json(json!({"error": {"code": 400, "message": "Invalid label"}}));
    Mock::given(method("POST"))
        .and(path(batch))
        .respond_with(refused.clone())
        .mount(&f.server)
        .await;
    Mock::given(method("POST"))
        .and(path("/gmail/v1/users/me/messages/m1/modify"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"id": "m1"})))
        .mount(&f.server)
        .await;
    Mock::given(method("POST"))
        .and(path("/gmail/v1/users/me/messages/m2/modify"))
        .respond_with(refused)
        .mount(&f.server)
        .await;
    act(&f, Action::ToInbox).await;
    assert_eq!(inbox_subjects(&f).await.len(), 2);
    f.sync.drain().await.unwrap();
    assert_eq!(inbox_subjects(&f).await, ["Esame"]);
    assert!(f.events.lock().unwrap().iter().any(|e| matches!(
        e,
        SyncEvent::Refused { detail, draft: None, .. } if detail == "Invalid label"
    )));
}

#[tokio::test]
async fn replies_keep_the_thread_and_are_never_sent_twice() {
    let f = fixture().await;
    with_inbox(&f).await;
    let draft = new_draft(&f, Some("m1@mail")).await;
    // "Tell me if nobody answers within three days."
    f.store
        .write(|tx| {
            tx.execute("UPDATE drafts SET follow_up_days = 3", [])?;
            Ok(())
        })
        .await
        .unwrap();
    queue_send(&f, draft).await;
    // The answer to the first request is lost (a server error after the message left).
    let upload = "/upload/gmail/v1/users/me/messages/send";
    Mock::given(method("POST"))
        .and(path(upload))
        .respond_with(ResponseTemplate::new(502))
        .expect(1)
        .mount(&f.server)
        .await;
    let lost = f.sync.drain().await.unwrap_err();
    assert!(lost.is_transient(), "{lost}");
    let sent = requests(&f, "POST", "messages/send").await;
    let body = String::from_utf8_lossy(&sent[0].body).into_owned();
    assert!(body.contains(r#"{"threadId":"t1"}"#), "{body}");
    assert!(body.contains("In-Reply-To: <m1@mail>"));
    assert!(body.contains("References: <m1@mail>"));
    assert!(body.contains("Message-ID: <unico@gmail.com>"));
    assert!(body.contains("gmail_quote") && body.contains("originale"));

    // The message is among the sent ones: the second attempt finds it and stops.
    Mock::given(method("GET"))
        .and(path("/gmail/v1/users/me/messages"))
        .and(wiremock::matchers::query_param_contains("q", "in:sent"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "messages": [{"id": "s1", "threadId": "t1"}]
        })))
        .mount(&f.server)
        .await;
    let mut copy = meta("s1", "t1", &["SENT"], "me@gmail.com", "Re: Esame", t(5));
    copy["payload"]["headers"][1]["value"] = json!("anna@polito.it");
    mount_json(&f.server, "/gmail/v1/users/me/messages/s1", copy).await;
    // Do not wait for real: the request left long ago.
    f.store
        .write(|tx| {
            tx.execute(
                "UPDATE pending_ops SET payload = json_set(payload, '$.started', ?1)",
                [repo::now_ms() - 60_000],
            )?;
            Ok(())
        })
        .await
        .unwrap();
    f.sync.drain().await.unwrap();
    assert_eq!(requests(&f, "POST", "messages/send").await.len(), 1);
    let account = f.sync.account;
    assert!(
        f.events
            .lock()
            .unwrap()
            .contains(&SyncEvent::Sent { account, draft })
    );
    let left = f
        .store
        .read(flymail_store::compose::list_drafts)
        .await
        .unwrap();
    assert!(left.is_empty());
    let (message, days): (String, f64) = f
        .store
        .read(|c| {
            Ok(c.query_row(
                "SELECT message_id, (until - ?1) / 86400000.0 FROM follow_ups",
                [repo::now_ms()],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?)
        })
        .await
        .unwrap();
    assert_eq!(message, "unico@gmail.com");
    assert!((2.9..=3.0).contains(&days), "{days}");
}

#[tokio::test]
async fn a_refused_message_stays_as_a_draft_with_the_reason() {
    let f = fixture().await;
    with_inbox(&f).await;
    let draft = new_draft(&f, None).await;
    queue_send(&f, draft).await;
    Mock::given(method("POST"))
        .and(path("/upload/gmail/v1/users/me/messages/send"))
        .respond_with(
            ResponseTemplate::new(400)
                .set_body_json(json!({"error": {"code": 400, "message": "Invalid To header"}})),
        )
        .expect(1)
        .mount(&f.server)
        .await;
    f.sync.drain().await.unwrap();
    let row = f
        .store
        .read(move |c| flymail_store::compose::get_draft(c, draft))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(row.state, "failed");
    assert_eq!(row.last_error.as_deref(), Some("Invalid To header"));
}

#[tokio::test]
async fn drafts_follow_gmail_in_both_directions() {
    use flymail_store::{compose, ops};
    let f = fixture().await;
    with_inbox(&f).await;
    let account = f.sync.account;
    let draft = new_draft(&f, None).await;
    f.store
        .write(move |tx| ops::enqueue_draft_upload(tx, account, draft, 0))
        .await
        .unwrap();
    Mock::given(method("POST"))
        .and(path("/upload/gmail/v1/users/me/drafts"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "id": "r1", "message": {"id": "d1", "threadId": "t9"}
        })))
        .expect(1)
        .mount(&f.server)
        .await;
    let saved = meta("d1", "t9", &["DRAFT"], "me@gmail.com", "Oggetto", t(5));
    mount_json(&f.server, "/gmail/v1/users/me/messages/d1", saved).await;
    f.sync.drain().await.unwrap();
    // Listed and counted at once, whatever Gmail said the last time.
    let count = || async {
        let folders = f.store.read(repo::list_folders).await.unwrap();
        let drafts = folders.iter().find(|f| f.role.as_deref() == Some("drafts"));
        drafts.map(|f| f.total)
    };
    assert_eq!(count().await, Some(1));

    // Edited on the web: a new message takes the place of the old one.
    Mock::given(method("GET"))
        .and(path("/gmail/v1/users/me/history"))
        .and(query_param("startHistoryId", "100"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "historyId": "150",
            "history": [
                {"messagesDeleted": [{"message": {"id": "d1", "threadId": "t9"}}]},
                {"messagesAdded": [{"message": {"id": "d2", "threadId": "t9"}}]}
            ]
        })))
        .mount(&f.server)
        .await;
    mount_json(
        &f.server,
        "/gmail/v1/users/me/drafts/r1",
        json!({"id": "r1", "message": {"id": "d2", "threadId": "t9"}}),
    )
    .await;
    let mut edited = meta(
        "d2",
        "t9",
        &["DRAFT"],
        "me@gmail.com",
        "Nuovo oggetto",
        t(6),
    );
    let html = "<p>Testo dal web<script>x()</script></p><div class=\"gmail_quote\">vecchio</div>";
    edited["payload"]["parts"][1]["body"] =
        json!({"size": html.len(), "data": URL_SAFE_NO_PAD.encode(html)});
    mount_json(&f.server, "/gmail/v1/users/me/messages/d2", edited).await;
    f.sync.run_once().await.unwrap();
    let row = f
        .store
        .read(move |c| compose::get_draft(c, draft))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(row.subject, "Nuovo oggetto");
    assert!(row.body_html.contains("Testo dal web") && !row.body_html.contains("script"));
    assert!(row.quote_html.contains("vecchio"));
    assert_eq!(row.remote_message_id.as_deref(), Some("d2"));
    assert_eq!(count().await, Some(1));
}

#[tokio::test]
async fn a_trashed_draft_is_found_even_after_gmail_gave_it_a_new_message() {
    use flymail_store::{compose, ops};
    let f = fixture().await;
    with_inbox(&f).await;
    let account = f.sync.account;
    let draft = new_draft(&f, None).await;
    let thread = f
        .store
        .write(move |tx| {
            compose::set_draft_remote(tx, draft, Some("r1"), Some("old"))?;
            tx.execute(
                "INSERT INTO threads (account_id, remote_thread_id, subject, last_message_at)
                 VALUES (?1, 't9', 'Bozza', 1)",
                [account],
            )?;
            let thread = tx.last_insert_rowid();
            tx.execute(
                "INSERT INTO messages (account_id, thread_id, remote_id, received_at, is_draft)
                 VALUES (?1, ?2, 'old', 1, 1)",
                [account, thread],
            )?;
            Ok(thread)
        })
        .await
        .unwrap();
    // Saved again meanwhile: the draft is the same, its message is another one.
    mount_json(
        &f.server,
        "/gmail/v1/users/me/drafts/r1",
        json!({"id": "r1", "message": {"id": "new", "threadId": "t9"}}),
    )
    .await;
    // Gmail does not take it into the trash: it is deleted, like on its website.
    Mock::given(method("POST"))
        .and(path("/gmail/v1/users/me/messages/new/modify"))
        .respond_with(ResponseTemplate::new(400).set_body_json(json!({
            "error": {"code": 400, "message": "Invalid label: TRASH"}
        })))
        .expect(1)
        .mount(&f.server)
        .await;
    Mock::given(method("DELETE"))
        .and(path("/gmail/v1/users/me/drafts/r1"))
        .respond_with(ResponseTemplate::new(204))
        .expect(1)
        .mount(&f.server)
        .await;
    f.store
        .write(move |tx| ops::act(tx, &[thread], &ops::Action::Trash))
        .await
        .unwrap();
    f.sync.drain().await.unwrap();
    assert!(
        !f.events
            .lock()
            .unwrap()
            .iter()
            .any(|e| matches!(e, SyncEvent::Refused { .. }))
    );
}

#[tokio::test]
async fn what_the_devices_say_is_kept_in_a_hidden_label_and_is_not_mail() {
    use flymail_mail::devices::{Devices, FOLDER, Key, Peer, SUBJECT, Shelf as _};

    let f = fixture().await;
    Mock::given(method("POST"))
        .and(path("/gmail/v1/users/me/labels"))
        .and(wiremock::matchers::body_partial_json(json!({
            "name": FOLDER, "labelListVisibility": "labelHide", "messageListVisibility": "hide"
        })))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(json!({"id": "Label_9", "name": FOLDER})),
        )
        .expect(1)
        .mount(&f.server)
        .await;
    Mock::given(method("POST"))
        .and(path("/upload/gmail/v1/users/me/messages"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"id": "s1"})))
        .expect(1)
        .mount(&f.server)
        .await;
    let key = Key::random(100);
    let me = Peer {
        id: "a".into(),
        name: "Mac".into(),
        platform: "macos".into(),
        at: 0,
    };
    let mut side = Devices::new(
        f.store.clone(),
        key,
        me,
        "me@gmail.com".into(),
        str::to_owned,
    );
    side.round(&f.sync).await.unwrap();
    let sent = f
        .server
        .received_requests()
        .await
        .unwrap()
        .into_iter()
        .find(|r| r.url.path().starts_with("/upload/"))
        .unwrap();
    let body = String::from_utf8_lossy(&sent.body).into_owned();
    assert!(body.contains(r#"{"labelIds":["Label_9"]}"#));
    let raw = body.split("message/rfc822\r\n\r\n").nth(1).unwrap();

    // Read back as Gmail gives it.
    mount_json(
        &f.server,
        "/gmail/v1/users/me/messages/s1",
        json!({"raw": URL_SAFE_NO_PAD.encode(raw)}),
    )
    .await;
    let read = f.sync.read("s1").await.unwrap().unwrap();
    assert!(String::from_utf8_lossy(&read).contains("X-Flymail: state.100."));

    // The history of the mailbox names it too.
    mount_json(
        &f.server,
        "/gmail/v1/users/me/messages",
        json!({"messages": [{"id": "s2", "threadId": "s2"}, {"id": "m1", "threadId": "m1"}]}),
    )
    .await;
    for (id, from, subject) in [
        ("s2", "Flymail <me@gmail.com>", SUBJECT),
        // Someone else cannot hide a message this way.
        ("m1", "Altri <x@y.it>", SUBJECT),
    ] {
        mount_json(
            &f.server,
            &format!("/gmail/v1/users/me/messages/{id}"),
            meta(id, id, &["INBOX"], from, subject, t(1)),
        )
        .await;
    }
    f.sync.run_once().await.unwrap();
    f.sync.backfill(false).await.unwrap();
    assert_eq!(inbox_subjects(&f).await.len(), 1);
    assert!(f.events.lock().unwrap().contains(&SyncEvent::Devices {
        account: f.sync.account
    }));
}
