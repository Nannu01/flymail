//! The scenarios of `docs/SECURITY.md` §3.5 against real Dovecot and Postfix servers with old
//! and new TLS: `tests/docker/run.sh` starts them and runs these.
#![allow(clippy::unwrap_used, reason = "test setup")]

use std::sync::Arc;
use std::time::{Duration, Instant};

use flymail_core::mail::Address;
use flymail_core::server::{
    AuthMethod, CertCheck, LegacyTls, Protocol, Security, ServerConfig, TlsVersion,
};
use flymail_mail::imap::sync::{ImapSync, Setup};
use flymail_mail::imap::{Client, Target};
use flymail_mail::smtp;
use flymail_net::{ConnectError, Weakness, connect, probe};
use flymail_store::compose::{self as drafts, DraftRow};
use flymail_store::mail::{self as repo, NewAccount};
use flymail_store::ops::{self, Action, Payload};
use flymail_store::{DbKey, Store, servers};
use tokio::sync::Notify;

const DHE_1024: u16 = 9931;
const TLS_10: u16 = 9932;
const SELF_SIGNED: u16 = 9933;
const OTHER_KEY: u16 = 9934;
const SMTP_OLD: u16 = 4651;
const USER: &str = "prova@example.it";
const PASSWORD: &str = "prova";

fn server(port: u16, legacy: Option<LegacyTls>) -> ServerConfig {
    ServerConfig {
        host: "localhost".into(),
        port,
        security: Security::Implicit,
        username: USER.into(),
        auth: AuthMethod::Auto,
        legacy,
    }
}

fn legacy(min_version: TlsVersion, sec_level: u8) -> LegacyTls {
    LegacyTls {
        min_version,
        sec_level,
        ciphers: String::new(),
        // The test certificates are nobody's: what matters here is the rest.
        verify: CertCheck::Tofu,
    }
}

/// Signs in and reads a folder: more than a handshake.
async fn reads_mail(server: ServerConfig) -> flymail_core::server::TlsReport {
    let mut client = Client::connect(&Target { server, pin: None })
        .await
        .unwrap();
    client
        .login(USER, PASSWORD, AuthMethod::Auto)
        .await
        .unwrap();
    client.examine("INBOX").await.unwrap();
    client.uid_search("ALL").await.unwrap();
    let report = client.report().cloned().unwrap();
    client.logout().await;
    report
}

#[tokio::test]
#[ignore = "needs tests/docker/run.sh"]
async fn weak_dh_needs_the_legacy_mode() {
    let modern = server(DHE_1024, None);
    let error = connect(&modern, Protocol::Imap, None).await.unwrap_err();
    assert!(matches!(error, ConnectError::Handshake(_)), "{error}");
    let found = probe(&modern, Protocol::Imap).await.unwrap();
    assert_eq!(found.weakness, Some(Weakness::WeakKeyExchange));
    let suggested = found.suggested.unwrap();
    assert_eq!(
        (suggested.min_version, suggested.sec_level),
        (TlsVersion::Tls12, 1)
    );
    let report = reads_mail(server(DHE_1024, Some(suggested))).await;
    assert_eq!(report.protocol, "TLSv1.2");
    assert_eq!(report.cipher, "DHE-RSA-AES256-GCM-SHA384");
    assert_eq!(report.key_exchange.as_deref(), Some("DH 1024 bit"));
}

#[tokio::test]
#[ignore = "needs tests/docker/run.sh"]
async fn tls_10_works_only_in_legacy_mode() {
    // The accounts that do not ask for it are never downgraded.
    let error = connect(&server(TLS_10, None), Protocol::Imap, None)
        .await
        .unwrap_err();
    assert!(matches!(error, ConnectError::Handshake(_)), "{error}");
    let found = probe(&server(TLS_10, None), Protocol::Imap).await.unwrap();
    assert_eq!(found.weakness, Some(Weakness::OldVersion));
    let report = reads_mail(server(TLS_10, Some(legacy(TlsVersion::Tls10, 0)))).await;
    assert_eq!(report.protocol, "TLSv1");
}

