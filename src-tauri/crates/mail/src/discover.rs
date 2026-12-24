//! Mail servers from an address alone (`docs/ARCHITECTURE.md` §4.4): known providers, the
//! configuration the domain publishes, Mozilla's database, DNS, and finally the usual names.
//!
//! Only the domain leaves this computer, never the address. What is found is a proposal: the
//! user sees it before any password is sent.

use std::time::Duration;

use flymail_core::server::{AuthMethod, Protocol, Security, ServerConfig};
use flymail_net::ConnectError;
use hickory_resolver::TokioResolver;
use hickory_resolver::proto::rr::{RData, RecordType};
use serde::Serialize;
use specta::Type;

const PATIENCE: Duration = Duration::from_secs(6);
/// A configuration file is a few kilobytes: anything much larger is not one.
const MAX_FILE: usize = 256 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum Source {
    /// Servers this app knows.
    Known,
    /// Published by the domain, or in Mozilla's database.
    Published,
    Dns,
    /// The usual names, which answered.
    Guess,
    Nothing,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Discovered {
    pub source: Source,
    /// The mailbox is Google's: better the sign-in with Google.
    pub google: bool,
    /// The mailbox is Apple's: it wants an app-specific password.
    pub apple: bool,
    pub imap: Option<ServerConfig>,
    pub smtp: Option<ServerConfig>,
}

impl Discovered {
    fn found(source: Source, imap: Option<ServerConfig>, smtp: Option<ServerConfig>) -> Self {
        let of = |suffixes: &[&str]| {
            imap.as_ref()
                .is_some_and(|s| suffixes.iter().any(|x| is_under(&s.host, x)))
        };
        Self {
            google: of(&["gmail.com", "googlemail.com", "google.com"]),
            apple: of(&["mail.me.com", "icloud.com"]),
            source,
            imap,
            smtp,
        }
    }

    fn complete(&self) -> bool {
        self.imap.is_some() && self.smtp.is_some()
    }
}

fn is_under(host: &str, domain: &str) -> bool {
    host == domain
        || host
            .strip_suffix(domain)
            .is_some_and(|rest| rest.ends_with('.'))
}

fn server(host: &str, port: u16, security: Security, username: &str) -> ServerConfig {
    ServerConfig {
        host: host.trim_end_matches('.').to_ascii_lowercase(),
        port,
        security,
        username: username.to_owned(),
        auth: AuthMethod::Auto,
        legacy: None,
    }
}

fn valid_host(host: &str) -> bool {
    !host.is_empty()
        && host.len() <= 253
        && host.contains('.')
        && !host.starts_with(['.', '-'])
        && host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-'))
}

/// Splits an address, with the domain in lower case.
#[must_use]
pub fn split_address(address: &str) -> Option<(&str, String)> {
    let (local, domain) = address.trim().rsplit_once('@')?;
    let domain = domain.to_ascii_lowercase();
    (!local.is_empty() && !local.contains(char::is_whitespace) && valid_host(&domain))
        .then_some((local, domain))
}

fn apple(address: &str, local: &str) -> Discovered {
    Discovered::found(
        Source::Known,
        // Apple wants the name alone to read and the whole address to send.
        Some(server("imap.mail.me.com", 993, Security::Implicit, local)),
        Some(server("smtp.mail.me.com", 587, Security::Starttls, address)),
    )
}

/// Reads an autoconfig file (<https://wiki.mozilla.org/Thunderbird:Autoconfiguration>).
#[must_use]
pub fn parse_autoconfig(xml: &str, address: &str) -> Option<Discovered> {
    let (local, domain) = split_address(address)?;
    let doc = roxmltree::Document::parse(xml).ok()?;
    let read = |tag: &str, kind: &str| {
        let mut found: Vec<ServerConfig> = doc
            .descendants()
            .filter(|n| n.has_tag_name(tag) && n.attribute("type") == Some(kind))
            .filter_map(|n| {
                let get = |name: &str| {
                    n.children()
                        .find(|c| c.has_tag_name(name))
                        .and_then(|c| c.text())
                        .map(str::trim)
                };
                let fill = |s: &str| {
                    s.replace("%EMAILADDRESS%", address)
                        .replace("%EMAILLOCALPART%", local)
                        .replace("%EMAILDOMAIN%", &domain)
                };
                let host = fill(get("hostname")?);
                let security = match get("socketType")? {
                    "SSL" => Security::Implicit,
                    "STARTTLS" => Security::Starttls,
                    // In clear: never.
                    _ => return None,
                };
                let port = get("port")?.parse().ok()?;
                let username = fill(get("username").unwrap_or("%EMAILADDRESS%"));
                valid_host(&host).then(|| server(&host, port, security, &username))
            })
            .collect();
        // TLS from the first byte when there is a choice.
        found.sort_by_key(|s| s.security != Security::Implicit);
        found.into_iter().next()
    };
    let imap = read("incomingServer", "imap");
    let smtp = read("outgoingServer", "smtp");
    (imap.is_some() || smtp.is_some()).then(|| Discovered::found(Source::Published, imap, smtp))
}

async fn fetch(http: &reqwest::Client, url: String) -> Option<String> {
    let mut answer = http.get(&url).timeout(PATIENCE).send().await.ok()?;
    if !answer.status().is_success() || answer.url().scheme() != "https" {
        return None;
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = answer.chunk().await.ok()? {
        bytes.extend_from_slice(&chunk);
        if bytes.len() > MAX_FILE {
            return None;
        }
    }
    String::from_utf8(bytes).ok()
}

fn database(domain: &str) -> String {
    format!("https://autoconfig.thunderbird.net/v1.1/{domain}")
}

async fn published(http: &reqwest::Client, address: &str, domain: &str) -> Option<Discovered> {
    let read = |url| async move {
        fetch(http, url)
            .await
            .and_then(|xml| parse_autoconfig(&xml, address))
    };
    let (own, well_known, mozilla) = tokio::join!(
        read(format!("https://autoconfig.{domain}/mail/config-v1.1.xml")),
        read(format!(
            "https://{domain}/.well-known/autoconfig/mail/config-v1.1.xml"
        )),
        read(database(domain)),
    );
    own.or(well_known).or(mozilla)
}

struct Dns(Option<TokioResolver>);

impl Dns {
    fn new() -> Self {
        Self(
            TokioResolver::builder_tokio()
                .and_then(hickory_resolver::ResolverBuilder::build)
                .inspect_err(|e| tracing::debug!(error = %e, "no DNS configuration"))
                .ok(),
        )
    }

    async fn lookup(&self, name: String, kind: RecordType) -> Vec<RData> {
        let Some(resolver) = &self.0 else {
            return Vec::new();
        };
        match tokio::time::timeout(PATIENCE, resolver.lookup(name, kind)).await {
            Ok(Ok(found)) => found.answers().iter().map(|r| r.data.clone()).collect(),
            _ => Vec::new(),
        }
    }

    /// Mail exchangers, best first.
    async fn exchangers(&self, domain: &str) -> Vec<String> {
        let mut found: Vec<(u16, String)> = self
            .lookup(format!("{domain}."), RecordType::MX)
            .await
            .into_iter()
            .filter_map(|r| match r {
                RData::MX(mx) => Some((mx.preference, mx.exchange.to_ascii())),
                _ => None,
            })
            .collect();
        found.sort();
        found
            .into_iter()
            .map(|(_, h)| h.trim_end_matches('.').to_ascii_lowercase())
            .collect()
    }

    /// The server a domain announces for a service (RFC 6186).
    async fn service(&self, service: &str, domain: &str) -> Option<(String, u16)> {
        self.lookup(format!("{service}._tcp.{domain}."), RecordType::SRV)
            .await
            .into_iter()
            .filter_map(|r| match r {
                RData::SRV(s) => Some((s.priority, s.target.to_ascii(), s.port)),
                _ => None,
            })
            .min()
            .map(|(_, host, port)| (host.trim_end_matches('.').to_owned(), port))
            // "." means "not offered".
            .filter(|(host, _)| valid_host(host))
    }

    async fn announced(&self, address: &str, domain: &str) -> Discovered {
        let (imaps, imap, submissions, submission) = tokio::join!(
            self.service("_imaps", domain),
            self.service("_imap", domain),
            self.service("_submissions", domain),
            self.service("_submission", domain),
        );
        let pick = |tls: Option<(String, u16)>, plain: Option<(String, u16)>| {
            tls.map(|(h, p)| server(&h, p, Security::Implicit, address))
                .or_else(|| plain.map(|(h, p)| server(&h, p, Security::Starttls, address)))
        };
        Discovered::found(
            Source::Dns,
            pick(imaps, imap),
            pick(submissions, submission),
        )
    }
}

/// `mx1.mail.example.co.uk` → `mail.example.co.uk`, `example.co.uk`, `co.uk`: without a list of
/// public suffixes, the database is asked for each until it knows one.
fn parents(host: &str) -> Vec<String> {
    let parts: Vec<&str> = host.split('.').collect();
    (1..parts.len().saturating_sub(1))
        .map(|i| parts[i..].join("."))
        .collect()
}

/// The first candidate that answers, even if only to refuse modern TLS: the wizard deals with
/// that.
async fn answering(protocol: Protocol, candidates: Vec<ServerConfig>) -> Option<ServerConfig> {
    let tries = candidates.into_iter().map(|c| {
        tokio::spawn(async move {
            match tokio::time::timeout(PATIENCE, flymail_net::connect(&c, protocol, None)).await {
                Ok(Ok(_) | Err(ConnectError::Handshake(_) | ConnectError::Certificate(_))) => {
                    Some(c)
                }
                _ => None,
            }
        })
    });
    // All start together; the order of preference decides, not the fastest.
    for t in tries.collect::<Vec<_>>() {
        if let Ok(Some(found)) = t.await {
            return Some(found);
        }
    }
    None
}

async fn guess(address: &str, domain: &str) -> Discovered {
    let candidates = |names: [&str; 2], tls: u16, starttls: u16| {
        let mut out = Vec::new();
        for (port, security) in [(tls, Security::Implicit), (starttls, Security::Starttls)] {
            for name in names {
                out.push(server(&format!("{name}.{domain}"), port, security, address));
            }
        }
        out
    };
    let (imap, smtp) = tokio::join!(
        answering(Protocol::Imap, candidates(["imap", "mail"], 993, 143)),
        answering(Protocol::Smtp, candidates(["smtp", "mail"], 465, 587)),
    );
    Discovered::found(Source::Guess, imap, smtp)
}

/// Finds the servers of an address. `None` if it is not an address.
pub async fn discover(http: &reqwest::Client, address: &str) -> Option<Discovered> {
    let address = address.trim();
    let (local, domain) = split_address(address)?;
    if ["icloud.com", "me.com", "mac.com"].contains(&domain.as_str()) {
        return Some(apple(address, local));
    }
    let dns = Dns::new();
    let (published, exchangers) =
        tokio::join!(published(http, address, &domain), dns.exchangers(&domain));
    if let Some(found) = published.filter(Discovered::complete) {
        return Some(found);
    }
    // Who receives the domain's mail usually keeps it too.
    if let Some(mx) = exchangers.first() {
        if is_under(mx, "google.com") || is_under(mx, "googlemail.com") {
            return Some(Discovered {
                google: true,
                ..Discovered::found(Source::Dns, None, None)
            });
        }
        if is_under(mx, "icloud.com") {
            return Some(apple(address, local));
        }
        for parent in parents(mx) {
            let xml = fetch(http, database(&parent)).await;
            if let Some(found) = xml
                .and_then(|x| parse_autoconfig(&x, address))
                .filter(Discovered::complete)
            {
                return Some(found);
            }
        }
    }
    let announced = dns.announced(address, &domain).await;
    if announced.complete() {
        return Some(announced);
    }
    let guessed = guess(address, &domain).await;
    let source = if announced.imap.is_some() {
        Source::Dns
    } else if guessed.imap.is_some() || guessed.smtp.is_some() {
        Source::Guess
    } else {
        Source::Nothing
    };
    Some(Discovered::found(
        source,
        announced.imap.or(guessed.imap),
        announced.smtp.or(guessed.smtp),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIBERO: &str = r#"<?xml version="1.0"?>
<clientConfig version="1.1"><emailProvider id="libero.it">
  <domain>libero.it</domain>
  <incomingServer type="pop3"><hostname>popmail.libero.it</hostname><port>995</port>
    <socketType>SSL</socketType><username>%EMAILADDRESS%</username></incomingServer>
  <incomingServer type="imap"><hostname>imapmail.libero.it</hostname><port>143</port>
    <socketType>STARTTLS</socketType><username>%EMAILADDRESS%</username></incomingServer>
  <incomingServer type="imap"><hostname>imapmail.libero.it</hostname><port>993</port>
    <socketType>SSL</socketType><authentication>password-cleartext</authentication>
    <username>%EMAILADDRESS%</username></incomingServer>
  <outgoingServer type="smtp"><hostname>smtp.%EMAILDOMAIN%</hostname><port>465</port>
    <socketType>SSL</socketType><username>%EMAILLOCALPART%</username></outgoingServer>
</emailProvider></clientConfig>"#;

    #[test]
    fn reads_a_published_configuration() {
        let d = parse_autoconfig(LIBERO, "anna.rossi@Libero.it").unwrap();
        let imap = d.imap.unwrap();
        assert_eq!(
            (imap.host.as_str(), imap.port, imap.security),
            ("imapmail.libero.it", 993, Security::Implicit)
        );
        assert_eq!(imap.username, "anna.rossi@Libero.it");
        let smtp = d.smtp.unwrap();
        assert_eq!(smtp.host, "smtp.libero.it");
        assert_eq!(smtp.username, "anna.rossi");
        assert!(!d.google && !d.apple);
    }

    #[test]
    fn never_proposes_a_connection_in_clear() {
        let plain = LIBERO.replace("SSL", "plain").replace("STARTTLS", "plain");
        assert!(parse_autoconfig(&plain, "a@libero.it").is_none());
        let bad = LIBERO.replace("imapmail.libero.it", "evil host/");
        assert!(
            parse_autoconfig(&bad, "a@libero.it")
                .unwrap()
                .imap
                .is_none()
        );
    }

    #[tokio::test]
    async fn knows_icloud_without_asking_anyone() {
        let http = flymail_net::http_client();
        let d = discover(&http, "mario@icloud.com").await.unwrap();
        assert!(d.apple);
        assert_eq!(d.imap.unwrap().username, "mario");
        assert_eq!(d.smtp.unwrap().username, "mario@icloud.com");
        assert!(discover(&http, "senza chiocciola").await.is_none());
    }

    #[test]
    fn parents_stop_before_the_top() {
        assert_eq!(
            parents("mx1.mail.example.it"),
            ["mail.example.it", "example.it"]
        );
    }
}
