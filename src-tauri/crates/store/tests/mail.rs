//! Mail repository: thread aggregates, keyset pages, label changes, FTS, categories.
#![allow(clippy::unwrap_used, reason = "test helpers panic on setup errors")]

use std::collections::BTreeSet;

use flymail_core::mail::{Address, AttachmentKind, Category, CategorySource, Services};
use flymail_store::lessons::{self, Arrived};
use flymail_store::mail::{
    self, AttachmentRecord, LabelRecord, MessageRecord, NewAccount, ThreadQuery,
};
use flymail_store::ops::{self, Action};
use flymail_store::{DbKey, Store};

fn open() -> (tempfile::TempDir, Store) {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("flymail.db"), &DbKey::from_bytes([3; 32])).unwrap();
    (dir, store)
}

fn label(id: &str, role: Option<&str>) -> LabelRecord {
    LabelRecord {
        remote_id: id.into(),
        name: id.into(),
        role: role.map(Into::into),
        color: None,
        hidden: false,
        total: 0,
        unread: 0,
    }
}

fn addr(email: &str) -> Address {
    Address {
        name: Some(email.split('@').next().unwrap().to_owned()),
        email: email.into(),
    }
}

fn message(id: &str, thread: &str, at: i64, from: &str, labels: &[&str]) -> MessageRecord {
    MessageRecord {
        remote_id: id.into(),
        remote_thread_id: thread.into(),
        message_id_hdr: Some(format!("{id}@test")),
        in_reply_to: None,
        references: vec![],
        subject: format!("Oggetto {thread}"),
        from: Some(addr(from)),
        to: vec![addr("me@gmail.com")],
        cc: vec![],
        bcc: vec![],
        reply_to: vec![],
        sent_at: Some(at),
        received_at: at,
        snippet: format!("anteprima {id}"),
        size_bytes: Some(1000),
        is_read: !labels.contains(&"UNREAD"),
        is_starred: labels.contains(&"STARRED"),
        is_draft: false,
        has_calendar_invite: false,
        list_unsubscribe: None,
        one_click_unsubscribe: false,
        list_id: None,
        is_automated: false,
        category: Category::People,
        category_source: CategorySource::Heuristic,
        category_reason: None,
        labels: labels.iter().map(|s| (*s).to_owned()).collect(),
        attachments: vec![],
    }
}

async fn account(store: &Store) -> i64 {
    store
        .write(|tx| {
            let id = mail::insert_account(
                tx,
                &NewAccount {
                    provider: "gmail".into(),
                    email: "me@gmail.com".into(),
                    display_name: "Me".into(),
                    label: "Gmail".into(),
                    color: "palette:red".into(),
                },
            )?;
            mail::sync_labels(
                tx,
                id,
                &[
                    label("INBOX", Some("inbox")),
                    label("SENT", Some("sent")),
                    label("STARRED", Some("starred")),
                    label("Label_1", None),
                ],
            )?;
            Ok(id)
        })
        .await
        .unwrap()
}

async fn write(store: &Store, account: i64, messages: Vec<MessageRecord>) {
    store
        .write(move |tx| {
            let folders = mail::folder_ids(tx, account)?;
            let mut threads = BTreeSet::new();
            for m in &messages {
                threads.insert(mail::upsert_message(tx, account, m, &folders)?.thread);
            }
            mail::refresh_threads(tx, &threads)
        })
        .await
        .unwrap();
}

async fn inbox(store: &Store, account: i64) -> i64 {
    store
        .read(move |c| Ok(mail::folder_ids(c, account)?["INBOX"]))
        .await
        .unwrap()
}

#[tokio::test]
async fn threads_aggregate_their_messages() {
    let (_dir, store) = open();
    let acc = account(&store).await;
    let mut with_file = message("m2", "t1", 2_000, "anna@polito.it", &["INBOX", "UNREAD"]);
    with_file.attachments.push(AttachmentRecord {
        part_id: "1".into(),
        remote_id: Some("att".into()),
        filename: Some("Relazione.pdf".into()),
        mime_type: "application/pdf".into(),
        size_bytes: Some(52_000),
        content_id: None,
        is_inline: false,
        kind: AttachmentKind::Pdf,
    });
    write(
        &store,
        acc,
        vec![
            message("m1", "t1", 1_000, "mario@polito.it", &["INBOX"]),
            with_file,
            message("m3", "t1", 3_000, "me@gmail.com", &["SENT"]),
        ],
    )
    .await;
    let inbox = inbox(&store, acc).await;
    let page = store
        .read(move |c| {
            mail::list_threads(
                c,
                &ThreadQuery {
                    folders: vec![inbox],
                    limit: 50,
                    ..ThreadQuery::default()
                },
            )
        })
        .await
        .unwrap();
    assert_eq!(page.len(), 1);
    let t = &page[0];
    assert_eq!(t.message_count, 3);
    assert_eq!(t.unread_count, 1);
    assert_eq!(t.last_message_at, 3_000);
    assert_eq!(t.subject, "Oggetto t1");
    assert_eq!(t.snippet, "anteprima m3");
    assert_eq!(t.participants.len(), 3);
    assert_eq!(t.participants[0].email, "mario@polito.it");
    assert!(t.has_attachments);
    assert_eq!(t.attachment_preview[0].name, "Relazione.pdf");
    assert_eq!(t.last_sender.as_deref(), Some("me@gmail.com"));
}

#[tokio::test]
async fn pages_by_keyset_and_filters() {
    let (_dir, store) = open();
    let acc = account(&store).await;
    let messages = (0..120)
        .map(|i| {
            let labels: &[&str] = if i % 3 == 0 {
                &["INBOX", "UNREAD"]
            } else {
                &["INBOX"]
            };
            message(
                &format!("m{i}"),
                &format!("t{i}"),
                10_000 + i,
                "a@b.it",
                labels,
            )
        })
        .collect();
    write(&store, acc, messages).await;
    let inbox = inbox(&store, acc).await;

    let mut seen = Vec::new();
    let mut before = None;
    loop {
        let page = store
            .read(move |c| {
                mail::list_threads(
                    c,
                    &ThreadQuery {
                        folders: vec![inbox],
                        before,
                        limit: 50,
                        ..ThreadQuery::default()
                    },
                )
            })
            .await
            .unwrap();
        let Some(last) = page.last() else { break };
        before = Some((last.last_message_at, last.id));
        seen.extend(page.iter().map(|t| t.last_message_at));
    }
    assert_eq!(seen.len(), 120);
    assert!(
        seen.windows(2).all(|w| w[0] > w[1]),
        "newest first, no repeats"
    );

    let unread = store
        .read(move |c| {
            mail::list_threads(
                c,
                &ThreadQuery {
                    folders: vec![inbox],
                    unread_only: true,
                    limit: 500,
                    ..ThreadQuery::default()
                },
            )
        })
        .await
        .unwrap();
    assert_eq!(unread.len(), 40);
}

#[tokio::test]
async fn label_changes_and_deletions_move_threads() {
    let (_dir, store) = open();
    let acc = account(&store).await;
    write(
        &store,
        acc,
        vec![message("m1", "t1", 1_000, "a@b.it", &["INBOX", "UNREAD"])],
    )
    .await;
    let inbox = inbox(&store, acc).await;
    let count = |store: Store| async move {
        store
            .read(move |c| {
                mail::list_threads(
                    c,
                    &ThreadQuery {
                        folders: vec![inbox],
                        limit: 50,
                        ..ThreadQuery::default()
                    },
                )
            })
            .await
            .unwrap()
            .len()
    };
    assert_eq!(count(store.clone()).await, 1);

    // Archived on the web: INBOX removed, read.
    store
        .write(move |tx| {
            let folders = mail::folder_ids(tx, acc)?;
            let thread = mail::set_message_labels(
                tx,
                acc,
                "m1",
                &["Label_1".into()],
                true,
                false,
                &folders,
            )?
            .unwrap();
            mail::refresh_threads(tx, &BTreeSet::from([thread]))
        })
        .await
        .unwrap();
    assert_eq!(count(store.clone()).await, 0);

    // Deleted on the server: thread gone.
    store
        .write(move |tx| {
            let thread = mail::delete_message(tx, acc, "m1")?.unwrap();
            mail::refresh_threads(tx, &BTreeSet::from([thread]))
        })
        .await
        .unwrap();
    let threads: i64 = store
        .read(|c| Ok(c.query_row("SELECT COUNT(*) FROM threads", [], |r| r.get(0))?))
        .await
        .unwrap();
    assert_eq!(threads, 0);
}

