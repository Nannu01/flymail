//! HTTP requests to addresses chosen by whoever wrote an email: remote images, sender logos
//! (`docs/SECURITY.md` §4). They must not reach the home router or a service on this computer,
//! and must say as little as possible about who asks.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use futures_util::StreamExt;
use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use reqwest::redirect::Policy;
use reqwest::{StatusCode, header};
use url::{Host, Url};

const MAX_REDIRECTS: usize = 10;

/// The same for everybody, and what every browser sends: many sites that serve pictures refuse
/// who does not look like one.
const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 \
    (KHTML, like Gecko) Chrome/140.0.0.0 Safari/537.36";

/// What came back from a request.
#[derive(Debug)]
pub enum Fetched {
    Ok {
        bytes: Vec<u8>,
        content_type: Option<String>,
        /// The address that answered, after redirects.
        url: Url,
    },
    /// The server answered that there is nothing here (4xx), or the answer is not usable.
    /// Asking again soon is pointless.
    Missing,
    /// No answer: network down, timeout, server error. Worth another try later.
    Failed,
}

/// The answer to a request that asks for something to be done.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Posted {
    Done,
    Refused,
    /// No answer, or the server has a problem: worth another try.
    Failed,
}

/// Client for untrusted addresses: public hosts only, no cookies, no referrer, a generic
/// user agent, some redirects, bounded size and time.
#[derive(Debug, Clone)]
pub struct Untrusted {
    http: reqwest::Client,
    /// Follows no redirect.
    direct: reqwest::Client,
    public_only: bool,
}

impl Untrusted {
    #[must_use]
    pub fn new() -> Self {
        Self::build(true)
    }

    /// Also reaches private and loopback addresses: **for tests** against a local server.
    #[must_use]
    pub fn reaching_private_addresses() -> Self {
        Self::build(false)
    }

    fn build(public_only: bool) -> Self {
        let build = |redirects| {
            let mut builder = crate::client_builder()
                .user_agent(USER_AGENT)
                .referer(false)
                .connect_timeout(Duration::from_secs(8))
                .timeout(Duration::from_secs(40))
                .redirect(redirects);
            if public_only {
                builder = builder.dns_resolver(Arc::new(PublicResolver));
            }
            builder
                .build()
                .expect("the HTTP client configuration is static and valid")
        };
        Self {
            http: build(Policy::custom(move |attempt| {
                if attempt.previous().len() > MAX_REDIRECTS
                    || (public_only && !is_allowed(attempt.url()))
                {
                    attempt.stop()
                } else {
                    attempt.follow()
                }
            })),
            direct: build(Policy::none()),
            public_only,
        }
    }

    /// Sends a form, already encoded, over HTTPS only. What it answers is not read. A redirect
    /// is a refusal: the page it leads to says nothing about the request (RFC 8058 forbids it).
    pub async fn post_form(&self, url: Url, body: &'static str) -> Posted {
        if self.public_only && (url.scheme() != "https" || !is_allowed(&url)) {
            return Posted::Refused;
        }
        let answer = self
            .direct
            .post(url)
            .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
            .body(body)
            .send()
            .await;
        match answer.map(|r| r.status()) {
            Ok(s) if s.is_success() => Posted::Done,
            Ok(s) if s.is_server_error() || s == StatusCode::TOO_MANY_REQUESTS => Posted::Failed,
            Ok(_) => Posted::Refused,
            Err(_) => Posted::Failed,
        }
    }

    /// Downloads `url`, giving up beyond `max` bytes.
    pub async fn get(&self, url: Url, accept: &'static str, max: usize) -> Fetched {
        if self.public_only && !is_allowed(&url) {
            return Fetched::Missing;
        }
        let Ok(response) = self
            .http
            .get(url)
            .header(header::ACCEPT, accept)
            .send()
            .await
        else {
            return Fetched::Failed;
        };
        let status = response.status();
        if status.is_server_error() || status == StatusCode::TOO_MANY_REQUESTS {
            return Fetched::Failed;
        }
        if !status.is_success() || response.content_length().is_some_and(|l| l > max as u64) {
            return Fetched::Missing;
        }
        let content_type = response
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .map(str::to_owned);
        let url = response.url().clone();
        let mut stream = response.bytes_stream();
        let mut bytes = Vec::new();
        while let Some(chunk) = stream.next().await {
            let Ok(chunk) = chunk else {
                return Fetched::Failed;
            };
            if bytes.len() + chunk.len() > max {
                return Fetched::Missing;
            }
            bytes.extend_from_slice(&chunk);
        }
        Fetched::Ok {
            bytes,
            content_type,
            url,
        }
    }
}

impl Default for Untrusted {
    fn default() -> Self {
        Self::new()
    }
}

/// Only http(s), and no literal private address (names are checked by the resolver).
fn is_allowed(url: &Url) -> bool {
    matches!(url.scheme(), "http" | "https")
        && match url.host() {
            Some(Host::Ipv4(ip)) => is_public(IpAddr::V4(ip)),
            Some(Host::Ipv6(ip)) => is_public(IpAddr::V6(ip)),
            Some(Host::Domain(d)) => d
                .rsplit_once('.')
                .is_some_and(|(_, last)| !matches!(last, "local" | "localhost")),
            None => false,
        }
}

/// Resolves names with the system resolver and drops every address that is not public, so a
/// domain that points at `192.168.1.1` leads nowhere. The check is on the very addresses the
/// connection uses: a second, different DNS answer cannot slip in between.
#[derive(Debug)]
struct PublicResolver;

