//! IMAP accounts against a server in memory, with and without its extensions.
#![allow(clippy::unwrap_used, reason = "test setup")]
#![allow(
    clippy::too_many_lines,
    reason = "each test tells one story end to end"
)]

mod support;

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use flymail_core::mail::Address;
use flymail_core::server::{AuthMethod, Security, ServerConfig};
use flymail_mail::imap::sync::{ImapSync, Setup};
use flymail_mail::sync::{SyncError, SyncEvent};
use flymail_store::compose::{self as drafts, DraftRow};
use flymail_store::mail::{self as repo, NewAccount};
use flymail_store::ops::{self, Action, Payload};
use flymail_store::{DbKey, Store};
use support::{PASSWORD, Server, mail};
use tokio::sync::Notify;

const FULL: &str = "UIDPLUS MOVE CONDSTORE IDLE";

struct Fixture {
    _dir: tempfile::TempDir,
    server: Server,
    store: Store,
    sync: ImapSync,
    account: i64,
    events: Arc<Mutex<Vec<SyncEvent>>>,
}

fn config(port: u16) -> ServerConfig {
    ServerConfig {
        host: "127.0.0.1".into(),
        port,
        security: Security::Plain,
        username: "io@example.it".into(),
        auth: AuthMethod::Auto,
        legacy: None,
    }
}

/// The app just started: it looks at every folder.
fn connect(
    server: &Server,
    store: &Store,
    account: i64,
    events: &Arc<Mutex<Vec<SyncEvent>>>,
) -> ImapSync {
    let sink = events.clone();
    ImapSync::new(Setup {
        store: store.clone(),
        account,
        account_email: "io@example.it".into(),
        imap: config(server.imap_port),
        smtp: config(server.smtp_port),
        imap_password: PASSWORD.to_owned().into(),
        smtp_password: PASSWORD.to_owned().into(),
        events: Arc::new(move |e| sink.lock().unwrap().push(e)),
    })
}

async fn fixture(capabilities: &str) -> Fixture {
    let server = Server::start(capabilities).await;
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("f.db"), &DbKey::from_bytes([1; 32])).unwrap();
    let account = store
        .write(|tx| {
            repo::insert_account(
                tx,
                &NewAccount {
                    provider: "imap".into(),
                    email: "io@example.it".into(),
                    display_name: "Io".into(),
                    label: "Prova".into(),
                    color: "palette:blue".into(),
                },
            )
        })
        .await
        .unwrap();
    let events: Arc<Mutex<Vec<SyncEvent>>> = Arc::default();
    let sync = connect(&server, &store, account, &events);
    Fixture {
        _dir: dir,
        server,
        store,
        sync,
        account,
        events,
    }
}