#[tokio::test]
#[ignore = "needs tests/docker/run.sh"]
async fn a_changed_key_blocks_the_connection() {
    let strict = connect(&server(SELF_SIGNED, None), Protocol::Imap, None)
        .await
        .unwrap_err();
    assert!(matches!(strict, ConnectError::Certificate(_)), "{strict}");
    let trusting = |port| server(port, Some(legacy(TlsVersion::Tls12, 2)));
    let first = connect(&trusting(SELF_SIGNED), Protocol::Imap, None)
        .await
        .unwrap()
        .report
        .unwrap();
    assert!(!first.verified);
    let pin = first.spki_sha256.unwrap();
    connect(&trusting(SELF_SIGNED), Protocol::Imap, Some(&pin))
        .await
        .unwrap();
    // The same server with another certificate.
    match connect(&trusting(OTHER_KEY), Protocol::Imap, Some(&pin)).await {
        Err(ConnectError::KeyChanged { found }) => {
            assert_ne!(found.spki_sha256.as_deref(), Some(pin.as_str()));
        }
        other => panic!("the new key went through: {other:?}"),
    }
}

#[tokio::test]
#[ignore = "needs tests/docker/run.sh"]
async fn old_smtp_with_auth_login() {
    let target = |legacy| Target {
        server: server(SMTP_OLD, legacy),
        pin: None,
    };
    assert!(smtp::Client::connect(&target(None)).await.is_err());
    let mut client = smtp::Client::connect(&target(Some(legacy(TlsVersion::Tls10, 0))))
        .await
        .unwrap();
    assert_eq!(client.report().unwrap().protocol, "TLSv1");
    client
        .login(USER, PASSWORD, AuthMethod::Login)
        .await
        .unwrap();
    client.quit().await;
}

struct Mailbox {
    _dir: tempfile::TempDir,
    store: Store,
    sync: ImapSync,
    account: i64,
}

async fn mailbox() -> Mailbox {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("f.db"), &DbKey::from_bytes([1; 32])).unwrap();
    let imap = server(SELF_SIGNED, Some(legacy(TlsVersion::Tls12, 2)));
    let smtp = server(SMTP_OLD, Some(legacy(TlsVersion::Tls10, 0)));
    let (i, s) = (imap.clone(), smtp.clone());
    let account = store
        .write(move |tx| {
            let id = repo::insert_account(
                tx,
                &NewAccount {
                    provider: "imap".into(),
                    email: USER.into(),
                    display_name: "Prova".into(),
                    label: "Prova".into(),
                    color: "palette:blue".into(),
                },
            )?;
            servers::save(tx, id, Protocol::Imap, &i)?;
            servers::save(tx, id, Protocol::Smtp, &s)?;
            Ok(id)
        })
        .await
        .unwrap();
    let sync = ImapSync::new(Setup {
        store: store.clone(),
        account,
        account_email: USER.into(),
        imap,
        smtp,
        imap_password: PASSWORD.to_owned().into(),
        smtp_password: PASSWORD.to_owned().into(),
        events: Arc::new(|_| {}),
    });
    Mailbox {
        _dir: dir,
        store,
        sync,
        account,
    }
}

impl Mailbox {
    async fn threads(&self, folder: &'static str, subject: &str) -> Vec<i64> {
        let subject = subject.to_owned();
        self.store
            .read(move |c| {
                let mut stmt = c.prepare(
                    "SELECT t.id FROM thread_folders tf JOIN folders f ON f.id = tf.folder_id
                     JOIN threads t ON t.id = tf.thread_id
                     WHERE f.remote_id = ?1 AND t.subject = ?2",
                )?;
                Ok(stmt
                    .query_map([folder, &subject], |r| r.get(0))?
                    .collect::<Result<_, _>>()?)
            })
            .await
            .unwrap()
    }

