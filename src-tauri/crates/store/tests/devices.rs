//! Two or more devices that exchange their records.
#![allow(clippy::unwrap_used, reason = "test helpers panic on setup errors")]

use std::collections::BTreeSet;

use flymail_core::mail::{Address, Category, CategorySource, Services};
use flymail_core::server::{AuthMethod, Protocol, Security, ServerConfig};
use flymail_store::compose::{self, File, SignatureRow, TemplateRow};
use flymail_store::devices::{self, Applied};
use flymail_store::mail::{self, LabelRecord, MessageRecord, NewAccount};
use flymail_store::ops::Action;
use flymail_store::rusqlite::{Connection, Transaction};
use flymail_store::{DbKey, Store, lessons, servers, settings, snooze};

struct Device {
    _dir: tempfile::TempDir,
    store: Store,
    id: &'static str,
}

impl Device {
    fn new(id: &'static str) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let store =
            Store::open(&dir.path().join("flymail.db"), &DbKey::from_bytes([3; 32])).unwrap();
        Self {
            _dir: dir,
            store,
            id,
        }
    }

    async fn write<T: Send + 'static>(
        &self,
        f: impl FnOnce(&Transaction<'_>) -> Result<T, flymail_store::StoreError> + Send + 'static,
    ) -> T {
        self.store.write(f).await.unwrap()
    }

    async fn read<T: Send + 'static>(
        &self,
        f: impl FnOnce(&Connection) -> Result<T, flymail_store::StoreError> + Send + 'static,
    ) -> T {
        self.store.read(f).await.unwrap()
    }

    async fn collect(&self, joining: bool) -> bool {
        let id = self.id;
        self.write(move |tx| devices::collect(tx, id, joining))
            .await
    }

    /// Takes what `other` has, as a round of the sync does.
    async fn pull(&self, other: &Self) -> Applied {
        let (id, from) = (self.id, other.id);
        other
            .write(move |tx| devices::collect(tx, from, false))
            .await;
        let records = other.write(devices::export).await;
        for sha in self
            .write({
                let records = records.clone();
                move |tx| {
                    devices::collect(tx, id, false)?;
                    devices::merge(tx, &records)?;
                    devices::files(tx)
                }
            })
            .await
            .into_iter()
            .filter_map(|(sha, here)| (!here).then_some(sha))
        {
            let s = sha.clone();
            if let Some(data) = other.read(move |c| devices::file(c, &s)).await {
                assert!(
                    self.write(move |tx| devices::put_file(tx, &sha, &data))
                        .await
                );
            }
        }
        self.write(move |tx| {
            devices::collect(tx, id, false)?;
            devices::apply(tx, &|html| html.replace("<script>", ""))
        })
        .await
    }

    /// Nothing bounces: after a pull there is nothing new to tell.
    async fn quiet(&self) {
        assert!(
            !self.collect(false).await,
            "{} has something to say",
            self.id
        );
    }

    async fn account(&self, email: &'static str, label: &'static str) -> i64 {
        self.write(move |tx| {
            let id = mail::insert_account(
                tx,
                &NewAccount {
                    provider: "gmail".into(),
                    email: email.into(),
                    display_name: "Me".into(),
                    label: label.into(),
                    color: "palette:red".into(),
                },
            )?;
            let label = |id: &str, role: &str| LabelRecord {
                remote_id: id.into(),
                name: id.into(),
                role: Some(role.into()),
                color: None,
                hidden: false,
                total: 0,
                unread: 0,
            };
            mail::sync_labels(tx, id, &[label("INBOX", "inbox"), label("SENT", "sent")])?;
            Ok(id)
        })
        .await
    }

    /// A message in the inbox. Returns its thread.
    async fn message(&self, account: i64, id: &str, thread: &str, at: i64) -> i64 {
        let m = MessageRecord {
            remote_id: id.into(),
            remote_thread_id: thread.into(),
            message_id_hdr: Some(format!("{id}/x@test")),
            in_reply_to: None,
            references: vec![],
            subject: "Oggetto".into(),
            from: Some(Address {
                name: None,
                email: "anna@polito.it".into(),
            }),
            to: vec![],
            cc: vec![],
            bcc: vec![],
            reply_to: vec![],
            sent_at: Some(at),
            received_at: at,
            snippet: String::new(),
            size_bytes: None,
            is_read: false,
            is_starred: false,
            is_draft: false,
            has_calendar_invite: false,
            list_unsubscribe: None,
            one_click_unsubscribe: false,
            list_id: None,
            is_automated: false,
            category: Category::People,
            category_source: CategorySource::Heuristic,
            category_reason: None,
            labels: vec!["INBOX".into()],
            attachments: vec![],
        };
        self.write(move |tx| {
            let folders = mail::folder_ids(tx, account)?;
            let thread = mail::upsert_message(tx, account, &m, &folders)?.thread;
            mail::refresh_threads(tx, &BTreeSet::from([thread]))?;
            Ok(thread)
        })
        .await
    }

    async fn signatures(&self) -> Vec<(String, String)> {
        self.read(|c| {
            Ok(compose::list_signatures(c)?
                .into_iter()
                .map(|s| (s.name, s.body_html))
                .collect())
        })
        .await
    }

    async fn sign(&self, id: i64, name: &'static str, html: &'static str) -> i64 {
        self.write(move |tx| {
            compose::save_signature(
                tx,
                &SignatureRow {
                    id,
                    name: name.into(),
                    body_html: html.into(),
                    above_quote: false,
                },
            )
        })
        .await
    }

    async fn labels(&self) -> Vec<String> {
        self.read(|c| {
            Ok(mail::list_accounts(c)?
                .into_iter()
                .map(|a| a.label)
                .collect())
        })
        .await
    }
}