impl Fixture {
    /// Folder → subjects of the conversations shown there; `*` marks the unread ones.
    async fn view(&self) -> BTreeMap<String, Vec<String>> {
        self.store
            .read(|c| {
                let mut stmt = c.prepare(
                    "SELECT f.remote_id, t.subject || iif(tf.unread, '*', '') FROM thread_folders tf
                     JOIN folders f ON f.id = tf.folder_id JOIN threads t ON t.id = tf.thread_id
                     WHERE f.role <> 'all' ORDER BY f.remote_id, t.subject",
                )?;
                let mut out: BTreeMap<String, Vec<String>> = BTreeMap::new();
                for row in stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))? {
                    let (f, s): (String, String) = row?;
                    out.entry(f).or_default().push(s);
                }
                Ok(out)
            })
            .await
            .unwrap()
    }

    async fn shown(&self, folder: &str) -> Vec<String> {
        self.view().await.remove(folder).unwrap_or_default()
    }

    async fn count(&self, sql: &'static str) -> i64 {
        self.store
            .read(move |c| Ok(c.query_row(sql, [], |r| r.get(0))?))
            .await
            .unwrap()
    }

    async fn thread(&self, subject: &'static str) -> i64 {
        self.store
            .read(move |c| {
                Ok(c.query_row(
                    "SELECT id FROM threads WHERE subject = ?1",
                    [subject],
                    |r| r.get(0),
                )?)
            })
            .await
            .unwrap()
    }

    async fn act(&self, subject: &'static str, action: Action) -> Vec<i64> {
        let thread = self.thread(subject).await;
        self.store
            .write(move |tx| ops::act(tx, &[thread], &action))
            .await
            .unwrap()
    }

    /// First look, history, and a look at every folder.
    async fn settle(&self) {
        self.sync.run_once().await.unwrap();
        self.sync.backfill().await.unwrap();
    }

    async fn draft(&self, to: &'static str, subject: &'static str) -> i64 {
        let account = self.account;
        self.store
            .write(move |tx| {
                drafts::insert_draft(
                    tx,
                    &DraftRow {
                        account_id: account,
                        mode: "new".into(),
                        to: vec![Address {
                            name: None,
                            email: to.into(),
                        }],
                        bcc: vec![Address {
                            name: None,
                            email: "nascosto@example.org".into(),
                        }],
                        subject: subject.into(),
                        body_html: "<p>Ciao</p>".into(),
                        ..DraftRow::default()
                    },
                )
            })
            .await
            .unwrap()
    }

    async fn send(&self, id: i64) {
        let account = self.account;
        self.store
            .write(move |tx| {
                drafts::set_draft_state(tx, id, "queued", None, None)?;
                ops::enqueue(
                    tx,
                    account,
                    &Payload::Send {
                        draft: id,
                        message_id: format!("inviato-{id}@example.it"),
                        started: None,
                    },
                    0,
                )
            })
            .await
            .unwrap();
        self.sync.drain().await.unwrap();
    }
}

fn populate(server: &Server) {
    server.edit(|s| {
        s.add_folder("Sent Messages", "\\Sent");
        s.add_folder("Deleted Messages", "\\Trash");
        s.add_folder("Archive", "\\Archive");
        s.add_folder("Drafts", "\\Drafts");
        s.add_folder("Junk", "\\Junk");
        s.add_folder("Universit&AOA-", "");
        s.put(
            "INBOX",
            &[],
            &mail("a@x", "Anna <anna@example.org>", "uno", ""),
        );
        s.put(
            "INBOX",
            &["\\Seen"],
            &mail("b@x", "Bruno <bruno@example.org>", "due", ""),
        );
        s.put(
            "Sent Messages",
            &["\\Seen"],
            &mail(
                "c@x",
                "io@example.it",
                "Re: due",
                "In-Reply-To: <b@x>\r\nReferences: <b@x>\r\n",
            ),
        );
        s.put(
            "Universit&AOA-",
            &["\\Seen", "\\Flagged"],
            &mail("d@x", "prof@example.edu", "esame", ""),
        );
    });
}

#[tokio::test]
async fn downloads_folders_threads_and_texts() {
    for capabilities in [FULL, ""] {
        let f = fixture(capabilities).await;
        populate(&f.server);
        f.settle().await;
        let view = f.view().await;
        assert_eq!(view["INBOX"], ["due", "uno*"]);
        // The answer is in the same conversation, in both folders.
        assert_eq!(view["SENT"], ["due"]);
        assert_eq!(view["f:Universit&AOA-"], ["esame"]);
        assert_eq!(view["STARRED"], ["esame"]);
        assert_eq!(f.count("SELECT COUNT(*) FROM messages").await, 4);
        assert_eq!(
            f.count("SELECT COUNT(*) FROM messages WHERE body_state = 'full' AND snippet LIKE 'Testo di%'")
                .await,
            4
        );
        let folders = f.store.read(repo::list_folders).await.unwrap();
        let inbox = folders.iter().find(|x| x.remote_id == "INBOX").unwrap();
        assert_eq!((inbox.total, inbox.unread), (2, 1));
        assert!(folders.iter().any(|x| x.name == "Università"));

        // Nothing new: nothing changes.
        assert!(!f.sync.run_once().await.unwrap());
    }
}