#[tokio::test]
async fn full_text_finds_subject_sender_and_attachment_names() {
    let (_dir, store) = open();
    let acc = account(&store).await;
    let mut m = message("m1", "t1", 1_000, "francesca.ricci@polito.it", &["INBOX"]);
    m.subject = "Verbale della riunione".into();
    m.attachments.push(AttachmentRecord {
        part_id: "2".into(),
        remote_id: None,
        filename: Some("preventivo_finale.xlsx".into()),
        mime_type: "application/vnd.ms-excel".into(),
        size_bytes: Some(1),
        content_id: None,
        is_inline: false,
        kind: AttachmentKind::Spreadsheet,
    });
    write(&store, acc, vec![m]).await;
    let hits = |q: &'static str| {
        let store = store.clone();
        async move {
            store
                .read(move |c| {
                    Ok(c.query_row(
                        "SELECT COUNT(*) FROM messages_fts WHERE messages_fts MATCH ?1",
                        [q],
                        |r| r.get::<_, i64>(0),
                    )?)
                })
                .await
                .unwrap()
        }
    };
    assert_eq!(hits("verbale").await, 1);
    assert_eq!(hits("riunio*").await, 1);
    assert_eq!(hits("from_text:francesca").await, 1);
    assert_eq!(hits("attachments:preventivo*").await, 1);
    assert_eq!(hits("nulla").await, 0);
}

#[tokio::test]
async fn a_user_choice_of_category_survives_a_resync() {
    let (_dir, store) = open();
    let acc = account(&store).await;
    write(
        &store,
        acc,
        vec![message("m1", "t1", 1_000, "a@b.it", &["INBOX"])],
    )
    .await;
    store
        .write(|tx| {
            tx.execute(
                "UPDATE messages SET category = 'newsletters', category_source = 'user'",
                [],
            )?;
            Ok(())
        })
        .await
        .unwrap();
    // The sync sees the message again and classifies it as People.
    write(
        &store,
        acc,
        vec![message("m1", "t1", 1_000, "a@b.it", &["INBOX"])],
    )
    .await;
    let inbox = inbox(&store, acc).await;
    let counts = store
        .read(move |c| mail::category_counts(c, &[inbox]))
        .await
        .unwrap();
    assert_eq!(counts, vec![(Category::Newsletters, 1, 0)]);
}

#[tokio::test]
async fn deleting_an_account_removes_its_mail() {
    let (_dir, store) = open();
    let acc = account(&store).await;
    write(
        &store,
        acc,
        vec![message("m1", "t1", 1_000, "a@b.it", &["INBOX"])],
    )
    .await;
    store
        .write(move |tx| mail::delete_account(tx, acc))
        .await
        .unwrap();
    let left: (i64, i64, i64) = store
        .read(|c| {
            Ok(c.query_row(
                "SELECT (SELECT COUNT(*) FROM messages), (SELECT COUNT(*) FROM folders),
                        (SELECT COUNT(*) FROM messages_fts WHERE messages_fts MATCH 'anteprima')",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )?)
        })
        .await
        .unwrap();
    assert_eq!(left, (0, 0, 0));
}

#[tokio::test]
async fn always_for_this_sender_moves_older_messages_too() {
    let (_dir, store) = open();
    let acc = account(&store).await;
    write(
        &store,
        acc,
        vec![
            message("m1", "t1", 1_000, "News@Shop.it", &["INBOX"]),
            message("m2", "t2", 2_000, "news@shop.it", &["INBOX"]),
            message("m3", "t3", 3_000, "offerte@shop.it", &["INBOX"]),
            message("m4", "t4", 4_000, "anna@polito.it", &["INBOX"]),
        ],
    )
    .await;
    let inbox = inbox(&store, acc).await;
    let thread = |remote: &'static str| {
        let store = store.clone();
        async move {
            store
                .read(move |c| {
                    Ok(c.query_row(
                        "SELECT thread_id FROM messages WHERE remote_id = ?1",
                        [remote],
                        |r| r.get::<_, i64>(0),
                    )?)
                })
                .await
                .unwrap()
        }
    };
    let counts = |store: Store| async move {
        let mut c = store
            .read(move |c| mail::category_counts(c, &[inbox]))
            .await
            .unwrap();
        c.sort_by_key(|(cat, _, _)| cat.as_str());
        c
    };

    // Only this message.
    let t4 = thread("m4").await;
    store
        .write(move |tx| mail::set_thread_category(tx, t4, Category::Communications, "message"))
        .await
        .unwrap();
    // Always for this sender: both threads from news@shop.it move, the other address does not.
    let t2 = thread("m2").await;
    let changed = store
        .write(move |tx| mail::set_thread_category(tx, t2, Category::Newsletters, "sender"))
        .await
        .unwrap();
    assert_eq!(changed, 2);
    assert_eq!(
        counts(store.clone()).await,
        vec![
            (Category::Communications, 1, 0),
            (Category::Newsletters, 2, 0),
            (Category::People, 1, 0)
        ]
    );
    // Always for the domain: the third address follows, and the rules are listed.
    let t3 = thread("m3").await;
    store
        .write(move |tx| mail::set_thread_category(tx, t3, Category::Notifications, "domain"))
        .await
        .unwrap();
    assert_eq!(
        counts(store.clone()).await,
        vec![
            (Category::Communications, 1, 0),
            (Category::Notifications, 3, 0)
        ]
    );
    let rules = store.read(mail::list_category_rules).await.unwrap();
    assert_eq!(
        rules
            .iter()
            .map(|r| (r.scope.as_str(), r.value.as_str()))
            .collect::<Vec<_>>(),
        [("domain", "shop.it"), ("sender", "news@shop.it")]
    );
    // New mail from the domain follows the rule through the classifier's facts.
    let facts = store
        .read(|c| mail::sender_facts(c, "promo@shop.it", None))
        .await
        .unwrap();
    assert_eq!(facts.rule.map(|r| r.0), Some(Category::Notifications));
    let id = rules[0].id;
    assert!(
        store
            .write(move |tx| mail::delete_category_rule(tx, id))
            .await
            .unwrap()
    );
}

#[tokio::test]
async fn corrections_teach_and_rules_respect_them() {
    let (_dir, store) = open();
    let acc = account(&store).await;
    let from = |id: &str, thread: &str, at, subject: &str| MessageRecord {
        subject: subject.into(),
        category: Category::Newsletters,
        ..message(id, thread, at, "Info@Shop.it", &["INBOX"])
    };
    write(
        &store,
        acc,
        vec![
            from("m1", "t1", 10, "Il tuo ordine 12 è stato spedito"),
            from("m2", "t2", 20, "Offerte della settimana"),
        ],
    )
    .await;
    let ids: Vec<i64> = store
        .read(|c| {
            Ok(
                c.prepare("SELECT thread_id FROM messages ORDER BY remote_id")?
                    .query_map([], |r| r.get(0))?
                    .collect::<Result<_, _>>()?,
            )
        })
        .await
        .unwrap();
    let (t1, t2) = (ids[0], ids[1]);
    let category = |thread: i64| {
        let store = store.clone();
        async move {
            store
                .read(move |c| {
                    Ok(c.query_row(
                        "SELECT category FROM threads WHERE id = ?1",
                        [thread],
                        |r| r.get::<_, String>(0),
                    )?)
                })
                .await
                .unwrap()
        }
    };
    let set = |thread: i64, category: Category, scope: &'static str| {
        let store = store.clone();
        async move {
            store
                .write(move |tx| mail::set_thread_category(tx, thread, category, scope))
                .await
                .unwrap()
        }
    };

    // Only this one: nothing is learned.
    set(t1, Category::People, "message").await;
    assert!(store.read(lessons::list).await.unwrap().is_empty());
    // This one and those like it. Changing one's mind changes the lesson.
    set(t2, Category::People, "similar").await;
    assert_eq!(set(t2, Category::Notifications, "similar").await, 1);
    let learned = store
        .read(|c| Ok(mail::sender_facts(c, "info@SHOP.it", None)?.lessons))
        .await
        .unwrap();
    assert_eq!(learned.len(), 1);
    assert_eq!(learned[0].sender, "info@shop.it");
    assert_eq!(learned[0].subject, "offerte settimana");
    assert_eq!(learned[0].category, Category::Notifications);
    assert_eq!(learned[0].was, Some(Category::Newsletters));

    // "Always" takes the place of the lessons and leaves alone what was moved by hand.
    set(t2, Category::Communications, "domain").await;
    assert!(store.read(lessons::list).await.unwrap().is_empty());
    assert_eq!(category(t1).await, "people");
    assert_eq!(category(t2).await, "communications");
}

