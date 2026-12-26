//! Connections to mail servers: TCP, STARTTLS, TLS (`docs/SECURITY.md` §3).
//!
//! The server's configuration alone decides between rustls and OpenSSL. A failure never falls
//! back from one to the other: the legacy mode is a choice of the user, for one account.

use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use flymail_core::server::{
    CertInfo, LegacyTls, Protocol, Security, ServerConfig, TlsReport, TlsVersion,
};
use flymail_tls_legacy::LegacyError;
use rustls::pki_types::{CertificateDer, ServerName};
use rustls::{ClientConfig, ClientConnection, ProtocolVersion};
#[cfg(not(target_os = "android"))]
use rustls_platform_verifier::ConfigVerifierExt;
use sha2::{Digest, Sha256};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
/// Longest line accepted before TLS starts.
const MAX_LINE: usize = 4096;

pub trait Stream: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> Stream for T {}

pub type BoxStream = Box<dyn Stream>;

#[derive(Debug, thiserror::Error)]
pub enum ConnectError {
    /// The name does not exist.
    #[error("server not found: {0}")]
    NotFound(String),
    #[error("connection failed: {0}")]
    Network(String),
    #[error("no answer in time")]
    Timeout,
    #[error("the server does not offer STARTTLS")]
    NoStartTls,
    /// No TLS version, cipher or key in common, or a server that does not speak TLS.
    #[error("TLS refused: {0}")]
    Handshake(String),
    #[error("certificate not trusted: {0}")]
    Certificate(String),
    /// Legacy mode with trust on first use: the key is not the one remembered.
    #[error("the server's key changed")]
    KeyChanged { found: Box<TlsReport> },
    #[error("a connection without encryption is allowed on this computer only")]
    Unencrypted,
}

impl ConnectError {
    /// Trying again later may work without changing anything.
    #[must_use]
    pub const fn is_transient(&self) -> bool {
        matches!(self, Self::NotFound(_) | Self::Network(_) | Self::Timeout)
    }
}

impl From<std::io::Error> for ConnectError {
    fn from(e: std::io::Error) -> Self {
        Self::Network(e.to_string())
    }
}

impl From<LegacyError> for ConnectError {
    fn from(e: LegacyError) -> Self {
        match e {
            LegacyError::Handshake(d) => Self::Handshake(d),
            LegacyError::Certificate(d) => Self::Certificate(d),
            LegacyError::PinChanged { found } => Self::KeyChanged { found },
        }
    }
}

/// An open connection, ready for the protocol.
pub struct Connection {
    pub stream: BoxStream,
    /// `None` without encryption (tests).
    pub report: Option<TlsReport>,
    /// The server's greeting went by before STARTTLS and will not come again.
    pub greeted: bool,
}

impl std::fmt::Debug for Connection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Connection")
            .field("report", &self.report)
            .field("greeted", &self.greeted)
            .finish_non_exhaustive()
    }
}

/// How to complete the handshake of one attempt.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Backend<'a> {
    Modern,
    Legacy {
        config: &'a LegacyTls,
        max: Option<TlsVersion>,
        pin: Option<&'a str>,
    },
}

/// Connects to a server as its configuration says. `pin` is the key remembered for it.
pub async fn connect(
    server: &ServerConfig,
    protocol: Protocol,
    pin: Option<&str>,
) -> Result<Connection, ConnectError> {
    let backend = match &server.legacy {
        None => Backend::Modern,
        Some(config) => Backend::Legacy {
            config,
            max: None,
            pin,
        },
    };
    connect_with(server, protocol, backend).await
}

pub(crate) async fn connect_with(
    server: &ServerConfig,
    protocol: Protocol,
    backend: Backend<'_>,
) -> Result<Connection, ConnectError> {
    let work = async {
        if server.security == Security::Plain && !is_loopback(&server.host) {
            return Err(ConnectError::Unencrypted);
        }
        let mut tcp = open_tcp(&server.host, server.port).await?;
        let greeted = match server.security {
            Security::Plain => {
                return Ok(Connection {
                    stream: Box::new(tcp) as BoxStream,
                    report: None,
                    greeted: false,
                });
            }
            Security::Implicit => false,
            Security::Starttls => {
                start_tls(&mut tcp, protocol).await?;
                true
            }
        };
        let (stream, report): (BoxStream, TlsReport) = match backend {
            Backend::Modern => modern(tcp, &server.host).await?,
            Backend::Legacy { config, max, pin } => {
                let (s, r) =
                    flymail_tls_legacy::connect(tcp, &server.host, config, max, pin).await?;
                (Box::new(s), r)
            }
        };
        Ok(Connection {
            stream,
            report: Some(report),
            greeted,
        })
    };
    tokio::time::timeout(CONNECT_TIMEOUT, work)
        .await
        .map_err(|_| ConnectError::Timeout)?
}

fn is_loopback(host: &str) -> bool {
    host == "localhost"
        || host
            .parse::<std::net::IpAddr>()
            .is_ok_and(|ip| ip.is_loopback())
}

/// Opens a TCP connection, telling a name that does not exist from a server that does not answer.
pub async fn open_tcp(host: &str, port: u16) -> Result<TcpStream, ConnectError> {
    let addresses: Vec<_> = tokio::net::lookup_host((host, port))
        .await
        .map_err(|e| ConnectError::NotFound(e.to_string()))?
        .collect();
    if addresses.is_empty() {
        return Err(ConnectError::NotFound(host.to_owned()));
    }
    let tcp = TcpStream::connect(addresses.as_slice()).await?;
    tcp.set_nodelay(true)?;
    Ok(tcp)
}