#[tokio::test]
async fn follows_what_happens_elsewhere() {
    for capabilities in [FULL, ""] {
        let f = fixture(capabilities).await;
        populate(&f.server);
        f.settle().await;
        f.server.edit(|s| {
            s.modseq += 1;
            let modseq = s.modseq;
            let inbox = s.folder("INBOX");
            // Read on the phone, deleted on the phone, and one more arrives.
            inbox.messages[0].flags.push("\\Seen".into());
            inbox.messages[0].modseq = modseq;
            inbox.messages.remove(1);
            s.put("INBOX", &[], &mail("e@x", "carla@example.org", "tre", ""));
        });
        assert!(f.sync.run_once().await.unwrap());
        assert_eq!(f.shown("INBOX").await, ["tre*", "uno"], "{capabilities}");
    }
}

#[tokio::test]
async fn a_renumbered_folder_makes_no_duplicates() {
    let f = fixture(FULL).await;
    populate(&f.server);
    f.settle().await;
    f.server.edit(|s| {
        let inbox = s.folder("INBOX");
        inbox.validity = 2;
        inbox.next = 100;
        for (i, m) in inbox.messages.iter_mut().enumerate() {
            m.uid = 50 + u32::try_from(i).unwrap();
        }
        inbox.messages.remove(0);
    });
    f.sync.run_once().await.unwrap();
    // Meanwhile the list stays as it was.
    assert_eq!(f.shown("INBOX").await, ["due", "uno*"]);
    f.sync.backfill().await.unwrap();
    let again = ImapSync::clone(&f.sync);
    again.run_once().await.unwrap();
    assert_eq!(f.count("SELECT COUNT(*) FROM imap_copies").await, 3);
    f.store
        .write({
            let account = f.account;
            move |tx| flymail_store::imap::purge_orphans(tx, account)
        })
        .await
        .unwrap();
    assert_eq!(f.shown("INBOX").await, ["due"]);
    assert_eq!(f.count("SELECT COUNT(*) FROM messages").await, 3);
}

#[tokio::test]
async fn actions_reach_the_server_and_can_be_undone() {
    for capabilities in [FULL, "", "UIDPLUS"] {
        let f = fixture(capabilities).await;
        populate(&f.server);
        f.settle().await;
        // Another client left a message marked: it must survive our deletions.
        f.server.edit(|s| {
            s.put(
                "INBOX",
                &["\\Deleted"],
                &mail("z@x", "z@example.org", "marcato", ""),
            );
        });

        let archived = f.act("uno", Action::Archive).await;
        assert_eq!(f.shown("INBOX").await, ["due"]);
        assert_eq!(f.shown("ARCHIVE").await, ["uno*"]);
        f.sync.drain().await.unwrap();
        f.sync.run_once().await.unwrap();
        assert_eq!(f.shown("ARCHIVE").await, ["uno*"], "{capabilities}");
        f.server.edit(|s| {
            assert_eq!(s.subjects("Archive"), ["uno"]);
            assert_eq!(s.subjects("INBOX"), ["due", "marcato"]);
        });

        f.store
            .write(move |tx| ops::undo(tx, &archived))
            .await
            .unwrap();
        assert_eq!(f.shown("INBOX").await, ["due", "uno*"]);
        f.act("uno", Action::Read).await;
        f.act("uno", Action::Star).await;
        f.sync.drain().await.unwrap();
        f.sync.run_once().await.unwrap();
        assert_eq!(f.shown("INBOX").await, ["due", "uno"], "{capabilities}");
        f.server.edit(|s| {
            assert!(s.subjects("Archive").is_empty());
            let m = s.folder("INBOX").messages.last().unwrap();
            assert!(m.flags.contains(&"\\Seen".into()) && m.flags.contains(&"\\Flagged".into()));
        });

        // The whole conversation goes to the trash, the message sent included, and back.
        let trashed = f.act("due", Action::Trash).await;
        f.sync.drain().await.unwrap();
        f.sync.run_once().await.unwrap();
        let view = f.view().await;
        assert_eq!(view["TRASH"], ["due"]);
        assert!(!view.contains_key("SENT"), "{view:?}");
        f.server
            .edit(|s| assert_eq!(s.subjects("Deleted Messages").len(), 2));
        f.store
            .write(move |tx| ops::undo(tx, &trashed))
            .await
            .unwrap();
        f.sync.drain().await.unwrap();
        f.sync.run_once().await.unwrap();
        let view = f.view().await;
        assert_eq!(view["SENT"], ["due"]);
        assert!(view["INBOX"].contains(&"due".to_owned()));
        f.server
            .edit(|s| assert_eq!(s.subjects("Sent Messages"), ["Re: due"]));
        assert_eq!(f.count("SELECT COUNT(*) FROM messages").await, 4);
    }
}

