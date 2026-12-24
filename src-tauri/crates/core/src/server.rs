//! How to reach a mail server: address, security, sign-in, and what a connection negotiated
//! (`docs/SECURITY.md` §3).

use serde::{Deserialize, Serialize};
use specta::Type;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Type)]
#[serde(rename_all = "lowercase")]
pub enum Protocol {
    Imap,
    Smtp,
}

impl Protocol {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Imap => "imap",
            Self::Smtp => "smtp",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "lowercase")]
pub enum Security {
    /// TLS from the first byte (993, 465).
    Implicit,
    /// Plain greeting, then TLS. Without it the connection fails: never in clear.
    Starttls,
    /// No encryption at all: accepted on this computer only (tests).
    Plain,
}

impl Security {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Implicit => "implicit",
            Self::Starttls => "starttls",
            Self::Plain => "plain",
        }
    }

    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "implicit" => Self::Implicit,
            "starttls" => Self::Starttls,
            "plain" => Self::Plain,
            _ => return None,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum AuthMethod {
    /// The best the server offers among PLAIN and LOGIN; CRAM-MD5 only if there is nothing else.
    #[default]
    Auto,
    Plain,
    Login,
    CramMd5,
}

impl AuthMethod {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Plain => "plain",
            Self::Login => "login",
            Self::CramMd5 => "cram_md5",
        }
    }

    #[must_use]
    pub fn parse(s: &str) -> Self {
        match s {
            "plain" => Self::Plain,
            "login" => Self::Login,
            "cram_md5" => Self::CramMd5,
            _ => Self::Auto,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum TlsVersion {
    Tls10,
    Tls11,
    Tls12,
    Tls13,
}

impl TlsVersion {
    /// As OpenSSL and rustls reports write it.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Tls10 => "TLSv1",
            Self::Tls11 => "TLSv1.1",
            Self::Tls12 => "TLSv1.2",
            Self::Tls13 => "TLSv1.3",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum CertCheck {
    /// Trusted chain and matching host name.
    Strict,
    /// Any certificate, remembered at first use; a different key blocks the connection.
    Tofu,
    None,
}

/// Options of the legacy compatibility mode, for one server of one account.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct LegacyTls {
    pub min_version: TlsVersion,
    /// OpenSSL security level: 2 is today's default, 1 allows 1024-bit keys, 0 anything.
    pub sec_level: u8,
    /// OpenSSL cipher list; empty for all those the level allows.
    pub ciphers: String,
    pub verify: CertCheck,
}

impl Default for LegacyTls {
    fn default() -> Self {
        Self {
            min_version: TlsVersion::Tls12,
            sec_level: 1,
            ciphers: String::new(),
            verify: CertCheck::Strict,
        }
    }
}

/// One server of an account. The password is in the keychain, never here.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ServerConfig {
    pub host: String,
    pub port: u16,
    pub security: Security,
    pub username: String,
    pub auth: AuthMethod,
    /// Present only in legacy compatibility mode: without it, the server never gets anything
    /// but modern TLS.
    pub legacy: Option<LegacyTls>,
}

/// What the last connection negotiated.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct TlsReport {
    /// `rustls` or `openssl`.
    pub backend: String,
    pub protocol: String,
    pub cipher: String,
    /// `X25519`, `P-256`, `DH 1024 bit`…
    pub key_exchange: Option<String>,
    pub certificates: Vec<CertInfo>,
    /// The chain and the name were checked against the system's trust store.
    pub verified: bool,
    /// Of the server's public key: what trust on first use remembers.
    pub spki_sha256: Option<String>,
    /// Milliseconds.
    #[specta(type = specta_typescript::Number)]
    pub at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CertInfo {
    pub subject: String,
    pub issuer: String,
    /// Milliseconds.
    #[specta(type = specta_typescript::Number)]
    pub not_after: i64,
    pub sha256: String,
}