/// One line in clear, read byte by byte: what comes after the server's go-ahead belongs to TLS.
async fn line(tcp: &mut TcpStream) -> Result<String, ConnectError> {
    let mut out = Vec::new();
    loop {
        let byte = tcp.read_u8().await?;
        if byte == b'\n' {
            return Ok(String::from_utf8_lossy(&out).trim_end().to_owned());
        }
        out.push(byte);
        if out.len() > MAX_LINE {
            return Err(ConnectError::Network("line too long".into()));
        }
    }
}

/// Asks for TLS on a plain connection. If the server does not want to, the connection ends here:
/// nothing is ever sent in clear.
async fn start_tls(tcp: &mut TcpStream, protocol: Protocol) -> Result<(), ConnectError> {
    match protocol {
        Protocol::Imap => {
            let greeting = line(tcp).await?.to_ascii_uppercase();
            if !greeting.starts_with("* OK") {
                return Err(ConnectError::Network(format!("unexpected: {greeting}")));
            }
            tcp.write_all(b"a1 STARTTLS\r\n").await?;
            loop {
                let answer = line(tcp).await?.to_ascii_uppercase();
                if answer.starts_with("* ") {
                    continue;
                }
                return if answer.starts_with("A1 OK") {
                    Ok(())
                } else {
                    Err(ConnectError::NoStartTls)
                };
            }
        }
        Protocol::Smtp => {
            smtp_reply(tcp, "220").await?;
            tcp.write_all(b"EHLO [127.0.0.1]\r\n").await?;
            smtp_reply(tcp, "250").await?;
            tcp.write_all(b"STARTTLS\r\n").await?;
            smtp_reply(tcp, "220")
                .await
                .map_err(|_| ConnectError::NoStartTls)
        }
    }
}

async fn smtp_reply(tcp: &mut TcpStream, wanted: &str) -> Result<(), ConnectError> {
    loop {
        let l = line(tcp).await?;
        // `250-…` continues, `250 …` ends.
        if l.as_bytes().get(3) == Some(&b'-') {
            continue;
        }
        return if l.starts_with(wanted) {
            Ok(())
        } else {
            Err(ConnectError::Network(format!("unexpected: {l}")))
        };
    }
}

#[cfg(not(target_os = "android"))]
fn trusting() -> Result<ClientConfig, ConnectError> {
    ClientConfig::with_platform_verifier().map_err(|e| ConnectError::Handshake(e.to_string()))
}

#[cfg(target_os = "android")]
#[allow(clippy::unnecessary_wraps, reason = "elsewhere it may fail")]
#[allow(
    deprecated,
    reason = "the provider is installed by `ensure_crypto_provider`"
)]
fn trusting() -> Result<ClientConfig, ConnectError> {
    let mut roots = rustls::RootCertStore::empty();
    roots.add_parsable_certificates(webpki_root_certs::TLS_SERVER_ROOT_CERTS.iter().cloned());
    Ok(ClientConfig::builder()
        .with_root_certificates(roots)
        .with_no_client_auth())
}

async fn modern(tcp: TcpStream, host: &str) -> Result<(BoxStream, TlsReport), ConnectError> {
    crate::ensure_crypto_provider();
    let config = trusting()?;
    let name =
        ServerName::try_from(host.to_owned()).map_err(|e| ConnectError::NotFound(e.to_string()))?;
    let stream = TlsConnector::from(Arc::new(config))
        .connect(name, tcp)
        .await
        .map_err(|e| {
            let inner = e.get_ref().and_then(|r| r.downcast_ref::<rustls::Error>());
            match inner {
                Some(rustls::Error::InvalidCertificate(c)) => {
                    ConnectError::Certificate(format!("{c:?}"))
                }
                Some(other) => ConnectError::Handshake(other.to_string()),
                // Old servers often just hang up.
                None => ConnectError::Handshake(e.to_string()),
            }
        })?;
    let report = report(stream.get_ref().1);
    Ok((Box::new(stream), report))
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

fn certificate(der: &CertificateDer<'_>) -> Option<(CertInfo, String)> {
    let (_, cert) = x509_parser::parse_x509_certificate(der).ok()?;
    Some((
        CertInfo {
            subject: cert.subject().to_string(),
            issuer: cert.issuer().to_string(),
            not_after: cert.validity().not_after.timestamp() * 1000,
            sha256: hex(&Sha256::digest(der)),
        },
        hex(&Sha256::digest(cert.public_key().raw)),
    ))
}

fn report(conn: &ClientConnection) -> TlsReport {
    let parsed: Vec<_> = conn
        .peer_certificates()
        .unwrap_or_default()
        .iter()
        .filter_map(certificate)
        .collect();
    TlsReport {
        backend: "rustls".into(),
        protocol: match conn.protocol_version() {
            Some(ProtocolVersion::TLSv1_3) => "TLSv1.3".into(),
            Some(ProtocolVersion::TLSv1_2) => "TLSv1.2".into(),
            other => format!("{other:?}"),
        },
        cipher: conn
            .negotiated_cipher_suite()
            .map(|s| format!("{:?}", s.suite()))
            .unwrap_or_default(),
        key_exchange: conn.negotiated_key_exchange_group().map(|g| {
            match format!("{:?}", g.name()).as_str() {
                "secp256r1" => "P-256".to_owned(),
                "secp384r1" => "P-384".to_owned(),
                other => other.to_owned(),
            }
        }),
        spki_sha256: parsed.first().map(|(_, spki)| spki.clone()),
        certificates: parsed.into_iter().map(|(c, _)| c).collect(),
        verified: true,
        at: SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX)),
    }
}
