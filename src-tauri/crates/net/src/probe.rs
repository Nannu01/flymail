//! Connection probe: what TLS a server is able to speak, from the safest settings down
//! (`docs/SECURITY.md` §3.3). It only shakes hands: no credentials are ever sent.

use flymail_core::server::{
    CertCheck, LegacyTls, Protocol, Security, ServerConfig, TlsReport, TlsVersion,
};
use serde::Serialize;
use specta::Type;

use crate::tls::{Backend, ConnectError, connect_with};

/// One combination tried.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Attempt {
    /// `None` for the modern settings every normal account uses.
    pub version: Option<TlsVersion>,
    pub sec_level: Option<u8>,
    pub ok: bool,
    pub error: Option<String>,
}

/// Why the modern settings do not work.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum Weakness {
    /// Diffie-Hellman with too small a key.
    WeakKeyExchange,
    /// TLS 1.0 or 1.1.
    OldVersion,
    /// Ciphers or key exchanges no longer in use.
    OldCiphers,
    /// Encryption is fine, the certificate is not trusted.
    Certificate,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ProbeResult {
    pub attempts: Vec<Attempt>,
    /// The modern settings work: nothing to change.
    pub modern: bool,
    pub weakness: Option<Weakness>,
    /// The safest legacy settings that work, when the modern ones do not.
    pub suggested: Option<LegacyTls>,
    /// What the working combination negotiated.
    pub report: Option<TlsReport>,
}

fn bits(report: &TlsReport) -> Option<u32> {
    report
        .key_exchange
        .as_deref()?
        .strip_prefix("DH ")?
        .split(' ')
        .next()?
        .parse()
        .ok()
}

/// Tries the combinations until one works. Errors that have nothing to do with TLS (no network,
/// wrong name) end it at once.
pub async fn probe(server: &ServerConfig, protocol: Protocol) -> Result<ProbeResult, ConnectError> {
    let mut result = ProbeResult {
        attempts: Vec::new(),
        modern: false,
        weakness: None,
        suggested: None,
        report: None,
    };
    if server.security == Security::Plain {
        return Ok(result);
    }
    let mut attempt = |version, sec_level, error: Option<String>| {
        result.attempts.push(Attempt {
            version,
            sec_level,
            ok: error.is_none(),
            error,
        });
    };
    let mut bad_certificate = false;
    match connect_with(server, protocol, Backend::Modern).await {
        Ok(c) => {
            attempt(None, None, None);
            result.modern = true;
            result.report = c.report;
            return Ok(result);
        }
        Err(e @ (ConnectError::Handshake(_) | ConnectError::Certificate(_))) => {
            bad_certificate |= matches!(e, ConnectError::Certificate(_));
            attempt(None, None, Some(e.to_string()));
        }
        Err(e) => return Err(e),
    }
    let mut found = None;
    'search: for version in [
        TlsVersion::Tls13,
        TlsVersion::Tls12,
        TlsVersion::Tls11,
        TlsVersion::Tls10,
    ] {
        for sec_level in [2, 1, 0] {
            let config = LegacyTls {
                min_version: version,
                sec_level,
                ciphers: String::new(),
                verify: CertCheck::None,
            };
            let backend = Backend::Legacy {
                config: &config,
                max: Some(version),
                pin: None,
            };
            match connect_with(server, protocol, backend).await {
                Ok(c) => {
                    attempt(Some(version), Some(sec_level), None);
                    result.report = c.report;
                    found = Some(config);
                    break 'search;
                }
                Err(e) => attempt(Some(version), Some(sec_level), Some(e.to_string())),
            }
        }
    }
    let Some(mut config) = found else {
        return Ok(result);
    };
    // The certificate comes last: legacy ciphers do not mean giving up on it.
    config.verify = CertCheck::Strict;
    let backend = Backend::Legacy {
        config: &config,
        max: None,
        pin: None,
    };
    match connect_with(server, protocol, backend).await {
        Ok(c) => result.report = c.report,
        Err(_) => config.verify = CertCheck::Tofu,
    }
    let weak_key = result.report.as_ref().and_then(bits).is_some();
    result.weakness = Some(if bad_certificate {
        Weakness::Certificate
    } else if config.min_version < TlsVersion::Tls12 {
        Weakness::OldVersion
    } else if weak_key {
        Weakness::WeakKeyExchange
    } else {
        Weakness::OldCiphers
    });
    result.suggested = Some(config);
    Ok(result)
}