#[tokio::test]
async fn what_is_spam_is_learned_and_taken_back() {
    let (_dir, store) = open();
    let acc = account(&store).await;
    store
        .write(move |tx| {
            mail::sync_labels(
                tx,
                acc,
                &[label("INBOX", Some("inbox")), label("SPAM", Some("spam"))],
            )?;
            mail::note_sent_to(tx, &[addr("amico@x.it")], 5)
        })
        .await
        .unwrap();
    write(
        &store,
        acc,
        vec![
            message("m1", "t1", 10, "vero@shop.it", &["SPAM"]),
            message("m2", "t2", 20, "truffa@evil.com", &["INBOX"]),
            message("m3", "t3", 30, "amico@x.it", &["INBOX"]),
        ],
    )
    .await;
    let user = |remote: &'static str, action: Action| {
        let store = store.clone();
        async move {
            store
                .write(move |tx| {
                    let thread: i64 = tx.query_row(
                        "SELECT thread_id FROM messages WHERE remote_id = ?1",
                        [remote],
                        |r| r.get(0),
                    )?;
                    lessons::note_action(tx, &[thread], &action)?;
                    ops::act(tx, &[thread], &action)
                })
                .await
                .unwrap()
        }
    };
    let known = || {
        let store = store.clone();
        async move {
            let mut l: Vec<(String, bool)> = store
                .read(lessons::list_spam)
                .await
                .unwrap()
                .into_iter()
                .map(|l| (l.sender, l.spam))
                .collect();
            l.sort();
            l
        }
    };
    user("m1", Action::ToInbox).await;
    let reported = user("m2", Action::Spam).await;
    // Someone the user writes to is never thrown away by itself.
    user("m3", Action::Spam).await;
    // Back from the archive: it says nothing about spam.
    assert_eq!(
        known().await,
        [
            ("truffa@evil.com".into(), true),
            ("vero@shop.it".into(), false)
        ]
    );

    // New messages: `(id, sender, folder, authenticated, after the lesson)`.
    let later = mail::now_ms() + 60_000;
    let news = [
        ("n1", "vero@shop.it", "SPAM", true, later, "INBOX"),
        ("n2", "vero@shop.it", "SPAM", false, later, "SPAM"),
        ("n3", "vero@shop.it", "SPAM", true, 50, "SPAM"),
        ("n4", "Truffa@evil.com", "INBOX", false, later, "SPAM"),
        ("n5", "altro@evil.com", "INBOX", false, later, "INBOX"),
    ];
    for (id, from, folder, authenticated, at, expected) in news {
        write(&store, acc, vec![message(id, id, at, from, &[folder])]).await;
        let labels = store
            .write(move |tx| {
                lessons::settle(
                    tx,
                    acc,
                    &[Arrived {
                        remote_id: id.into(),
                        sender: from.into(),
                        received_at: at,
                        authenticated,
                    }],
                )?;
                Ok(mail::message_labels(tx, acc, id)?.unwrap())
            })
            .await
            .unwrap();
        assert!(labels.iter().any(|l| l == expected), "{id}: {labels:?}");
    }

    store
        .write(move |tx| {
            lessons::note_undo(tx, &reported)?;
            ops::undo(tx, &reported)
        })
        .await
        .unwrap();
    assert_eq!(known().await, [("vero@shop.it".into(), false)]);
}

#[tokio::test]
async fn search_combines_words_and_operators() {
    use flymail_core::mail::AttachmentKind;
    use flymail_store::mail::AttachmentRecord;
    use flymail_store::search::Search;

    let (_dir, store) = open();
    let acc = account(&store).await;
    let day = 86_400_000;
    let base = 1_767_225_600_000; // 2026-01-01T00:00Z
    let mut invoice = message(
        "m1",
        "t1",
        base + 10 * day,
        "mario.rossi@enel.it",
        &["INBOX"],
    );
    invoice.subject = "Fattura della luce".into();
    invoice.attachments = vec![AttachmentRecord {
        part_id: "2".into(),
        remote_id: None,
        filename: Some("bolletta.pdf".into()),
        mime_type: "application/pdf".into(),
        size_bytes: Some(1),
        content_id: None,
        is_inline: false,
        kind: AttachmentKind::Pdf,
    }];
    let mut draft = message(
        "m2",
        "t2",
        base + 20 * day,
        "anna@polito.it",
        &["INBOX", "UNREAD"],
    );
    draft.subject = "Perché la fattura è una bozza".into();
    let mut labelled = message("m3", "t3", base - 5 * day, "anna@polito.it", &["Label_1"]);
    labelled.subject = "Appunti di analisi".into();
    write(&store, acc, vec![invoice, draft, labelled]).await;

    let find = |q: &'static str| {
        let store = store.clone();
        async move {
            let s = Search::parse(q, base + 21 * day);
            let page = store.read(move |c| s.run(c, None, 50)).await.unwrap();
            page.threads
                .iter()
                .map(|t| t.subject.clone())
                .collect::<Vec<_>>()
        }
    };
    let (luce, bozza, appunti) = (
        "Fattura della luce",
        "Perché la fattura è una bozza",
        "Appunti di analisi",
    );
    // Newest match first; prefixes and missing accents still match.
    assert_eq!(find("fatt").await, [bozza, luce]);
    assert_eq!(find("perche").await, [bozza]);
    assert_eq!(find("fattura -bozza").await, [luce]);
    assert_eq!(find("-bozza -luce").await, [appunti]);
    assert_eq!(
        find("from:mario has:attachment fattura -bozza").await,
        [luce]
    );
    assert_eq!(find("has:pdf OR in:label_1").await, [luce, appunti]);
    assert_eq!(find("bolletta").await, [luce]);
    assert_eq!(find("filename:bolletta").await, [luce]);
    assert_eq!(find("is:unread").await, [bozza]);
    assert_eq!(find("after:2026-01-15").await, [bozza]);
    assert_eq!(find("before:2026-01-01").await, [appunti]);
    assert_eq!(find("newer_than:3d").await, [bozza]);
    assert_eq!(find("account:gmail categoria:persone luce").await, [luce]);
    assert_eq!(find("account:altro").await, Vec::<String>::new());
    assert_eq!(find("\"luce della\"").await, Vec::<String>::new());

    // Keyset paging over the matches.
    let first = store
        .read(move |c| Search::parse("fattura", 0).run(c, None, 1))
        .await
        .unwrap();
    assert_eq!(first.threads.len(), 1);
    let next = first.next;
    assert!(next.is_some());
    let second = store
        .read(move |c| Search::parse("fattura", 0).run(c, next, 1))
        .await
        .unwrap();
    assert_eq!(second.threads[0].subject, luce);
    assert_eq!(second.next, None);
}

