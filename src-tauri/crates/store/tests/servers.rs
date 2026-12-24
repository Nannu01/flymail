//! Servers of the accounts: what is saved, and what is forgotten when they change.
#![allow(clippy::unwrap_used, reason = "test setup")]

use flymail_core::server::{
    AuthMethod, CertInfo, LegacyTls, Protocol, Security, ServerConfig, TlsReport,
};
use flymail_store::mail::{self as repo, NewAccount};
use flymail_store::{DbKey, Store, servers};

#[tokio::test]
async fn servers_reports_and_keys() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("f.db"), &DbKey::from_bytes([1; 32])).unwrap();
    let modern = ServerConfig {
        host: "imap.example.it".into(),
        port: 993,
        security: Security::Implicit,
        username: "io".into(),
        auth: AuthMethod::Auto,
        legacy: None,
    };
    let report = |spki: &str| TlsReport {
        backend: "openssl".into(),
        protocol: "TLSv1.2".into(),
        cipher: "DHE-RSA-AES256-GCM-SHA384".into(),
        key_exchange: Some("DH 1024 bit".into()),
        certificates: vec![CertInfo {
            subject: "CN=x".into(),
            issuer: "CN=y".into(),
            not_after: 5,
            sha256: "ab".into(),
        }],
        verified: false,
        spki_sha256: Some(spki.into()),
        at: 1,
    };
    let (one, two) = (report("one"), report("two"));
    let (first, second) = (one.clone(), modern.clone());
    let account = store
        .write(move |tx| {
            let id = repo::insert_account(
                tx,
                &NewAccount {
                    provider: "imap".into(),
                    email: "io@example.it".into(),
                    display_name: "Io".into(),
                    label: "Prova".into(),
                    color: "palette:blue".into(),
                },
            )?;
            servers::save(tx, id, Protocol::Imap, &second)?;
            servers::save_report(tx, id, Protocol::Imap, &first)?;
            servers::remember(tx, id, "imap.example.it", 993, &first)?;
            Ok(id)
        })
        .await
        .unwrap();
    let row = move |c: &rusqlite::Connection| {
        Ok((
            servers::get(c, account, Protocol::Imap)?.unwrap(),
            servers::pin(c, account, "imap.example.it", 993)?,
            repo::get_account(c, account)?.unwrap().legacy,
        ))
    };
    let (saved, pin, legacy) = store.read(row).await.unwrap();
    assert_eq!(saved.config, modern);
    assert_eq!(saved.report, Some(one));
    assert_eq!((pin.as_deref(), legacy), (Some("one"), false));

    // Legacy mode on the same server: the report stays, the account shows it.
    let old = ServerConfig {
        legacy: Some(LegacyTls::default()),
        ..modern
    };
    let same = old.clone();
    store
        .write(move |tx| {
            servers::save(tx, account, Protocol::Imap, &same)?;
            servers::remember(tx, account, "imap.example.it", 993, &two)
        })
        .await
        .unwrap();
    let (saved, pin, legacy) = store.read(row).await.unwrap();
    assert_eq!(saved.config, old);
    assert!(saved.report.is_some());
    assert_eq!((pin.as_deref(), legacy), (Some("two"), true));

    // Another server: what was known about the old one no longer applies.
    let moved = ServerConfig {
        host: "mail.example.it".into(),
        ..old
    };
    store
        .write(move |tx| servers::save(tx, account, Protocol::Imap, &moved))
        .await
        .unwrap();
    let (saved, ..) = store.read(row).await.unwrap();
    assert!(saved.report.is_none());
}
