//! Mail repository: thread aggregates, keyset pages, label changes, FTS, categories.
#![allow(clippy::unwrap_used, reason = "test helpers panic on setup errors")]

use std::collections::BTreeSet;

use flymail_core::mail::{Address, AttachmentKind, Category, CategorySource};
use flymail_store::mail::{
    self, AttachmentRecord, LabelRecord, MessageRecord, NewAccount, ThreadQuery,
};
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