#[tokio::test]
async fn conversations_join_in_any_order() {
    let f = fixture(FULL).await;
    f.server.edit(|s| {
        s.add_folder("Vecchia", "");
        // The inbox comes first: the last answer is there before what it answers to.
        s.put(
            "Vecchia",
            &["\\Seen"],
            &mail("1@x", "anna@example.org", "gita", ""),
        );
        s.put(
            "Vecchia",
            &["\\Seen"],
            &mail(
                "2@x",
                "bruno@example.org",
                "Re: gita",
                "In-Reply-To: <1@x>\r\n",
            ),
        );
        s.put(
            "INBOX",
            &[],
            &mail(
                "3@x",
                "carla@example.org",
                "R: gita",
                "In-Reply-To: <2@x>\r\n",
            ),
        );
        // The same subject alone does not make a conversation.
        s.put("INBOX", &[], &mail("4@x", "dino@example.org", "gita", ""));
    });
    f.settle().await;
    assert_eq!(f.count("SELECT COUNT(*) FROM threads").await, 2);
    assert_eq!(f.count("SELECT MAX(message_count) FROM threads").await, 3);
    assert_eq!(f.shown("INBOX").await, ["gita*", "gita*"]);
}

#[tokio::test]
async fn messages_to_oneself_come_and_go_like_the_others() {
    let f = fixture(FULL).await;
    populate(&f.server);
    let note = mail("n@x", "io@example.it", "appunto", "");
    f.server.edit(|s| {
        s.put("Sent Messages", &["\\Seen"], &note);
        s.put("INBOX", &[], &note);
    });
    f.settle().await;
    f.act("appunto", Action::Archive).await;
    f.sync.drain().await.unwrap();
    f.act("appunto", Action::ToInbox).await;
    f.sync.drain().await.unwrap();
    f.sync.run_once().await.unwrap();
    assert!(f.shown("INBOX").await.contains(&"appunto*".to_owned()));
    assert!(
        f.shown("SENT")
            .await
            .iter()
            .any(|s| s.starts_with("appunto"))
    );
    f.server.edit(|s| {
        assert!(s.subjects("Archive").is_empty());
        assert_eq!(s.subjects("Sent Messages"), ["Re: due", "appunto"]);
    });
}

#[tokio::test]
async fn a_refused_move_goes_back() {
    let f = fixture(FULL).await;
    populate(&f.server);
    f.settle().await;
    f.server.edit(|s| s.refuse = Some("Archive".into()));
    f.act("uno", Action::Archive).await;
    f.sync.drain().await.unwrap();
    assert_eq!(f.shown("INBOX").await, ["due", "uno*"]);
    assert!(f.events.lock().unwrap().iter().any(
        |e| matches!(e, SyncEvent::Refused { detail, .. } if detail.contains("spazio finito"))
    ));
}

#[tokio::test]
async fn missing_folders_are_created_when_needed() {
    let f = fixture("UIDPLUS MOVE").await;
    f.server.edit(|s| {
        s.put("INBOX", &[], &mail("a@x", "anna@example.org", "uno", ""));
    });
    f.settle().await;
    f.act("uno", Action::Archive).await;
    f.sync.drain().await.unwrap();
    f.server
        .edit(|s| assert_eq!(s.subjects("Archive"), ["uno"]));
    f.sync.run_once().await.unwrap();
    f.sync.backfill().await.unwrap();
    assert_eq!(f.shown("ARCHIVE").await, ["uno*"]);
}