#[tokio::test]
async fn settings_travel_except_those_of_the_screen() {
    let (a, b) = (Device::new("a"), Device::new("b"));
    a.write(|tx| {
        let mut s = settings::load(tx)?;
        s.compose.undo_seconds = 30;
        s.appearance.ui_scale = 1.2;
        s.agents.port = 50_000;
        settings::save(tx, s)
    })
    .await;
    assert!(b.pull(&a).await.settings);
    b.quiet().await;
    let s = b.read(settings::load).await;
    assert_eq!(s.compose.undo_seconds, 30);
    assert!((s.appearance.ui_scale - 1.0).abs() < 1e-9);
    assert_eq!(s.agents.port, 47833);

    // Back to the default is a change like the others.
    b.write(|tx| {
        let mut s = settings::load(tx)?;
        s.compose.undo_seconds = 10;
        settings::save(tx, s)
    })
    .await;
    a.pull(&b).await;
    let s = a.read(settings::load).await;
    assert_eq!(s.compose.undo_seconds, 10);
    assert!((s.appearance.ui_scale - 1.2).abs() < 1e-9);
    a.quiet().await;
    assert!(!b.pull(&a).await.any());
}

#[tokio::test]
async fn signatures_change_and_disappear_everywhere() {
    let (a, b) = (Device::new("a"), Device::new("b"));
    // The same one on both, from before they met.
    a.sign(0, "Lavoro", "<p>Ciao</p>").await;
    let mine = b.sign(0, "Lavoro", "<p>Ciao</p>").await;
    b.sign(0, "Casa", "<p>B</p>").await;
    b.collect(true).await;
    b.pull(&a).await;
    a.pull(&b).await;
    assert_eq!(a.signatures().await.len(), 2);
    assert_eq!(b.signatures().await.len(), 2);

    b.sign(mine, "Lavoro", "<p>Nuovo</p><script>").await;
    a.pull(&b).await;
    assert!(
        a.signatures()
            .await
            .contains(&("Lavoro".into(), "<p>Nuovo</p>".into()))
    );
    // What was cleaned here is not a change to send back.
    a.quiet().await;

    b.write(move |tx| compose::delete_signature(tx, mine)).await;
    a.pull(&b).await;
    assert_eq!(a.signatures().await, [("Casa".into(), "<p>B</p>".into())]);
    a.quiet().await;
    // An old copy does not bring it back.
    b.pull(&a).await;
    assert_eq!(b.signatures().await.len(), 1);
}