#[tokio::test]
async fn avatars_are_cached_and_spam_senders_are_not_looked_up() {
    let (_dir, store) = open();
    let acc = account(&store).await;
    store
        .write(move |tx| {
            mail::sync_labels(
                tx,
                acc,
                &[label("INBOX", Some("inbox")), label("SPAM", Some("spam"))],
            )
        })
        .await
        .unwrap();
    let mut shop = message("m1", "t1", 1, "noreply@shop.it", &["INBOX"]);
    shop.is_automated = true;
    write(
        &store,
        acc,
        vec![
            shop,
            message("m2", "t2", 2, "truffa@evil.example", &["SPAM"]),
            message("m3", "t3", 3, "anna@polito.it", &["INBOX"]),
        ],
    )
    .await;
    let kind = |email: &'static str| {
        let store = store.clone();
        async move {
            let k = store
                .read(move |c| mail::sender_kind(c, email))
                .await
                .unwrap();
            (k.trusted, k.automated)
        }
    };
    assert_eq!(kind("noreply@shop.it").await, (true, true));
    assert_eq!(kind("anna@polito.it").await, (true, false));
    assert_eq!(kind("truffa@evil.example").await, (false, false));
    assert_eq!(kind("mai@visto.it").await, (false, false));

    let day = 86_400_000;
    store
        .write(move |tx| {
            mail::save_avatar(tx, "domain:shop.it", Some(("bimi", b"img")), 0)?;
            mail::save_avatar(tx, "email:anna@polito.it", None, 0)
        })
        .await
        .unwrap();
    let cached = |key: &'static str, now| {
        let store = store.clone();
        async move {
            store
                .read(move |c| mail::cached_avatar(c, key, now))
                .await
                .unwrap()
        }
    };
    assert_eq!(
        cached("domain:shop.it", day).await,
        Some(Some(b"img".to_vec()))
    );
    assert_eq!(cached("domain:shop.it", 8 * day).await, None);
    assert_eq!(cached("email:anna@polito.it", 8 * day).await, Some(None));
    store.write(mail::clear_avatars).await.unwrap();
    assert_eq!(cached("domain:shop.it", day).await, None);
}

type FolderState = Vec<(String, i64, i64)>;

async fn folder_state(store: &Store, account: i64) -> FolderState {
    store
        .read(move |c| {
            Ok(mail::list_folders(c)?
                .into_iter()
                .filter(|f| f.account_id == account)
                .map(|f| (f.remote_id, f.total, f.unread))
                .collect())
        })
        .await
        .unwrap()
}

#[tokio::test]
#[allow(clippy::too_many_lines, reason = "one story end to end")]
async fn actions_apply_at_once_and_undo_or_roll_back_exactly() {
    use flymail_store::ops::{self, Action, Payload};
    let (_dir, store) = open();
    let acc = account(&store).await;
    write(
        &store,
        acc,
        vec![
            message("a1", "t1", 1_000, "anna@x.it", &["INBOX", "UNREAD"]),
            message("a2", "t1", 2_000, "me@gmail.com", &["SENT"]),
            message("a3", "t1", 3_000, "anna@x.it", &["INBOX", "UNREAD"]),
            message("b1", "t2", 4_000, "luca@x.it", &["INBOX"]),
        ],
    )
    .await;
    // Counts as the server gives them.
    store
        .write(move |tx| {
            let mut inbox = label("INBOX", Some("inbox"));
            (inbox.total, inbox.unread) = (2, 1);
            let mut sent = label("SENT", Some("sent"));
            (sent.total, sent.unread) = (1, 1);
            mail::sync_labels(
                tx,
                acc,
                &[
                    inbox,
                    sent,
                    label("STARRED", Some("starred")),
                    label("Label_1", None),
                    label("TRASH", Some("trash")),
                ],
            )
        })
        .await
        .unwrap();
    let before = folder_state(&store, acc).await;
    let threads: Vec<i64> = store
        .read(move |c| {
            Ok(mail::list_threads(
                c,
                &ThreadQuery {
                    folders: vec![mail::folder_ids(c, acc)?["INBOX"]],
                    limit: 10,
                    ..ThreadQuery::default()
                },
            )?
            .iter()
            .map(|t| t.id)
            .collect())
        })
        .await
        .unwrap();
    assert_eq!(threads.len(), 2);

    for action in [
        Action::Archive,
        Action::Trash,
        Action::Read,
        Action::Star,
        Action::MoveTo("Label_1".into()),
        Action::AddLabel("Label_1".into()),
    ] {
        // Undone before the server knows: nothing is left to send.
        let (t, a) = (threads.clone(), action.clone());
        let done = store.write(move |tx| ops::act(tx, &t, &a)).await.unwrap();
        assert_eq!(done.len(), 1, "{action:?}");
        assert_ne!(folder_state(&store, acc).await, before, "{action:?}");
        store.write(move |tx| ops::undo(tx, &done)).await.unwrap();
        assert_eq!(folder_state(&store, acc).await, before, "{action:?}");
        assert!(
            store
                .write(move |tx| ops::take_next(tx, acc))
                .await
                .unwrap()
                .is_none()
        );

        // Refused by the server: back to how it was.
        let (t, a) = (threads.clone(), action.clone());
        store.write(move |tx| ops::act(tx, &t, &a)).await.unwrap();
        store
            .write(move |tx| {
                let op = ops::take_next(tx, acc)?.expect("queued");
                let Payload::SetLabels { changes } = &op.payload else {
                    panic!("labels");
                };
                ops::fail_labels(tx, op.id, acc, changes, "no")
            })
            .await
            .unwrap();
        assert_eq!(folder_state(&store, acc).await, before, "{action:?}");
    }

    // Undone after the server applied it: the opposite is queued.
    let t = threads.clone();
    let done = store
        .write(move |tx| ops::act(tx, &t, &Action::Archive))
        .await
        .unwrap();
    let reversed = store
        .write(move |tx| {
            let op = ops::take_next(tx, acc)?.expect("queued");
            ops::set_state(tx, op.id, "done", None)?;
            ops::undo(tx, &done)?;
            Ok(ops::take_next(tx, acc)?.expect("the opposite").payload)
        })
        .await
        .unwrap();
    let Payload::SetLabels { changes } = reversed else {
        panic!("labels");
    };
    assert_eq!(changes.len(), 3);
    assert!(changes.iter().all(|c| c.add == ["INBOX"]));
    assert_eq!(folder_state(&store, acc).await, before);

    // The sync keeps local changes on top until they are confirmed.
    let t = threads.clone();
    let pending = store
        .write(move |tx| {
            ops::act(tx, &t, &Action::Trash)?;
            ops::pending_changes(tx, acc)
        })
        .await
        .unwrap();
    let mut labels = vec!["INBOX".to_owned(), "UNREAD".to_owned()];
    for c in &pending["a1"] {
        c.apply(&mut labels);
    }
    assert_eq!(labels, ["UNREAD", "TRASH"]);
}