    async fn act(&self, threads: Vec<i64>, action: Action) {
        self.store
            .write(move |tx| ops::act(tx, &threads, &action))
            .await
            .unwrap();
        self.sync.drain().await.unwrap();
        self.sync.run_once().await.unwrap();
    }
}

/// The whole life of a message with real servers: sent, arrived through `IDLE`, read, moved.
#[tokio::test]
#[ignore = "needs tests/docker/run.sh"]
async fn a_message_goes_all_the_way() {
    let m = mailbox().await;
    m.sync.run_once().await.unwrap();
    m.sync.backfill().await.unwrap();
    m.sync.run_once().await.unwrap();
    // The first connection remembered the key.
    let account = m.account;
    let pin = m
        .store
        .read(move |c| servers::pin(c, account, "localhost", SELF_SIGNED))
        .await
        .unwrap();
    assert!(pin.is_some());

    let subject = format!("Prova {}", repo::now_ms());
    let title = subject.clone();
    m.store
        .write(move |tx| {
            let draft = drafts::insert_draft(
                tx,
                &DraftRow {
                    account_id: account,
                    mode: "new".into(),
                    to: vec![Address {
                        name: Some("Io".into()),
                        email: USER.into(),
                    }],
                    subject: title,
                    body_html: "<p>Città e perché</p>".into(),
                    ..DraftRow::default()
                },
            )?;
            drafts::set_draft_state(tx, draft, "queued", None, None)?;
            ops::enqueue(
                tx,
                account,
                &Payload::Send {
                    draft,
                    message_id: flymail_mail::compose::message_id(USER),
                    started: None,
                },
                0,
            )
        })
        .await
        .unwrap();
    let waiting = {
        let sync = m.sync.clone();
        tokio::spawn(async move { sync.wait(Duration::from_secs(20), &Notify::new()).await })
    };
    tokio::time::sleep(Duration::from_millis(300)).await;
    let sent = Instant::now();
    m.sync.drain().await.unwrap();
    waiting.await.unwrap();
    m.sync.run_once().await.unwrap();
    assert!(
        sent.elapsed() < Duration::from_secs(10),
        "{:?}",
        sent.elapsed()
    );
    let inbox = m.threads("INBOX", &subject).await;
    assert_eq!(inbox.len(), 1);
    // Filing the copy is an operation of its own, queued by the delivery.
    m.sync.drain().await.unwrap();
    // The copy sent and the one received are the same message, in two folders.
    assert_eq!(m.threads("SENT", &subject).await, inbox);

    m.act(inbox.clone(), Action::Star).await;
    assert_eq!(m.threads("STARRED", &subject).await, inbox);
    m.act(inbox.clone(), Action::Archive).await;
    assert!(m.threads("INBOX", &subject).await.is_empty());
    assert_eq!(m.threads("ARCHIVE", &subject).await, inbox);
    m.act(inbox.clone(), Action::ToInbox).await;
    assert_eq!(m.threads("INBOX", &subject).await, inbox);
    m.act(inbox.clone(), Action::Trash).await;
    assert_eq!(m.threads("TRASH", &subject).await, inbox);

    // Another computer sees the same.
    let other = mailbox().await;
    other.sync.run_once().await.unwrap();
    other.sync.backfill().await.unwrap();
    assert_eq!(other.threads("TRASH", &subject).await.len(), 1);
    assert!(other.threads("INBOX", &subject).await.is_empty());
    let message: i64 = other
        .store
        .read(move |c| {
            Ok(c.query_row(
                "SELECT id FROM messages WHERE subject = ?1",
                [&subject],
                |r| r.get(0),
            )?)
        })
        .await
        .unwrap();
    let body = other
        .store
        .read(move |c| repo::get_body(c, message))
        .await
        .unwrap()
        .unwrap();
    assert!(body.html_safe.unwrap().contains("Città e perché"));
}