#[tokio::test]
async fn who_joins_adopts_what_the_others_have() {
    let (a, b) = (Device::new("a"), Device::new("b"));
    for (d, seconds) in [(&a, 30), (&b, 60)] {
        d.write(move |tx| {
            let mut s = settings::load(tx)?;
            s.compose.undo_seconds = seconds;
            settings::save(tx, s)
        })
        .await;
    }
    a.collect(false).await;
    b.collect(true).await;
    a.pull(&b).await;
    b.pull(&a).await;
    for d in [&a, &b] {
        assert_eq!(d.read(settings::load).await.compose.undo_seconds, 30);
    }
}

#[tokio::test]
async fn templates_take_their_files_along() {
    let (a, b) = (Device::new("a"), Device::new("b"));
    a.account("me@gmail.com", "Io").await;
    let account = b.account("me@gmail.com", "Io").await;
    a.write(|tx| {
        compose::put_blob(tx, "k1", b"contenuto")?;
        compose::save_template(
            tx,
            &TemplateRow {
                id: 0,
                name: "Preventivo".into(),
                subject: "S".into(),
                body_html: "<p>T</p>".into(),
                attachments: vec![File {
                    key: "k1".into(),
                    attachment_id: None,
                    filename: "a.pdf".into(),
                    mime: "application/pdf".into(),
                    size: 9,
                }],
                account_id: Some(1),
            },
        )
    })
    .await;
    b.pull(&a).await;
    let t = b.read(compose::list_templates).await.remove(0);
    assert_eq!(
        (t.name.as_str(), t.account_id),
        ("Preventivo", Some(account))
    );
    let key = t.attachments[0].key.clone();
    let data = b.read(move |c| compose::get_blob(c, &key)).await;
    assert_eq!(data.as_deref(), Some(&b"contenuto"[..]));
    b.quiet().await;
    // A file that is not what it says is refused.
    assert!(!b.write(|tx| devices::put_file(tx, "00", b"altro")).await);
}

#[tokio::test]
async fn reminders_follow_the_message_not_the_local_numbers() {
    let (a, b) = (Device::new("a"), Device::new("b"));
    let on_a = a.account("me@gmail.com", "Io").await;
    b.account("altro@gmail.com", "Altro").await;
    let on_b = b.account("ME@gmail.com", "Io").await;
    let thread_a = a.message(on_a, "m1", "t1", 1000).await;
    let until = mail::now_ms() + 3_600_000;
    a.write(move |tx| snooze::snooze(tx, &[thread_a], until))
        .await;

    // The message is not here yet: the reminder waits for it, and nobody forgets it.
    b.pull(&a).await;
    b.quiet().await;
    a.pull(&b).await;
    assert_eq!(a.read(snooze::list).await.len(), 1);
    let thread_b = b.message(on_b, "m1", "t1", 1000).await;
    assert!(b.pull(&a).await.mail);
    let listed = b.read(snooze::list).await;
    assert_eq!(
        (listed[0].id, listed[0].snoozed_until),
        (thread_b, Some(until))
    );
    b.quiet().await;

    // Taken away there, it goes away here.
    b.write(move |tx| snooze::unsnooze(tx, &[thread_b])).await;
    a.pull(&b).await;
    assert!(a.read(snooze::list).await.is_empty());

    // Waiting for an answer is another thing, and one takes the place of the other.
    let kind = |d: &Vec<mail::ThreadRow>| {
        d.iter()
            .map(|t| (t.waiting_reply, t.snoozed_until))
            .collect::<Vec<_>>()
    };
    a.write(move |tx| snooze::follow_up(tx, on_a, "m1/x@test", until))
        .await;
    b.pull(&a).await;
    assert_eq!(kind(&b.read(snooze::list).await), [(true, Some(until))]);
    b.quiet().await;
    b.write(move |tx| snooze::snooze(tx, &[thread_b], until + 5))
        .await;
    a.pull(&b).await;
    assert_eq!(
        kind(&a.read(snooze::list).await),
        [(false, Some(until + 5))]
    );
    a.quiet().await;
}