#[tokio::test]
async fn drafts_files_signatures_and_suggestions() {
    use flymail_store::compose::{self, DraftRow, File, SignatureRow, TemplateRow};
    use flymail_store::ops::{self, Payload};
    let (_dir, store) = open();
    let acc = account(&store).await;
    store
        .write(move |tx| {
            compose::put_blob(tx, "k1", b"dati")?;
            let mut d = DraftRow {
                account_id: acc,
                mode: "new".into(),
                to: vec![addr("mario@polito.it")],
                subject: "Prova".into(),
                body_html: "<p>x</p>".into(),
                attachments: vec![File {
                    key: "k1".into(),
                    attachment_id: None,
                    filename: "a.txt".into(),
                    mime: "text/plain".into(),
                    size: 4,
                }],
                ..DraftRow::default()
            };
            d.id = compose::insert_draft(tx, &d)?;
            let read = compose::get_draft(tx, d.id)?.expect("saved");
            assert_eq!(
                (read.to, read.attachments),
                (d.to.clone(), d.attachments.clone())
            );
            assert_eq!(read.state, "editing");

            // A message on its way cannot change; a cancelled one can again.
            compose::set_draft_state(tx, d.id, "queued", Some(1), None)?;
            let send = Payload::Send {
                draft: d.id,
                message_id: "x@y".into(),
                started: None,
            };
            ops::enqueue(tx, acc, &send, mail::now_ms() + 60_000)?;
            assert!(!compose::update_draft(tx, &d)?);
            assert!(ops::take_next(tx, acc)?.is_none(), "not due yet");
            assert_eq!(ops::sends_due(tx, 120_000)?.len(), 1);
            assert!(ops::cancel_send(tx, d.id)?);
            assert!(!ops::cancel_send(tx, d.id)?);
            compose::set_draft_state(tx, d.id, "editing", None, None)?;
            assert!(compose::update_draft(tx, &d)?);

            // Only the latest text of a draft is uploaded.
            ops::enqueue_draft_upload(tx, acc, d.id, 0)?;
            ops::enqueue_draft_upload(tx, acc, d.id, 0)?;
            assert!(ops::take_next(tx, acc)?.is_some());
            assert!(ops::take_next(tx, acc)?.is_none());

            let sig = compose::save_signature(
                tx,
                &SignatureRow {
                    id: 0,
                    name: "Lavoro".into(),
                    body_html: "<p>N</p>".into(),
                    above_quote: true,
                },
            )?;
            compose::set_account_signatures(tx, acc, Some(sig), None)?;
            let a = mail::get_account(tx, acc)?.expect("account");
            assert_eq!((a.signature_new, a.signature_reply), (Some(sig), None));
            compose::delete_signature(tx, sig)?;
            assert_eq!(
                mail::get_account(tx, acc)?.expect("account").signature_new,
                None
            );

            compose::save_template(
                tx,
                &TemplateRow {
                    id: 0,
                    name: "Richiesta".into(),
                    subject: "Ciao {{nome}}".into(),
                    body_html: String::new(),
                    attachments: vec![],
                    account_id: None,
                },
            )?;
            assert_eq!(compose::list_templates(tx)?[0].name, "Richiesta");

            mail::note_received_from(tx, &addr("marta@x.it"), 5)?;
            mail::note_received_from(tx, &addr("noreply@mar.it"), 5)?;
            mail::note_sent_to(tx, &[addr("mario@polito.it")], 1)?;
            let found = compose::suggest_addresses(tx, "mar", 5)?;
            let emails: Vec<_> = found.iter().map(|a| a.email.as_str()).collect();
            assert_eq!(emails, ["mario@polito.it", "marta@x.it"]);
            assert!(compose::suggest_addresses(tx, "%", 5)?.is_empty());

            // Files in use survive the cleaning, whatever their age.
            tx.execute("UPDATE blobs SET created_at = 0", [])?;
            compose::put_blob(tx, "k2", b"orfano recente")?;
            assert_eq!(compose::collect_blobs(tx)?, 0);
            compose::delete_draft(tx, d.id)?;
            assert_eq!(compose::collect_blobs(tx)?, 1);
            Ok(())
        })
        .await
        .unwrap();
}

async fn subjects(store: &Store, account: i64, folder: &'static str) -> Vec<String> {
    store
        .read(move |c| {
            Ok(mail::list_threads(
                c,
                &ThreadQuery {
                    folders: vec![mail::folder_ids(c, account)?[folder]],
                    limit: 50,
                    ..ThreadQuery::default()
                },
            )?
            .into_iter()
            .map(|t| t.subject)
            .collect())
        })
        .await
        .unwrap()
}

async fn thread_of(store: &Store, remote: &'static str) -> i64 {
    store
        .read(move |c| {
            Ok(c.query_row(
                "SELECT thread_id FROM messages WHERE remote_id = ?1",
                [remote],
                |r| r.get(0),
            )?)
        })
        .await
        .unwrap()
}

async fn with_trash(store: &Store, acc: i64) {
    store
        .write(move |tx| {
            mail::sync_labels(
                tx,
                acc,
                &[
                    label("INBOX", Some("inbox")),
                    label("SENT", Some("sent")),
                    label("DRAFT", Some("drafts")),
                    label("STARRED", Some("starred")),
                    label("Label_1", None),
                    label("TRASH", Some("trash")),
                ],
            )
        })
        .await
        .unwrap();
}

#[tokio::test]
async fn trashed_drafts_and_sent_messages_leave_their_folders() {
    use flymail_store::compose::{self, DraftRow};
    use flymail_store::ops::{self, Action, Payload};
    let (_dir, store) = open();
    let acc = account(&store).await;
    with_trash(&store, acc).await;
    let mut draft = message("d1", "t2", 2_000, "me@gmail.com", &["DRAFT"]);
    draft.is_draft = true;
    write(
        &store,
        acc,
        vec![
            message("s1", "t1", 1_000, "me@gmail.com", &["SENT", "Label_1"]),
            draft,
        ],
    )
    .await;
    // The draft is open in the editor too, with a change still to upload.
    let local = store
        .write(move |tx| {
            let id = compose::insert_draft(
                tx,
                &DraftRow {
                    account_id: acc,
                    mode: "new".into(),
                    ..DraftRow::default()
                },
            )?;
            compose::set_draft_remote(tx, id, Some("r1"), Some("d1"))?;
            ops::enqueue_draft_upload(tx, acc, id, 0)?;
            Ok(id)
        })
        .await
        .unwrap();
    let threads = vec![thread_of(&store, "s1").await, thread_of(&store, "d1").await];
    let ids = threads.clone();
    let done = store
        .write(move |tx| ops::act(tx, &ids, &Action::Trash))
        .await
        .unwrap();
    for folder in ["SENT", "DRAFT", "Label_1"] {
        assert!(subjects(&store, acc, folder).await.is_empty(), "{folder}");
    }
    assert_eq!(subjects(&store, acc, "TRASH").await.len(), 2);
    // The upload is gone, and the server is told which draft it is.
    assert!(
        !store
            .read(move |c| ops::draft_upload_pending(c, local))
            .await
            .unwrap()
    );
    let op = store
        .write(move |tx| ops::take_next(tx, acc))
        .await
        .unwrap()
        .unwrap();
    let Payload::SetLabels { changes } = op.payload else {
        panic!("labels");
    };
    let change = changes.iter().find(|c| c.id == "d1").unwrap();
    assert_eq!(change.draft.as_deref(), Some("r1"));
    store.write(move |tx| ops::undo(tx, &done)).await.unwrap();
    assert_eq!(subjects(&store, acc, "SENT").await.len(), 1);
    assert_eq!(subjects(&store, acc, "DRAFT").await.len(), 1);
    assert!(subjects(&store, acc, "TRASH").await.is_empty());
}