impl Resolve for PublicResolver {
    fn resolve(&self, name: Name) -> Resolving {
        Box::pin(async move {
            let found: Vec<SocketAddr> = tokio::net::lookup_host((name.as_str(), 0))
                .await?
                .filter(|a| is_public(a.ip()))
                .collect();
            if found.is_empty() {
                return Err("no public address".into());
            }
            Ok(Box::new(found.into_iter()) as Addrs)
        })
    }
}

/// Whether an address belongs to the public Internet.
#[must_use]
pub fn is_public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_public_v4(v4),
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return is_public_v4(v4);
            }
            let s = v6.segments();
            // NAT64: the IPv4 address is in the last 32 bits.
            if s[..6] == [0x64, 0xff9b, 0, 0, 0, 0] {
                let v4 = (u32::from(s[6]) << 16) | u32::from(s[7]);
                return is_public_v4(Ipv4Addr::from(v4));
            }
            // Global unicast is 2000::/3, minus the documentation and 6to4 blocks.
            (s[0] & 0xe000) == 0x2000 && !(s[0] == 0x2001 && s[1] == 0x0db8) && s[0] != 0x2002
        }
    }
}

fn is_public_v4(ip: Ipv4Addr) -> bool {
    let [a, b, c, _] = ip.octets();
    !(ip.is_private()
        || ip.is_loopback()
        || ip.is_link_local()
        || ip.is_multicast()
        || ip.is_documentation()
        || a == 0
        || a >= 240
        || (a == 100 && (64..128).contains(&b))
        || (a == 192 && b == 0 && c == 0)
        || (a == 198 && (b == 18 || b == 19)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use wiremock::matchers::path;
    use wiremock::{Mock, MockServer, ResponseTemplate};

    #[test]
    fn private_addresses_are_recognized() {
        for ip in [
            "127.0.0.1",
            "10.1.2.3",
            "192.168.1.1",
            "172.16.0.9",
            "169.254.169.254",
            "100.100.0.1",
            "0.0.0.0",
            "::1",
            "fe80::1",
            "fd00::1",
            "::ffff:192.168.1.1",
            "64:ff9b::7f00:1",
        ] {
            assert!(!is_public(ip.parse().unwrap()), "{ip}");
        }
        for ip in ["8.8.8.8", "2606:4700::1111", "64:ff9b::808:808"] {
            assert!(is_public(ip.parse().unwrap()), "{ip}");
        }
    }

    #[test]
    fn local_names_and_literals_are_refused() {
        for url in [
            "http://127.0.0.1/x",
            "http://localhost/x",
            "http://[::1]/",
            "http://0x7f.1/",
            "http://router/",
            "http://nas.local/",
            "file:///etc/passwd",
            "ftp://example.com/",
        ] {
            assert!(!is_allowed(&Url::parse(url).unwrap()), "{url}");
        }
        assert!(is_allowed(
            &Url::parse("https://example.com/a.png").unwrap()
        ));
    }

    #[tokio::test]
    async fn a_name_that_resolves_to_this_computer_is_not_contacted() {
        let server = MockServer::start().await;
        Mock::given(path("/"))
            .respond_with(ResponseTemplate::new(200))
            .expect(0)
            .mount(&server)
            .await;
        let resolved = PublicResolver.resolve("localhost".parse().unwrap()).await;
        assert!(resolved.is_err());
        let url = Url::parse(&server.uri()).unwrap();
        assert!(matches!(
            Untrusted::new().get(url, "*/*", 10).await,
            Fetched::Missing
        ));
    }

    #[tokio::test]
    async fn a_form_is_sent_and_the_answer_understood() {
        let server = MockServer::start().await;
        for (p, status) in [("/ok", 202), ("/none", 404), ("/down", 503)] {
            Mock::given(path(p))
                .and(wiremock::matchers::method("POST"))
                .and(wiremock::matchers::body_string("a=b"))
                .respond_with(ResponseTemplate::new(status))
                .expect(1)
                .mount(&server)
                .await;
        }
        Mock::given(path("/moved"))
            .respond_with(ResponseTemplate::new(302).insert_header("Location", "/page"))
            .mount(&server)
            .await;
        Mock::given(path("/page"))
            .respond_with(ResponseTemplate::new(200))
            .expect(0)
            .mount(&server)
            .await;
        let client = Untrusted::reaching_private_addresses();
        for (p, expected) in [
            ("/ok", Posted::Done),
            ("/none", Posted::Refused),
            ("/moved", Posted::Refused),
            ("/down", Posted::Failed),
        ] {
            let url = Url::parse(&format!("{}{p}", server.uri())).unwrap();
            assert_eq!(client.post_form(url, "a=b").await, expected);
        }
        // Not in clear, nor to this computer.
        let url = Url::parse(&format!("{}/ok", server.uri())).unwrap();
        assert_eq!(
            Untrusted::new().post_form(url, "a=b").await,
            Posted::Refused
        );
    }

    #[tokio::test]
    async fn size_and_status_are_checked() {
        let server = MockServer::start().await;
        for (p, status, body) in [("/ok", 200, "ciao"), ("/none", 404, ""), ("/down", 503, "")] {
            Mock::given(path(p))
                .respond_with(ResponseTemplate::new(status).set_body_string(body))
                .mount(&server)
                .await;
        }
        let client = Untrusted::reaching_private_addresses();
        let get = |p: &str, max| {
            let url = Url::parse(&format!("{}{p}", server.uri())).unwrap();
            let client = client.clone();
            async move { client.get(url, "*/*", max).await }
        };
        assert!(matches!(get("/ok", 4).await, Fetched::Ok { bytes, .. } if bytes == b"ciao"));
        assert!(matches!(get("/ok", 3).await, Fetched::Missing));
        assert!(matches!(get("/none", 9).await, Fetched::Missing));
        assert!(matches!(get("/down", 9).await, Fetched::Failed));
    }
}