#[tokio::test]
async fn removing_an_account_or_a_message_says_nothing_to_the_others() {
    let (a, b) = (Device::new("a"), Device::new("b"));
    let on_a = a.account("me@gmail.com", "Io").await;
    let on_b = b.account("me@gmail.com", "Io").await;
    let thread = a.message(on_a, "m1", "t1", 1000).await;
    b.message(on_b, "m1", "t1", 1000).await;
    let until = mail::now_ms() + 3_600_000;
    a.write(move |tx| snooze::snooze(tx, &[thread], until))
        .await;
    b.pull(&a).await;

    b.write(move |tx| mail::delete_account(tx, on_b)).await;
    b.collect(false).await;
    // Removed on purpose: it is not proposed again on this device.
    assert!(b.read(devices::elsewhere).await.is_empty());
    a.pull(&b).await;
    assert_eq!(a.labels().await, ["Io"]);
    assert_eq!(a.read(snooze::list).await.len(), 1);

    // Connected again, it finds everything as it was.
    a.write(move |tx| {
        mail::update_account_appearance(tx, on_a, "Personale", "palette:blue", "auto")
    })
    .await;
    let again = b.account("me@gmail.com", "Gmail").await;
    b.message(again, "m1", "t1", 1000).await;
    b.pull(&a).await;
    assert_eq!(b.labels().await, ["Personale"]);
    assert_eq!(b.read(snooze::list).await.len(), 1);
    a.pull(&b).await;
    assert_eq!(a.labels().await, ["Personale"]);
}

#[tokio::test]
async fn accounts_elsewhere_are_proposed_with_their_servers() {
    let (a, b) = (Device::new("a"), Device::new("b"));
    let server = |host: &str| ServerConfig {
        host: host.into(),
        port: 993,
        security: Security::Implicit,
        username: "me".into(),
        auth: AuthMethod::Auto,
        legacy: None,
    };
    let one = a.account("uno@x.it", "Uno").await;
    a.account("due@x.it", "Due").await;
    let (imap, smtp) = (server("imap.x.it"), server("smtp.x.it"));
    a.write(move |tx| {
        servers::save(tx, one, Protocol::Imap, &imap)?;
        servers::save(tx, one, Protocol::Smtp, &smtp)?;
        mail::set_services(
            tx,
            one,
            Services {
                mail: true,
                calendar: false,
                contacts: false,
            },
        )?;
        let two = mail::find_account(tx, "gmail", "due@x.it")?.unwrap();
        mail::order_accounts(tx, &[two, one])
    })
    .await;
    b.pull(&a).await;
    let found = b.read(devices::elsewhere).await;
    assert_eq!(found.len(), 2);
    let uno = found.iter().find(|e| e.email == "uno@x.it").unwrap();
    assert_eq!(uno.look.label, "Uno");
    assert!(!uno.look.services.calendar);
    assert_eq!(uno.servers.as_ref().unwrap().imap.host, "imap.x.it");

    // Connecting them in another order does not change the order the user chose.
    b.account("uno@x.it", "x").await;
    b.pull(&a).await;
    b.account("due@x.it", "y").await;
    b.pull(&a).await;
    assert_eq!(b.labels().await, ["Due", "Uno"]);
    a.pull(&b).await;
    assert_eq!(a.labels().await, ["Due", "Uno"]);
    b.quiet().await;

    // Another server written elsewhere never changes a connected account.
    let on_b = b
        .read(|c| mail::find_account(c, "gmail", "uno@x.it"))
        .await
        .unwrap();
    let (mine, other) = (server("imap.x.it"), server("evil.example"));
    b.write({
        let mine = mine.clone();
        move |tx| {
            servers::save(tx, on_b, Protocol::Imap, &mine)?;
            servers::save(tx, on_b, Protocol::Smtp, &mine)
        }
    })
    .await;
    b.collect(false).await;
    a.write(move |tx| servers::save(tx, one, Protocol::Imap, &other))
        .await;
    b.pull(&a).await;
    let now = b
        .read(move |c| servers::get(c, on_b, Protocol::Imap))
        .await
        .unwrap();
    assert_eq!(now.config, mine);
    b.quiet().await;
}