#[tokio::test]
async fn snoozed_conversations_leave_the_inbox_and_come_back_on_top() {
    use flymail_store::ops::{self, Action};
    use flymail_store::snooze;
    let (_dir, store) = open();
    let acc = account(&store).await;
    with_trash(&store, acc).await;
    write(
        &store,
        acc,
        vec![
            message("a", "t1", 1_000, "anna@x.it", &["INBOX", "Label_1"]),
            message("b", "t2", 2_000, "luca@x.it", &["INBOX"]),
        ],
    )
    .await;
    let a = thread_of(&store, "a").await;
    let later = mail::now_ms() + 60_000;
    store
        .write(move |tx| snooze::snooze(tx, &[a], later))
        .await
        .unwrap();
    assert_eq!(subjects(&store, acc, "INBOX").await, ["Oggetto t2"]);
    // Only the inbox lets it go.
    assert_eq!(subjects(&store, acc, "Label_1").await, ["Oggetto t1"]);
    let put_off = store.read(snooze::list).await.unwrap();
    assert_eq!(put_off[0].snoozed_until, Some(later));
    assert!(store.write(snooze::wake_due).await.unwrap().is_empty());

    // The moment comes: first of the list, above newer messages.
    let now = mail::now_ms() - 1;
    let woken = store
        .write(move |tx| {
            snooze::snooze(tx, &[a], now)?;
            snooze::wake_due(tx)
        })
        .await
        .unwrap();
    assert_eq!(woken, [a]);
    assert_eq!(
        subjects(&store, acc, "INBOX").await,
        ["Oggetto t1", "Oggetto t2"]
    );
    assert!(store.read(snooze::list).await.unwrap().is_empty());

    // The reminder makes it unread, so that it is not lost among the read ones.
    store
        .write(move |tx| ops::act(tx, &[a], &Action::Remind))
        .await
        .unwrap();
    let op = store
        .write(move |tx| ops::take_next(tx, acc))
        .await
        .unwrap()
        .unwrap();
    let ops::Payload::SetLabels { changes } = op.payload else {
        panic!("labels");
    };
    assert_eq!(changes[0].add, ["UNREAD"]);

    // A new message ends the wait; one's own reply does not.
    store
        .write(move |tx| snooze::snooze(tx, &[a], later))
        .await
        .unwrap();
    write(
        &store,
        acc,
        vec![message("a2", "t1", 3_000, "me@gmail.com", &["SENT"])],
    )
    .await;
    assert_eq!(subjects(&store, acc, "INBOX").await, ["Oggetto t2"]);
    write(
        &store,
        acc,
        vec![message(
            "a3",
            "t1",
            4_000,
            "anna@x.it",
            &["INBOX", "UNREAD"],
        )],
    )
    .await;
    assert_eq!(
        subjects(&store, acc, "INBOX").await,
        ["Oggetto t1", "Oggetto t2"]
    );

    // Archiving while it is put off ends the reminder too.
    store
        .write(move |tx| {
            snooze::snooze(tx, &[a], later)?;
            ops::act(tx, &[a], &Action::Archive)
        })
        .await
        .unwrap();
    assert!(store.read(snooze::list).await.unwrap().is_empty());
    assert_eq!(subjects(&store, acc, "INBOX").await, ["Oggetto t2"]);
}

#[tokio::test]
async fn an_account_without_mail_keeps_it_out_of_sight() {
    let (_dir, store) = open();
    let acc = account(&store).await;
    write(
        &store,
        acc,
        vec![message("m1", "t1", 100, "anna@x.it", &["INBOX"])],
    )
    .await;
    let (folders, services) = use_mail(&store, acc, false).await;
    assert_eq!(folders, 0);
    assert!(!services.mail && services.calendar && services.contacts);
    // Nothing was deleted.
    let (folders, services) = use_mail(&store, acc, true).await;
    assert!(folders > 0);
    assert_eq!(services, Services::default());
}

async fn use_mail(store: &Store, account: i64, mail: bool) -> (usize, Services) {
    let services = Services {
        mail,
        ..Services::default()
    };
    store
        .write(move |tx| {
            assert!(mail::set_services(tx, account, services)?);
            let saved = mail::get_account(tx, account)?.unwrap().services;
            Ok((mail::list_folders(tx)?.len(), saved))
        })
        .await
        .unwrap()
}

#[tokio::test]
async fn new_mail_is_what_came_after() {
    use flymail_store::notify;

    let (_dir, store) = open();
    let id = account(&store).await;
    let empty = store.read(notify::latest_received).await.unwrap();
    assert!(empty.is_empty());
    let mut list = message("4", "d", 40, "News@x.it", &["INBOX", "UNREAD"]);
    list.category = Category::Newsletters;
    let mut unnamed = message("5", "e", 50, "bot@x.it", &["INBOX", "UNREAD"]);
    unnamed.from.as_mut().unwrap().name = None;
    write(
        &store,
        id,
        vec![
            message("1", "a", 10, "anna@x.it", &["INBOX", "UNREAD"]),
            message("2", "b", 20, "bruno@x.it", &["INBOX"]),
            message("3", "c", 30, "ME@gmail.com", &["INBOX", "SENT", "UNREAD"]),
            list,
            unnamed,
            message("6", "f", 60, "carla@x.it", &["Label_1", "UNREAD"]),
            message("7", "g", 70, "spam@x.it", &["SPAM", "UNREAD"]),
        ],
    )
    .await;
    let latest = store.read(notify::latest_received).await.unwrap();
    assert_eq!(latest[&id], 50, "archived mail is not news");
    let after = |at| store.read(move |c| notify::new_messages(c, id, at, false));
    let all = after(0).await.unwrap();
    // Not what was read, written by the user or kept out of the inbox.
    let from: Vec<_> = all.iter().map(|m| m.from.as_str()).collect();
    assert_eq!(from, ["anna", "News", "bot@x.it"]);
    assert_eq!(all[1].category, Category::Newsletters);
    assert_eq!(after(10).await.unwrap().len(), 2);
    assert!(after(50).await.unwrap().is_empty());
    // "Tutto" also tells about what a filter kept out of the inbox, never about spam.
    let everywhere = store
        .read(move |c| notify::new_messages(c, id, 50, true))
        .await
        .unwrap();
    let from: Vec<_> = everywhere.iter().map(|m| m.from.as_str()).collect();
    assert_eq!(from, ["carla"]);
}

#[tokio::test]
async fn what_the_ai_has_to_look_at() {
    use flymail_store::found;

    let (_dir, store) = open();
    let id = account(&store).await;
    let mut list = message("4", "d", 40, "news@x.it", &["INBOX"]);
    list.category = Category::Newsletters;
    let mut invite = message("5", "e", 50, "prof@x.it", &["INBOX"]);
    invite.has_calendar_invite = true;
    write(
        &store,
        id,
        vec![
            message("1", "a", 10, "treni@x.it", &["INBOX", "UNREAD"]),
            message("2", "b", 20, "corriere@x.it", &["INBOX"]),
            message("3", "c", 30, "me@gmail.com", &["INBOX", "SENT"]),
            list,
            invite,
            message("6", "f", 60, "spam@x.it", &["SPAM"]),
        ],
    )
    .await;
    let waiting = |after| store.read(move |c| found::to_look_at(c, after, i64::MAX));
    // The newest first, read or not; not newsletters, invitations, spam and the user's own.
    let all = waiting(0).await.unwrap();
    assert_eq!(all.len(), 2);
    assert_eq!(waiting(10).await.unwrap(), all[..1]);
    // Once looked at, never again: also when there was nothing.
    let newest = all[0];
    let before = store.read(move |c| found::looked_at(c, newest)).await;
    assert_eq!(before.unwrap(), None);
    store
        .write(move |tx| found::save_events::<String>(tx, newest, &[], false))
        .await
        .unwrap();
    assert_eq!(waiting(0).await.unwrap(), all[1..]);
    let after = store.read(move |c| found::looked_at(c, newest)).await;
    assert!(after.unwrap().is_some());
}