#[tokio::test]
async fn sends_and_files_the_message() {
    let f = fixture("UIDPLUS").await;
    populate(&f.server);
    f.settle().await;
    let id = f.draft("anna@example.org", "saluti").await;
    f.send(id).await;
    f.sync.drain().await.unwrap();
    f.server.edit(|s| {
        let (from, to, text) = &s.delivered[0];
        assert_eq!(from, "io@example.it");
        assert_eq!(to, &["anna@example.org", "nascosto@example.org"]);
        assert!(!text.contains("nascosto"), "hidden recipients leaked");
        assert_eq!(s.subjects("Sent Messages"), ["Re: due", "saluti"]);
    });
    assert_eq!(f.shown("SENT").await, ["due", "saluti"]);
    assert_eq!(f.count("SELECT COUNT(*) FROM drafts").await, 0);
    assert_eq!(f.count("SELECT COUNT(*) FROM blobs").await, 0);

    // A wrong address comes back to the user, with the reason.
    let id = f.draft("inesistente@example.org", "errore").await;
    f.send(id).await;
    let events = f.events.lock().unwrap().clone();
    assert!(events.iter().any(|e| matches!(e,
        SyncEvent::Refused { draft: Some(d), detail, .. } if *d == id && detail.contains("utente sconosciuto"))));
}

#[tokio::test]
async fn an_unconfirmed_delivery_is_never_repeated() {
    let f = fixture("UIDPLUS").await;
    populate(&f.server);
    f.settle().await;
    f.server.edit(|s| s.drop_after_data = true);
    let id = f.draft("anna@example.org", "saluti").await;
    f.send(id).await;
    f.sync.drain().await.unwrap();
    f.server.edit(|s| assert_eq!(s.delivered.len(), 1));
    assert!(f.events.lock().unwrap().iter().any(|e| matches!(e,
        SyncEvent::Refused { detail, .. } if detail.contains("non ha confermato"))));
}

#[tokio::test]
async fn drafts_travel_both_ways() {
    let f = fixture("UIDPLUS").await;
    populate(&f.server);
    f.settle().await;
    let account = f.account;
    let id = f.draft("anna@example.org", "prima").await;
    for subject in ["prima", "seconda"] {
        f.store
            .write(move |tx| {
                let mut d = drafts::get_draft(tx, id)?.unwrap();
                d.subject = subject.into();
                drafts::update_draft(tx, &d)?;
                ops::enqueue_draft_upload(tx, account, id, 0)
            })
            .await
            .unwrap();
        f.sync.drain().await.unwrap();
    }
    f.server
        .edit(|s| assert_eq!(s.subjects("Drafts"), ["seconda"]));
    f.sync.run_once().await.unwrap();
    assert_eq!(f.shown("DRAFT").await, ["seconda"]);

    // From the list to the trash, then restored: the draft is a draft again.
    f.act("seconda", Action::Trash).await;
    f.sync.drain().await.unwrap();
    f.sync.run_once().await.unwrap();
    f.server.edit(|s| {
        assert!(s.subjects("Drafts").is_empty());
        assert_eq!(s.subjects("Deleted Messages"), ["seconda"]);
    });
    f.act("seconda", Action::ToInbox).await;
    f.sync.drain().await.unwrap();
    f.server
        .edit(|s| assert_eq!(s.subjects("Drafts"), ["seconda"]));

    // Written on the phone, opened here.
    f.server.edit(|s| {
        s.put(
            "Drafts",
            &["\\Draft", "\\Seen"],
            &mail("tel@x", "io@example.it", "dal telefono", ""),
        );
    });
    f.sync.run_once().await.unwrap();
    let message = f
        .count("SELECT id FROM messages WHERE subject = 'dal telefono'")
        .await;
    let opened = f.sync.open_draft_message(message).await.unwrap();
    let d = f
        .store
        .read(move |c| drafts::get_draft(c, opened))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(d.subject, "dal telefono");
    assert!(d.body_html.contains("Testo di dal telefono"));
}

