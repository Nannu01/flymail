//! Handshakes with real servers, no credentials: `cargo test -p flymail-net -- --ignored`.
//! They need the network and depend on servers that change over time, so CI does not run them.
#![allow(clippy::unwrap_used, reason = "test setup")]

use flymail_core::server::{AuthMethod, CertCheck, Protocol, Security, ServerConfig};
use flymail_net::{ConnectError, Weakness, connect, probe};

fn server(host: &str, port: u16, security: Security) -> ServerConfig {
    ServerConfig {
        host: host.into(),
        port,
        security,
        username: String::new(),
        auth: AuthMethod::Auto,
        legacy: None,
    }
}

#[tokio::test]
#[ignore = "real servers"]
async fn modern_servers_use_rustls() {
    for (host, port, security, protocol) in [
        ("imap.mail.me.com", 993, Security::Implicit, Protocol::Imap),
        ("smtp.mail.me.com", 587, Security::Starttls, Protocol::Smtp),
        ("imap.tim.it", 143, Security::Starttls, Protocol::Imap),
        ("smtp.tim.it", 587, Security::Starttls, Protocol::Smtp),
        (
            "smtp.studenti.polito.it",
            465,
            Security::Implicit,
            Protocol::Smtp,
        ),
    ] {
        let c = connect(&server(host, port, security), protocol, None)
            .await
            .unwrap_or_else(|e| panic!("{host}: {e}"));
        let report = c.report.unwrap();
        eprintln!(
            "{host}: {} {} {:?} {}",
            report.protocol, report.cipher, report.key_exchange, report.certificates[0].subject
        );
        assert_eq!(report.backend, "rustls", "{host}");
        assert!(report.verified);
        assert!(report.certificates[0].not_after > 1_700_000_000_000);
    }
}

#[tokio::test]
#[ignore = "real servers"]
async fn a_weak_server_is_refused_and_explained() {
    let mut s = server("imap.studenti.polito.it", 993, Security::Implicit);
    let refused = connect(&s, Protocol::Imap, None).await.unwrap_err();
    assert!(matches!(refused, ConnectError::Handshake(_)), "{refused}");

    let result = probe(&s, Protocol::Imap).await.unwrap();
    eprintln!("{result:#?}");
    assert!(!result.modern);
    assert_eq!(result.weakness, Some(Weakness::WeakKeyExchange));
    let suggested = result.suggested.unwrap();
    assert_eq!(suggested.sec_level, 1);
    assert_eq!(suggested.verify, CertCheck::Strict);

    s.legacy = Some(suggested);
    let report = connect(&s, Protocol::Imap, None)
        .await
        .unwrap()
        .report
        .unwrap();
    assert_eq!(report.protocol, "TLSv1.2");
    assert_eq!(report.cipher, "DHE-RSA-AES256-GCM-SHA384");
    assert_eq!(report.key_exchange.as_deref(), Some("DH 1024 bit"));
    assert!(report.verified);
}