#[tokio::test]
async fn all_the_mail_is_read_once() {
    use flymail_store::found;

    let (_dir, store) = open();
    let id = account(&store).await;
    store
        .write(move |tx| {
            let folders = [
                label("INBOX", Some("inbox")),
                label("SENT", Some("sent")),
                label("TRASH", Some("trash")),
                label("Archivio", None),
            ];
            mail::sync_labels(tx, id, &folders)
        })
        .await
        .unwrap();
    write(
        &store,
        id,
        vec![
            message("1", "a", 10, "enel@x.it", &["Archivio"]),
            message("2", "b", 20, "corriere@x.it", &["INBOX"]),
            message("3", "c", 30, "me@gmail.com", &["SENT"]),
            message("4", "d", 40, "vecchio@x.it", &["TRASH"]),
        ],
    )
    .await;
    let left = || store.read(move |c| found::unread_by_ai(c, &[id], 10));
    let all = left().await.unwrap();
    assert_eq!(all.len(), 2);
    let none = store.read(|c| found::unread_by_ai(c, &[], 10)).await;
    assert_eq!(none.unwrap().len(), 0);
    assert_eq!(store.read(found::progress).await.unwrap(), (2, 0));
    let first = all[0];
    store
        .write(move |tx| found::save_events::<String>(tx, first, &[], false))
        .await
        .unwrap();
    assert_eq!(left().await.unwrap(), all[1..]);
    assert_eq!(store.read(found::progress).await.unwrap(), (2, 1));
}

#[tokio::test]
async fn cards_are_searched_by_their_kind() {
    use flymail_store::{found, search::Search};
    use serde_json::json;

    let (_dir, store) = open();
    let id = account(&store).await;
    store
        .write(move |tx| {
            let folders = [label("INBOX", Some("inbox")), label("SPAM", Some("spam"))];
            mail::sync_labels(tx, id, &folders)
        })
        .await
        .unwrap();
    write(
        &store,
        id,
        vec![
            message("1", "a", 10, "enel@x.it", &["INBOX"]),
            message("2", "b", 20, "negozio@x.it", &["INBOX"]),
            message("3", "c", 30, "prof@x.it", &["INBOX"]),
            message("4", "d", 40, "truffa@x.it", &["SPAM"]),
        ],
    )
    .await;
    let card = |kind: &str, state: &str, was: Option<&str>| json!({ "what": { "kind": kind }, "state": state, "was": was });
    let cards = [
        // Two of a kind in a message are one conversation.
        vec![
            card("payment", "proposed", None),
            card("payment", "done", None),
        ],
        vec![
            card("payment", "added", Some("parcel")),
            card("task", "dismissed", None),
        ],
        vec![card("task", "proposed", None)],
        vec![card("payment", "proposed", None)],
    ];
    store
        .write(move |tx| {
            for (uid, all) in (1..).zip(&cards) {
                let message = tx.query_row(
                    "SELECT id FROM messages WHERE received_at = ?1",
                    [uid * 10],
                    |r| r.get(0),
                )?;
                found::save_events(tx, message, all, false)?;
            }
            Ok(())
        })
        .await
        .unwrap();

    let kinds = store.read(found::kinds).await.unwrap();
    let many = |kind| kinds.iter().filter(|(k, _)| k == kind).count();
    assert_eq!((many("payment"), many("task"), kinds.len()), (2, 1, 3));
    let of = |query: &'static str| {
        let store = store.clone();
        async move {
            let page = store.read(move |c| Search::parse(query, 0).run(c, None, 20));
            page.await.unwrap().threads.len()
        }
    };
    assert_eq!(of("card:pagamenti").await, 2);
    assert_eq!(of("card:task").await, 1);
    // A group is all of its kinds.
    assert_eq!(of("card:spese").await, 2);
    assert_eq!(of("card:daFare").await, 1);
    assert_eq!(of("card:biglietti").await, 0);
    assert_eq!(of("card:treno").await, 0);
    assert_eq!(of("card:pagamento da:enel").await, 1);
    let taught = store
        .read(|c| found::corrected::<serde_json::Value>(c, 5))
        .await
        .unwrap();
    assert_eq!(taught.len(), 1);
    assert_eq!(taught[0].2[0]["was"], "parcel");
}

#[tokio::test]
async fn the_index_can_be_written_again() {
    let (_dir, store) = open();
    let id = account(&store).await;
    let many = (0..5)
        .map(|n| message(&n.to_string(), &format!("t{n}"), n, "anna@x.it", &["INBOX"]))
        .collect();
    write(&store, id, many).await;
    let found = || {
        store.read(|c| {
            Ok(c.query_row(
                "SELECT COUNT(*) FROM messages_fts WHERE messages_fts MATCH 'oggetto'",
                [],
                |r| r.get::<_, i64>(0),
            )?)
        })
    };
    store
        .write(|tx| Ok(tx.execute("DELETE FROM messages_fts", [])?))
        .await
        .unwrap();
    assert_eq!(found().await.unwrap(), 0);
    let (mut after, mut done) = (0, 0);
    while let Some((last, n)) = store
        .write(move |tx| mail::reindex(tx, after, 2))
        .await
        .unwrap()
    {
        (after, done) = (last, done + n);
    }
    assert_eq!(done, 5);
    assert_eq!(found().await.unwrap(), 5);
}

#[tokio::test]
async fn settings_travel_and_the_rest_stays() {
    use flymail_core::Settings;
    use flymail_store::compose::{self, SignatureRow, TemplateRow};
    use flymail_store::portable::{self, Portable};
    use flymail_store::settings;

    let (_dir, from) = open();
    from.write(|tx| {
        let mut s = Settings::default();
        s.home.rows = 7;
        s.calendar.default_calendar = Some(9);
        s.notifications.muted = vec![3];
        s.agents.port = 50_000;
        settings::save(tx, s)?;
        compose::save_signature(
            tx,
            &SignatureRow {
                id: 0,
                name: "Lavoro".into(),
                body_html: "<p>Ciao<script>x</script></p>".into(),
                above_quote: true,
            },
        )?;
        compose::save_template(
            tx,
            &TemplateRow {
                id: 0,
                name: "Ricevimento".into(),
                subject: "Orario".into(),
                body_html: "<p>Quando?</p>".into(),
                attachments: vec![],
                account_id: None,
            },
        )?;
        tx.execute(
            "INSERT INTO category_rules (scope, value, category, created_at)
             VALUES ('domain', 'x.it', 'newsletters', 1)",
            [],
        )?;
        Ok(())
    })
    .await
    .unwrap();
    let file = from.read(portable::export).await.unwrap();
    let text = serde_json::to_string(&file).unwrap();
    for local in ["defaultCalendar", "muted", "50000"] {
        assert!(!text.contains(local), "{local}: {text}");
    }
    let file: Portable = serde_json::from_str(&text).unwrap();

    let (_dir, to) = open();
    to.write(|tx| {
        let mut s = Settings::default();
        s.agents.port = 40_000;
        s.home.rows = 12;
        s.inbox.per_section = 9;
        settings::save(tx, s)?;
        Ok(())
    })
    .await
    .unwrap();
    let clean = |html: &str| html.replace("<script>x</script>", "");
    let copy = file.clone();
    let first = to
        .write(move |tx| portable::import(tx, &copy, clean))
        .await
        .unwrap();
    assert_eq!((first.signatures, first.templates, first.rules), (1, 1, 1));
    // Twice is like once.
    let again = to
        .write(move |tx| portable::import(tx, &file, clean))
        .await
        .unwrap();
    assert_eq!(again, portable::Imported::default());
    let (s, signatures) = to
        .read(|c| Ok((settings::load(c)?, compose::list_signatures(c)?)))
        .await
        .unwrap();
    assert_eq!(s.home.rows, 7);
    assert_eq!(s.agents.port, 40_000, "each computer has its own agents");
    assert_eq!(s.inbox.per_section, 5, "as in the file: not changed there");
    assert_eq!(signatures[0].body_html, "<p>Ciao</p>");
}

