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