#[tokio::test]
async fn new_mail_arrives_at_once_with_idle() {
    let f = fixture(FULL).await;
    populate(&f.server);
    f.settle().await;
    f.sync.run_once().await.unwrap();
    let wake = Arc::new(Notify::new());
    let waiting = {
        let (sync, wake) = (f.sync.clone(), wake.clone());
        tokio::spawn(async move { sync.wait(Duration::from_secs(30), &wake).await })
    };
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(!waiting.is_finished());
    f.server.edit(|s| {
        s.put("INBOX", &[], &mail("n@x", "nina@example.org", "novità", ""));
    });
    tokio::time::timeout(Duration::from_secs(3), waiting)
        .await
        .expect("IDLE did not notice")
        .unwrap();
    f.sync.run_once().await.unwrap();
    assert_eq!(f.shown("INBOX").await, ["due", "novità*", "uno*"]);

    // Interrupted from outside, the same connection keeps working.
    let waiting = {
        let (sync, wake) = (f.sync.clone(), wake.clone());
        tokio::spawn(async move { sync.wait(Duration::from_secs(30), &wake).await })
    };
    tokio::time::sleep(Duration::from_millis(100)).await;
    wake.notify_one();
    tokio::time::timeout(Duration::from_secs(3), waiting)
        .await
        .unwrap()
        .unwrap();
    assert!(!f.sync.run_once().await.unwrap());
}

#[tokio::test]
async fn a_wrong_password_asks_to_reconnect() {
    let f = fixture("").await;
    let sync = ImapSync::new(Setup {
        store: f.store.clone(),
        account: f.account,
        account_email: "io@example.it".into(),
        imap: config(f.server.imap_port),
        smtp: config(f.server.smtp_port),
        imap_password: "sbagliata".to_owned().into(),
        smtp_password: "sbagliata".to_owned().into(),
        events: Arc::new(|_| {}),
    });
    let error = sync.run_once().await.unwrap_err();
    assert!(error.needs_reconnect(), "{error}");
    assert!(!error.to_string().contains("sbagliata"));
    assert!(matches!(error, SyncError::Imap(_)));
}

#[tokio::test]
async fn new_messages_go_where_the_user_taught() {
    use flymail_store::lessons;
    let f = fixture(FULL).await;
    populate(&f.server);
    f.server.edit(|s| {
        s.put(
            "Junk",
            &[],
            &mail("s1@x", "Shop <vero@shop.it>", "sconti", ""),
        );
    });
    f.settle().await;
    f.sync.run_once().await.unwrap();
    for (subject, action) in [("sconti", Action::ToInbox), ("uno", Action::Spam)] {
        let thread = f.thread(subject).await;
        f.store
            .write(move |tx| {
                lessons::note_action(tx, &[thread], &action)?;
                // The messages of the test are all of a day long gone.
                tx.execute("UPDATE spam_lessons SET created_at = 0", [])?;
                ops::act(tx, &[thread], &action)
            })
            .await
            .unwrap();
    }
    f.sync.drain().await.unwrap();
    f.sync.run_once().await.unwrap();

    let passed = "Authentication-Results: mail.example.it; dkim=pass header.d=shop.it\r\n";
    f.server.edit(|s| {
        s.put(
            "Junk",
            &[],
            &mail("s2@x", "Shop <vero@shop.it>", "firmato", passed),
        );
        s.put(
            "Junk",
            &[],
            &mail("s3@x", "Shop <vero@shop.it>", "falso", ""),
        );
        s.put(
            "INBOX",
            &[],
            &mail("a2@x", "Anna <anna@example.org>", "ancora", ""),
        );
    });
    let sync = connect(&f.server, &f.store, f.account, &f.events);
    sync.run_once().await.unwrap();
    sync.drain().await.unwrap();
    sync.run_once().await.unwrap();
    f.server.edit(|s| {
        assert_eq!(s.subjects("INBOX"), ["due", "sconti", "firmato"]);
        assert_eq!(s.subjects("Junk"), ["uno", "falso", "ancora"]);
    });
    assert_eq!(f.shown("SPAM").await, ["ancora*", "falso*", "uno*"]);
}