async fn thread_id(store: &Store, remote: &'static str) -> i64 {
    store
        .read(move |c| {
            Ok(c.query_row(
                "SELECT id FROM threads WHERE remote_thread_id = ?1",
                [remote],
                |r| r.get(0),
            )?)
        })
        .await
        .unwrap()
}

/// `(subject, waiting for an answer, came back)` of what a folder lists.
async fn listed(store: &Store, account: i64, folder: &'static str) -> Vec<(String, bool, bool)> {
    store
        .read(move |c| {
            let folders = mail::folder_ids(c, account)?;
            mail::list_threads(
                c,
                &ThreadQuery {
                    folders: vec![folders[folder]],
                    limit: 50,
                    ..ThreadQuery::default()
                },
            )
        })
        .await
        .unwrap()
        .into_iter()
        .map(|t| (t.subject, t.waiting_reply, t.snooze_returned))
        .collect()
}

#[tokio::test]
async fn a_message_nobody_answers_comes_to_the_inbox() {
    use flymail_store::snooze;
    for provider in ["gmail", "imap"] {
        let (_dir, store) = open();
        let acc = account(&store).await;
        store
            .write(move |tx| {
                tx.execute("UPDATE accounts SET provider = ?1", [provider])?;
                Ok(())
            })
            .await
            .unwrap();
        let past = mail::now_ms() - 1;
        // The request comes before the message is among the sent ones.
        store
            .write(move |tx| snooze::follow_up(tx, acc, "m1@test", past))
            .await
            .unwrap();
        write(
            &store,
            acc,
            vec![
                message("m1", "t1", 1000, "me@gmail.com", &["SENT"]),
                message("m2", "t2", 2000, "anna@x.it", &["INBOX"]),
            ],
        )
        .await;
        assert_eq!(
            listed(&store, acc, "SENT").await,
            [("Oggetto t1".into(), true, false)]
        );
        assert_eq!(store.read(snooze::list).await.unwrap().len(), 1);

        // Putting it away does not mean that the answer does not matter.
        let t1 = thread_id(&store, "t1").await;
        store
            .write(move |tx| ops::act(tx, &[t1], &Action::Archive))
            .await
            .unwrap();
        let woken = store
            .write(|tx| {
                let woken = snooze::wake_due(tx)?;
                ops::act(tx, &woken, &Action::Remind)?;
                Ok(woken)
            })
            .await
            .unwrap();
        assert_eq!(woken, [t1], "{provider}");
        assert_eq!(
            listed(&store, acc, "INBOX").await,
            [
                ("Oggetto t1".into(), true, true),
                ("Oggetto t2".into(), false, false)
            ],
            "{provider}"
        );

        // Now it is dealt with.
        store
            .write(move |tx| ops::act(tx, &[t1], &Action::Archive))
            .await
            .unwrap();
        assert_eq!(listed(&store, acc, "INBOX").await.len(), 1, "{provider}");
        assert_eq!(
            listed(&store, acc, "SENT").await,
            [("Oggetto t1".into(), false, false)]
        );
    }
}

#[tokio::test]
async fn an_answer_ends_the_wait_but_an_automatic_one_does_not() {
    use flymail_store::snooze;
    let (_dir, store) = open();
    let acc = account(&store).await;
    write(
        &store,
        acc,
        vec![
            message("m1", "t1", 1000, "anna@x.it", &["INBOX"]),
            message("m2", "t1", 2000, "me@gmail.com", &["SENT"]),
        ],
    )
    .await;
    let later = mail::now_ms() + 3_600_000;
    store
        .write(move |tx| snooze::follow_up(tx, acc, "m2@test", later))
        .await
        .unwrap();
    // It stays in the inbox while it waits.
    assert_eq!(
        listed(&store, acc, "INBOX").await,
        [("Oggetto t1".into(), true, false)]
    );
    let mut away = message("m3", "t1", 3000, "anna@x.it", &["INBOX"]);
    away.is_automated = true;
    write(&store, acc, vec![away]).await;
    assert_eq!(store.read(snooze::list).await.unwrap().len(), 1);
    write(
        &store,
        acc,
        vec![message("m4", "t1", 4000, "anna@x.it", &["INBOX"])],
    )
    .await;
    assert!(store.read(snooze::list).await.unwrap().is_empty());

    // In the trash nothing is expected any more.
    let t1 = thread_id(&store, "t1").await;
    with_trash(&store, acc).await;
    store
        .write(move |tx| {
            snooze::follow_up(tx, acc, "m4@test", later)?;
            ops::act(tx, &[t1], &Action::Trash)
        })
        .await
        .unwrap();
    assert!(store.read(snooze::list).await.unwrap().is_empty());
}

#[tokio::test]
async fn a_change_of_category_can_be_taken_back_with_what_it_taught() {
    let (_dir, store) = open();
    let acc = account(&store).await;
    write(
        &store,
        acc,
        vec![
            message("m1", "t1", 1000, "shop@x.it", &["INBOX"]),
            message("m2", "t2", 2000, "shop@x.it", &["INBOX"]),
        ],
    )
    .await;
    let state = || async {
        store
            .read(|c| {
                let categories: Vec<String> = c
                    .prepare("SELECT category || ' ' || category_source FROM messages ORDER BY id")?
                    .query_map([], |r| r.get(0))?
                    .collect::<Result<_, _>>()?;
                let lessons: Vec<_> = lessons::list(c)?
                    .into_iter()
                    .map(|l| (l.subject, l.category))
                    .collect();
                let rules: Vec<_> = mail::list_category_rules(c)?
                    .into_iter()
                    .map(|r| (r.value, r.category))
                    .collect();
                Ok((categories, lessons, rules))
            })
            .await
            .unwrap()
    };
    let t1 = thread_id(&store, "t1").await;
    let mut seen = vec![state().await];
    let mut before = Vec::new();
    for (category, scope) in [
        (Category::Newsletters, "similar"),
        (Category::Notifications, "message"),
        (Category::Newsletters, "sender"),
        (Category::Communications, "sender"),
        (Category::People, "domain"),
    ] {
        let b = store
            .write(move |tx| {
                let b = mail::category_before(tx, t1, scope)?.unwrap();
                mail::set_thread_category(tx, t1, category, scope)?;
                Ok(b)
            })
            .await
            .unwrap();
        before.push(b);
        seen.push(state().await);
        assert_ne!(seen[seen.len() - 2], seen[seen.len() - 1], "{scope}");
    }
    for b in before.into_iter().rev() {
        seen.pop();
        store
            .write(move |tx| mail::restore_category(tx, &b))
            .await
            .unwrap();
        assert_eq!(&state().await, seen.last().unwrap());
    }
}

#[tokio::test]
async fn unread_threads_of_a_category() {
    let (_dir, store) = open();
    let acc = account(&store).await;
    let mut news = message("m3", "t3", 3000, "news@x.it", &["INBOX", "UNREAD"]);
    news.category = Category::Newsletters;
    write(
        &store,
        acc,
        vec![
            message("m1", "t1", 1000, "a@x.it", &["INBOX", "UNREAD"]),
            message("m2", "t2", 2000, "b@x.it", &["INBOX"]),
            news,
            message("m4", "t4", 4000, "c@x.it", &["Label_1", "UNREAD"]),
        ],
    )
    .await;
    let (t1, t3) = (thread_id(&store, "t1").await, thread_id(&store, "t3").await);
    let (all, newsletters) = store
        .read(move |c| {
            let inbox = [mail::folder_ids(c, acc)?["INBOX"]];
            Ok((
                mail::unread_threads(c, &inbox, None)?,
                mail::unread_threads(c, &inbox, Some(Category::Newsletters))?,
            ))
        })
        .await
        .unwrap();
    assert_eq!(BTreeSet::from_iter(all), BTreeSet::from([t1, t3]));
    assert_eq!(newsletters, [t3]);
}
