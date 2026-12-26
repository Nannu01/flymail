//! Legacy compatibility mode: OpenSSL with adjustable limits, for the accounts that ask for it
//! (`docs/SECURITY.md` §3). Every other connection uses rustls and never gets here.

use std::pin::Pin;
use std::time::{SystemTime, UNIX_EPOCH};

use flymail_core::server::{CertCheck, CertInfo, LegacyTls, TlsReport, TlsVersion};
use openssl::asn1::{Asn1Time, Asn1TimeRef};
use openssl::error::ErrorStack;
use openssl::pkey::{Id, PKeyRef, Public};
use openssl::sha::sha256;
use openssl::ssl::{SslConnector, SslMethod, SslOptions, SslRef, SslVerifyMode, SslVersion};
use openssl::x509::{X509, X509NameRef, X509Ref, X509VerifyResult};
use tokio::net::TcpStream;
pub use tokio_openssl::SslStream;

#[derive(Debug, thiserror::Error)]
pub enum LegacyError {
    #[error("TLS handshake: {0}")]
    Handshake(String),
    #[error("certificate not trusted: {0}")]
    Certificate(String),
    /// Trust on first use: the server's key is not the one remembered.
    #[error("the server's key changed")]
    PinChanged { found: Box<TlsReport> },
}

impl From<ErrorStack> for LegacyError {
    fn from(e: ErrorStack) -> Self {
        Self::Handshake(e.to_string())
    }
}

const fn version(v: TlsVersion) -> SslVersion {
    match v {
        TlsVersion::Tls10 => SslVersion::TLS1,
        TlsVersion::Tls11 => SslVersion::TLS1_1,
        TlsVersion::Tls12 => SslVersion::TLS1_2,
        TlsVersion::Tls13 => SslVersion::TLS1_3,
    }
}

/// Completes the TLS handshake on `tcp`. `max` limits the version (the probe tries them one by
/// one); `pin` is the key remembered for this server, checked only with [`CertCheck::Tofu`].
pub async fn connect(
    tcp: TcpStream,
    host: &str,
    config: &LegacyTls,
    max: Option<TlsVersion>,
    pin: Option<&str>,
) -> Result<(SslStream<TcpStream>, TlsReport), LegacyError> {
    let mut builder = SslConnector::builder(SslMethod::tls_client())?;
    let level = config.sec_level.min(2);
    builder.set_security_level(u32::from(level));
    builder.set_min_proto_version(Some(version(config.min_version)))?;
    builder.set_max_proto_version(max.map(version))?;
    let ciphers = config.ciphers.trim();
    let list = if ciphers.is_empty() {
        // Anonymous and unencrypted suites stay out at every level.
        "ALL:!aNULL:!eNULL:!PSK:!SRP"
    } else {
        ciphers
    };
    if list.contains("@SECLEVEL") {
        builder.set_cipher_list(list)?;
    } else {
        builder.set_cipher_list(&format!("{list}:@SECLEVEL={level}"))?;
    }
    if level == 0 {
        // Servers older than 2010 do not know secure renegotiation.
        builder.set_options(SslOptions::from_bits_retain(1 << 2));
    }
    let strict = config.verify == CertCheck::Strict;
    if strict {
        #[cfg(not(target_os = "android"))]
        let roots = rustls_native_certs::load_native_certs().certs;
        #[cfg(target_os = "android")]
        let roots = webpki_root_certs::TLS_SERVER_ROOT_CERTS;
        for cert in roots {
            if let Ok(cert) = X509::from_der(cert.as_ref()) {
                // Twice the same root is an error worth nothing.
                let _ = builder.cert_store_mut().add_cert(cert);
            }
        }
        builder.set_verify(SslVerifyMode::PEER);
    } else {
        builder.set_verify(SslVerifyMode::NONE);
    }
    let mut setup = builder.build().configure()?;
    setup.set_verify_hostname(strict);
    let mut stream = SslStream::new(setup.into_ssl(host)?, tcp)?;
    if let Err(e) = Pin::new(&mut stream).connect().await {
        let check = stream.ssl().verify_result();
        return Err(if strict && check != X509VerifyResult::OK {
            LegacyError::Certificate(check.error_string().to_owned())
        } else {
            LegacyError::Handshake(e.to_string())
        });
    }
    let report = report(stream.ssl(), strict);
    if config.verify == CertCheck::Tofu
        && let Some(pin) = pin
        && report.spki_sha256.as_deref() != Some(pin)
    {
        return Err(LegacyError::PinChanged {
            found: Box::new(report),
        });
    }
    Ok((stream, report))
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes
        .iter()
        .fold(String::with_capacity(bytes.len() * 2), |mut out, b| {
            let _ = write!(out, "{b:02x}");
            out
        })
}

fn millis(t: &Asn1TimeRef) -> i64 {
    Asn1Time::from_unix(0)
        .and_then(|epoch| epoch.diff(t))
        .map_or(0, |d| {
            (i64::from(d.days) * 86_400 + i64::from(d.secs)) * 1000
        })
}

fn name(n: &X509NameRef) -> String {
    let parts: Vec<String> = n
        .entries()
        .filter_map(|e| {
            let key = e.object().nid().short_name().ok()?;
            Some(format!("{key}={}", e.data().to_string().ok()?))
        })
        .collect();
    parts.join(", ")
}

fn certificate(cert: &X509Ref) -> Option<CertInfo> {
    Some(CertInfo {
        subject: name(cert.subject_name()),
        issuer: name(cert.issuer_name()),
        not_after: millis(cert.not_after()),
        sha256: hex(&sha256(&cert.to_der().ok()?)),
    })
}

fn key_exchange(key: &PKeyRef<Public>) -> String {
    let bits = key.bits();
    match key.id() {
        Id::DH | Id::DHX => format!("DH {bits} bit"),
        Id::EC => match bits {
            256 => "P-256".into(),
            384 => "P-384".into(),
            521 => "P-521".into(),
            _ => format!("ECDH {bits} bit"),
        },
        Id::X25519 => "X25519".into(),
        Id::X448 => "X448".into(),
        _ => format!("{bits} bit"),
    }
}

fn report(ssl: &SslRef, verified: bool) -> TlsReport {
    let leaf = ssl.peer_certificate();
    let mut certificates: Vec<CertInfo> = ssl
        .peer_cert_chain()
        .into_iter()
        .flatten()
        .filter_map(certificate)
        .collect();
    if certificates.is_empty() {
        certificates.extend(leaf.as_deref().and_then(certificate));
    }
    TlsReport {
        backend: "openssl".into(),
        protocol: ssl.version_str().to_owned(),
        cipher: ssl
            .current_cipher()
            .map(|c| c.name().to_owned())
            .unwrap_or_default(),
        key_exchange: ssl.peer_tmp_key().ok().map(|k| key_exchange(&k)),
        certificates,
        verified,
        spki_sha256: leaf
            .and_then(|c| c.public_key().ok())
            .and_then(|k| k.public_key_to_der().ok())
            .map(|der| hex(&sha256(&der))),
        at: SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX)),
    }
}