#[tokio::test]
async fn rules_silence_and_corrections() {
    let (a, b) = (Device::new("a"), Device::new("b"));
    let on_a = a.account("me@gmail.com", "Io").await;
    b.account("altro@gmail.com", "Altro").await;
    let on_b = b.account("me@gmail.com", "Io").await;
    let t1 = a.message(on_a, "m1", "t1", 1000).await;
    b.message(on_b, "m1", "t1", 1000).await;
    a.write(move |tx| {
        mail::set_thread_category(tx, t1, Category::Newsletters, "domain")?;
        mail::allow_remote_content(tx, "sender", "anna@polito.it")?;
        let mut s = settings::load(tx)?;
        s.notifications.muted = vec![on_a];
        settings::save(tx, s)
    })
    .await;
    b.pull(&a).await;
    b.quiet().await;
    assert_eq!(
        b.read(mail::list_category_rules).await[0].value,
        "polito.it"
    );
    assert!(
        b.read(|c| mail::remote_content_allowed(c, "anna@polito.it"))
            .await
    );
    assert_eq!(b.read(settings::load).await.notifications.muted, [on_b]);

    let id = b.read(mail::list_category_rules).await[0].id;
    b.write(move |tx| mail::delete_category_rule(tx, id)).await;
    a.pull(&b).await;
    assert!(a.read(mail::list_category_rules).await.is_empty());

    // Lessons, and what is spam.
    a.write(move |tx| {
        mail::set_thread_category(tx, t1, Category::People, "similar")?;
        lessons::note_action(tx, &[t1], &Action::Spam)
    })
    .await;
    b.pull(&a).await;
    b.quiet().await;
    let learned = b.read(lessons::list).await;
    assert_eq!(
        (learned[0].sender.as_str(), learned[0].subject.as_str()),
        ("anna@polito.it", "oggetto")
    );
    assert_eq!(learned[0].category, Category::People);
    assert!(b.read(lessons::list_spam).await[0].spam);
    let id = learned[0].id;
    b.write(move |tx| {
        lessons::forget(tx, id)?;
        lessons::forget_spam(tx, "anna@polito.it")
    })
    .await;
    a.pull(&b).await;
    assert!(a.read(lessons::list).await.is_empty());
    assert!(a.read(lessons::list_spam).await.is_empty());

    // By hand, for one conversation only.
    a.write(move |tx| mail::set_thread_category(tx, t1, Category::Communications, "message"))
        .await;
    b.pull(&a).await;
    let thread = b
        .read(|c| {
            Ok(c.query_row("SELECT category FROM threads", [], |r| {
                r.get::<_, String>(0)
            })?)
        })
        .await;
    assert_eq!(thread, "communications");
    b.quiet().await;
}

#[tokio::test]
async fn a_local_change_wins_over_what_it_replaces_whatever_the_clock_says() {
    let (a, b) = (Device::new("a"), Device::new("b"));
    a.sign(0, "Firma", "<p>1</p>").await;
    a.collect(false).await;
    let mut records = a.write(devices::export).await;
    for r in &mut records {
        // The other computer lives in the future.
        r.stamp += 10 * 24 * 3600 * 1000;
    }
    b.write(move |tx| {
        devices::merge(tx, &records)?;
        devices::apply(tx, &str::to_owned)
    })
    .await;
    let id = b.read(compose::list_signatures).await[0].id;
    b.sign(id, "Firma", "<p>2</p>").await;
    a.pull(&b).await;
    assert_eq!(a.signatures().await, [("Firma".into(), "<p>2</p>".into())]);
}

#[tokio::test]
async fn what_a_newer_version_shares_is_kept_for_the_others() {
    let a = Device::new("a");
    let odd = devices::Record {
        key: "future/thing".into(),
        value: Some(serde_json::json!({ "x": 1 })),
        stamp: 5,
        device: "z".into(),
    };
    let sent = odd.clone();
    a.write(move |tx| {
        devices::merge(tx, &[sent])?;
        devices::apply(tx, &str::to_owned)
    })
    .await;
    a.quiet().await;
    assert_eq!(a.write(devices::export).await, [odd]);
}
