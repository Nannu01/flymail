//! `WebDAV` as CalDAV (RFC 4791) and CardDAV (RFC 6352) use it: finding the user's collections,
//! what changed in them since last time, reading and writing single objects.

use std::collections::HashMap;
use std::time::Duration;

use reqwest::Method;
use reqwest::header::{CONTENT_TYPE, ETAG, HeaderMap, IF_MATCH, IF_NONE_MATCH, LOCATION};
use url::Url;
use zeroize::Zeroizing;

pub const DAV: &str = "DAV:";
pub const CALDAV: &str = "urn:ietf:params:xml:ns:caldav";
pub const CARDDAV: &str = "urn:ietf:params:xml:ns:carddav";
pub const APPLE: &str = "http://apple.com/ns/ical/";
pub const CALENDARSERVER: &str = "http://calendarserver.org/ns/";

const MAX_REDIRECTS: usize = 5;
/// Largest answer accepted: a multiget of objects with pictures.
const MAX_BODY: usize = 64 * 1024 * 1024;
/// Objects asked for at once.
const BATCH: usize = 40;

#[derive(Debug, thiserror::Error)]
pub enum DavError {
    #[error("user name or password refused")]
    Auth,
    #[error("not found")]
    NotFound,
    /// `If-Match` failed: the object changed on the server.
    #[error("changed on the server")]
    Changed,
    /// The sync token is no longer valid.
    #[error("the sync token expired")]
    Expired,
    #[error("the server answered {0}")]
    Refused(u16),
    #[error("network error: {0}")]
    Network(String),
    #[error("unexpected answer: {0}")]
    Decode(String),
    /// The address is not HTTPS, or a redirect leaves the server's domain.
    #[error("the address is not safe")]
    Unsafe,
}

impl DavError {
    #[must_use]
    pub fn is_transient(&self) -> bool {
        match self {
            Self::Network(_) => true,
            Self::Refused(s) => *s >= 500 || *s == 429,
            _ => false,
        }
    }
}

/// An XML element, owned: names with their namespace.
#[derive(Debug, Clone, Default)]
pub struct Element {
    pub ns: String,
    pub name: String,
    pub attributes: Vec<(String, String)>,
    pub text: String,
    pub children: Vec<Element>,
}

impl Element {
    fn from_node(node: roxmltree::Node<'_, '_>) -> Self {
        Self {
            ns: node.tag_name().namespace().unwrap_or_default().to_owned(),
            name: node.tag_name().name().to_owned(),
            attributes: node
                .attributes()
                .map(|a| (a.name().to_owned(), a.value().to_owned()))
                .collect(),
            text: node
                .children()
                .filter(roxmltree::Node::is_text)
                .filter_map(|n| n.text())
                .collect(),
            children: node
                .children()
                .filter(roxmltree::Node::is_element)
                .map(Self::from_node)
                .collect(),
        }
    }

    #[must_use]
    pub fn child(&self, ns: &str, name: &str) -> Option<&Self> {
        self.children.iter().find(|c| c.ns == ns && c.name == name)
    }

    /// True if an element with this name is anywhere inside.
    #[must_use]
    pub fn contains(&self, ns: &str, name: &str) -> bool {
        self.children
            .iter()
            .any(|c| (c.ns == ns && c.name == name) || c.contains(ns, name))
    }
}

/// One object or collection of a `207 Multi-Status`.
#[derive(Debug, Clone)]
pub struct Entry {
    pub href: Url,
    /// Of the object as a whole (deleted objects in a sync report).
    pub status: Option<u16>,
    /// The properties found (status 200).
    pub props: Element,
}

impl Entry {
    #[must_use]
    pub fn prop(&self, ns: &str, name: &str) -> Option<&Element> {
        self.props.child(ns, name)
    }

    #[must_use]
    pub fn text(&self, ns: &str, name: &str) -> Option<String> {
        self.prop(ns, name)
            .map(|p| p.text.trim().to_owned())
            .filter(|t| !t.is_empty())
    }

    /// The address inside a property (`current-user-principal`…).
    #[must_use]
    pub fn href_of(&self, ns: &str, name: &str) -> Option<Url> {
        let href = self.prop(ns, name)?.child(DAV, "href")?;
        self.href.join(href.text.trim()).ok()
    }
}

#[derive(Debug, Default)]
pub struct Multistatus {
    pub entries: Vec<Entry>,
    pub sync_token: Option<String>,
}

/// What changed in a collection.
#[derive(Debug, Default)]
pub struct Changes {
    pub changed: Vec<String>,
    pub deleted: Vec<String>,
    /// To ask only for what changes from now on, if the server can.
    pub sync_token: Option<String>,
}

#[derive(Clone)]
pub struct Dav {
    http: reqwest::Client,
    user: String,
    password: Zeroizing<String>,
}

impl std::fmt::Debug for Dav {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Dav").finish_non_exhaustive()
    }
}

fn status_of(e: &Element) -> Option<u16> {
    e.child(DAV, "status")?
        .text
        .split_whitespace()
        .nth(1)?
        .parse()
        .ok()
}

fn parse(xml: &str, base: &Url) -> Result<Multistatus, DavError> {
    let doc = roxmltree::Document::parse(xml).map_err(|e| DavError::Decode(e.to_string()))?;
    let root = Element::from_node(doc.root_element());
    if root.name != "multistatus" {
        return Err(DavError::Decode(format!("<{}>", root.name)));
    }
    let entries = root
        .children
        .iter()
        .filter(|c| c.ns == DAV && c.name == "response")
        .filter_map(|r| {
            let href = base.join(r.child(DAV, "href")?.text.trim()).ok()?;
            let props = r
                .children
                .iter()
                .filter(|c| c.name == "propstat" && status_of(c).is_none_or(|s| s == 200))
                .filter_map(|c| c.child(DAV, "prop"))
                .flat_map(|p| p.children.clone())
                .collect();
            Some(Entry {
                href,
                status: status_of(r),
                props: Element {
                    children: props,
                    ..Element::default()
                },
            })
        })
        .collect();
    Ok(Multistatus {
        entries,
        sync_token: root
            .child(DAV, "sync-token")
            .map(|t| t.text.trim().to_owned())
            .filter(|t| !t.is_empty()),
    })
}

fn is_loopback(url: &Url) -> bool {
    matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"))
}

/// `p42-caldav.icloud.com` and `caldav.icloud.com` belong together.
fn same_domain(a: &Url, b: &Url) -> bool {
    let tail = |u: &Url| {
        let host = u.host_str().unwrap_or_default().to_ascii_lowercase();
        let parts: Vec<&str> = host.rsplit('.').take(2).collect();
        parts.join(".")
    };
    a.host_str() == b.host_str() || tail(a) == tail(b)
}

/// The password only travels over HTTPS (plain HTTP is for tests on this computer).
fn check(url: &Url) -> Result<(), DavError> {
    if url.scheme() == "https" || (url.scheme() == "http" && is_loopback(url)) {
        Ok(())
    } else {
        Err(DavError::Unsafe)
    }
}

/// Text for an XML element or attribute.
#[must_use]
pub fn xml_escape(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_control() || matches!(c, '\n' | '\t'))
        .fold(String::with_capacity(s.len()), |mut out, c| {
            match c {
                '&' => out.push_str("&amp;"),
                '<' => out.push_str("&lt;"),
                '>' => out.push_str("&gt;"),
                '"' => out.push_str("&quot;"),
                c => out.push(c),
            }
            out
        })
}

/// The body of a `PROPFIND` for some properties, with the usual prefixes.
fn propfind_body(props: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="utf-8"?><d:propfind xmlns:d="{DAV}" xmlns:c="{CALDAV}" xmlns:r="{CARDDAV}" xmlns:a="{APPLE}" xmlns:s="{CALENDARSERVER}"><d:prop>{props}</d:prop></d:propfind>"#
    )
}

impl Dav {
    #[must_use]
    pub fn new(user: &str, password: Zeroizing<String>) -> Self {
        crate::ensure_crypto_provider();
        Self {
            // Redirects are followed by hand: reqwest would turn a PROPFIND into a GET.
            http: reqwest::Client::builder()
                .user_agent(concat!("Flymail/", env!("CARGO_PKG_VERSION")))
                .connect_timeout(Duration::from_secs(15))
                .timeout(Duration::from_secs(90))
                .redirect(reqwest::redirect::Policy::none())
                .build()
                .expect("the HTTP client configuration is static and valid"),
            user: user.to_owned(),
            password,
        }
    }

    async fn request(
        &self,
        method: &str,
        url: &Url,
        headers: HeaderMap,
        body: String,
    ) -> Result<(Url, HeaderMap, String), DavError> {
        let (at, headers, bytes) = self.exchange(method, url, headers, body).await?;
        Ok((at, headers, String::from_utf8_lossy(&bytes).into_owned()))
    }

    async fn exchange(
        &self,
        method: &str,
        url: &Url,
        headers: HeaderMap,
        body: String,
    ) -> Result<(Url, HeaderMap, Vec<u8>), DavError> {
        let method =
            Method::from_bytes(method.as_bytes()).map_err(|e| DavError::Decode(e.to_string()))?;
        let mut at = url.clone();
        for _ in 0..=MAX_REDIRECTS {
            check(&at)?;
            let mut answer = self
                .http
                .request(method.clone(), at.clone())
                .basic_auth(&self.user, Some(self.password.as_str()))
                .headers(headers.clone())
                .body(body.clone())
                .send()
                .await
                .map_err(|e| DavError::Network(e.without_url().to_string()))?;
            let status = answer.status();
            if status.is_redirection()
                && let Some(to) = answer.headers().get(LOCATION)
            {
                let next = to
                    .to_str()
                    .ok()
                    .and_then(|l| at.join(l).ok())
                    .ok_or_else(|| DavError::Decode("redirect".into()))?;
                if !same_domain(url, &next) {
                    return Err(DavError::Unsafe);
                }
                at = next;
                continue;
            }
            let headers = answer.headers().clone();
            let mut bytes = Vec::new();
            while let Some(chunk) = answer
                .chunk()
                .await
                .map_err(|e| DavError::Network(e.without_url().to_string()))?
            {
                bytes.extend_from_slice(&chunk);
                if bytes.len() > MAX_BODY {
                    return Err(DavError::Decode("answer too large".into()));
                }
            }
            return match status.as_u16() {
                200..=299 => Ok((at, headers, bytes)),
                401 => Err(DavError::Auth),
                404 | 410 => Err(DavError::NotFound),
                412 => Err(DavError::Changed),
                403 | 409 if String::from_utf8_lossy(&bytes).contains("valid-sync-token") => {
                    Err(DavError::Expired)
                }
                s => Err(DavError::Refused(s)),
            };
        }
        Err(DavError::Decode("too many redirects".into()))
    }

    async fn multistatus(
        &self,
        method: &str,
        url: &Url,
        depth: &'static str,
        body: String,
    ) -> Result<Multistatus, DavError> {
        let mut headers = HeaderMap::new();
        headers.insert("Depth", depth.parse().expect("a static header value"));
        headers.insert(
            CONTENT_TYPE,
            "application/xml; charset=utf-8".parse().expect("static"),
        );
        let (at, _, text) = self.request(method, url, headers, body).await?;
        parse(&text, &at)
    }

    /// Properties of a resource (`depth` 0) or also of what it contains (1).
    pub async fn propfind(
        &self,
        url: &Url,
        depth: &'static str,
        props: &str,
    ) -> Result<Vec<Entry>, DavError> {
        Ok(self
            .multistatus("PROPFIND", url, depth, propfind_body(props))
            .await?
            .entries)
    }

    /// From any address of a server to the user's `calendar-home-set` or `addressbook-home-set`.
    pub async fn home(&self, start: &Url, ns: &str) -> Result<Url, DavError> {
        let (service, set) = if ns == CALDAV {
            ("caldav", "calendar-home-set")
        } else {
            ("carddav", "addressbook-home-set")
        };
        let prefix = if ns == CALDAV { "c" } else { "r" };
        let props = format!("<d:current-user-principal/><{prefix}:{set}/>");
        let mut tries = vec![start.clone()];
        if let Ok(known) = start.join(&format!("/.well-known/{service}")) {
            tries.push(known);
        }
        let mut problem = DavError::NotFound;
        for url in tries {
            let mut at = url;
            // The address given, then its principal.
            for _ in 0..3 {
                let entries = match self.propfind(&at, "0", &props).await {
                    Ok(e) => e,
                    Err(e @ (DavError::Auth | DavError::Network(_))) => return Err(e),
                    Err(e) => {
                        problem = e;
                        break;
                    }
                };
                let Some(entry) = entries.first() else { break };
                if let Some(home) = entry.href_of(ns, set) {
                    return if same_domain(start, &home) {
                        Ok(home)
                    } else {
                        Err(DavError::Unsafe)
                    };
                }
                match entry.href_of(DAV, "current-user-principal") {
                    Some(p) if p != at && same_domain(start, &p) => at = p,
                    _ => break,
                }
            }
        }
        Err(problem)
    }

    /// Whether the server itself invites the guests of an event (RFC 6638).
    pub async fn schedules(&self, url: &Url) -> bool {
        self.request("OPTIONS", url, HeaderMap::new(), String::new())
            .await
            .is_ok_and(|(_, headers, _)| {
                headers
                    .get_all("DAV")
                    .iter()
                    .filter_map(|v| v.to_str().ok())
                    .any(|v| v.contains("calendar-auto-schedule"))
            })
    }

    /// What changed in a collection. `known` holds the etag of every object already here.
    pub async fn changes(
        &self,
        collection: &Url,
        token: Option<&str>,
        known: &HashMap<String, String>,
    ) -> Result<Changes, DavError> {
        if let Some(token) = token {
            match self.report_changes(collection, token, known).await {
                Err(DavError::Expired | DavError::Refused(400..=499)) => {}
                other => return other,
            }
        }
        // Everything there is, compared with what is here.
        let entries = self
            .multistatus(
                "PROPFIND",
                collection,
                "1",
                propfind_body("<d:getetag/><d:resourcetype/><d:sync-token/>"),
            )
            .await?
            .entries;
        let mut out = Changes::default();
        let mut present = std::collections::HashSet::new();
        for e in &entries {
            if e.prop(DAV, "resourcetype")
                .is_some_and(|t| t.contains(DAV, "collection"))
            {
                if let Some(t) = e.text(DAV, "sync-token") {
                    out.sync_token = Some(t);
                }
                continue;
            }
            let href = e.href.to_string();
            if known.get(&href) != e.text(DAV, "getetag").as_ref() {
                out.changed.push(href.clone());
            }
            present.insert(href);
        }
        out.deleted = known
            .keys()
            .filter(|h| !present.contains(*h))
            .cloned()
            .collect();
        Ok(out)
    }

    async fn report_changes(
        &self,
        collection: &Url,
        token: &str,
        known: &HashMap<String, String>,
    ) -> Result<Changes, DavError> {
        let mut out = Changes {
            sync_token: Some(token.to_owned()),
            ..Changes::default()
        };
        // A long answer comes in pieces, each with its own token.
        for _ in 0..200 {
            let current = out.sync_token.clone().unwrap_or_default();
            let body = format!(
                r#"<?xml version="1.0" encoding="utf-8"?><d:sync-collection xmlns:d="{DAV}"><d:sync-token>{}</d:sync-token><d:sync-level>1</d:sync-level><d:prop><d:getetag/></d:prop></d:sync-collection>"#,
                xml_escape(&current)
            );
            let answer = self.multistatus("REPORT", collection, "0", body).await?;
            let mut more = false;
            for e in answer.entries {
                let href = e.href.to_string();
                match e.status {
                    Some(404) => out.deleted.push(href),
                    Some(507) => more = true,
                    _ if e.href == *collection => {}
                    _ if known
                        .get(&href)
                        .is_some_and(|k| Some(k) == e.text(DAV, "getetag").as_ref()) => {}
                    _ => out.changed.push(href),
                }
            }
            if let Some(t) = answer.sync_token {
                out.sync_token = Some(t);
            }
            if !more {
                break;
            }
        }
        Ok(out)
    }

    /// Reads objects: href, etag and text. Those that disappeared meanwhile are missing.
    pub async fn multiget(
        &self,
        collection: &Url,
        ns: &str,
        hrefs: &[String],
    ) -> Result<Vec<(String, Option<String>, String)>, DavError> {
        let (report, data) = if ns == CALDAV {
            ("calendar-multiget", "calendar-data")
        } else {
            ("addressbook-multiget", "address-data")
        };
        let mut out = Vec::with_capacity(hrefs.len());
        for batch in hrefs.chunks(BATCH) {
            use std::fmt::Write as _;
            let mut list = String::new();
            for href in batch {
                let path = Url::parse(href).map_or_else(|_| href.clone(), |u| u.path().to_owned());
                let _ = write!(list, "<d:href>{}</d:href>", xml_escape(&path));
            }
            let body = format!(
                r#"<?xml version="1.0" encoding="utf-8"?><x:{report} xmlns:d="{DAV}" xmlns:x="{ns}"><d:prop><d:getetag/><x:{data}/></d:prop>{list}</x:{report}>"#
            );
            let answer = self.multistatus("REPORT", collection, "1", body).await?;
            for e in answer.entries {
                if let Some(text) = e.prop(ns, data).map(|p| p.text.clone())
                    && !text.trim().is_empty()
                {
                    out.push((e.href.to_string(), e.text(DAV, "getetag"), text));
                }
            }
        }
        Ok(out)
    }

    /// One object: its text and etag.
    pub async fn get(&self, url: &Url) -> Result<(String, Option<String>), DavError> {
        let (_, headers, text) = self
            .request("GET", url, HeaderMap::new(), String::new())
            .await?;
        Ok((text, etag(&headers)))
    }

    /// A file that is not text, such as the picture of a contact. It must be on the same
    /// server: the password goes with the request.
    pub async fn download(&self, near: &Url, url: &Url) -> Result<Vec<u8>, DavError> {
        if !same_domain(near, url) {
            return Err(DavError::Unsafe);
        }
        let (_, _, bytes) = self
            .exchange("GET", url, HeaderMap::new(), String::new())
            .await?;
        Ok(bytes)
    }

    /// Writes an object; `replaces` is the etag it must still have, `None` if it must be new.
    pub async fn put(
        &self,
        url: &Url,
        content_type: &'static str,
        text: String,
        replaces: Option<&str>,
    ) -> Result<Option<String>, DavError> {
        let mut headers = HeaderMap::new();
        headers.insert(CONTENT_TYPE, content_type.parse().expect("static"));
        match replaces {
            Some(tag) => headers.insert(
                IF_MATCH,
                tag.parse()
                    .map_err(|_| DavError::Decode("etag".to_owned()))?,
            ),
            None => headers.insert(IF_NONE_MATCH, "*".parse().expect("static")),
        };
        let (_, headers, _) = self.request("PUT", url, headers, text).await?;
        Ok(etag(&headers))
    }

    pub async fn delete(&self, url: &Url) -> Result<(), DavError> {
        match self
            .request("DELETE", url, HeaderMap::new(), String::new())
            .await
        {
            Ok(_) | Err(DavError::NotFound) => Ok(()),
            Err(e) => Err(e),
        }
    }
}

fn etag(headers: &HeaderMap) -> Option<String> {
    headers
        .get(ETAG)
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use wiremock::matchers::{header, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    use super::*;

    fn dav() -> Dav {
        Dav::new("anna", Zeroizing::new("segreta".to_owned()))
    }

    fn xml(body: &str) -> ResponseTemplate {
        ResponseTemplate::new(207).set_body_string(format!(
            r#"<?xml version="1.0"?><multistatus xmlns="DAV:" xmlns:C="{CALDAV}">{body}</multistatus>"#
        ))
    }

    #[tokio::test]
    async fn finds_the_home_through_the_well_known_address() {
        let server = MockServer::start().await;
        Mock::given(method("PROPFIND"))
            .and(path("/"))
            .respond_with(ResponseTemplate::new(405))
            .mount(&server)
            .await;
        Mock::given(method("PROPFIND"))
            .and(path("/.well-known/caldav"))
            .respond_with(ResponseTemplate::new(301).insert_header("Location", "/dav/"))
            .mount(&server)
            .await;
        Mock::given(method("PROPFIND"))
            .and(path("/dav/"))
            .and(header("Depth", "0"))
            .respond_with(xml("<response><href>/dav/</href><propstat><prop><current-user-principal><href>/p/anna/</href></current-user-principal></prop><status>HTTP/1.1 200 OK</status></propstat><propstat><prop><C:calendar-home-set/></prop><status>HTTP/1.1 404 Not Found</status></propstat></response>"))
            .mount(&server)
            .await;
        Mock::given(method("PROPFIND"))
            .and(path("/p/anna/"))
            .respond_with(xml("<response><href>/p/anna/</href><propstat><prop><C:calendar-home-set><href>/cal/anna/</href></C:calendar-home-set></prop><status>HTTP/1.1 200 OK</status></propstat></response>"))
            .mount(&server)
            .await;
        let start = Url::parse(&server.uri()).unwrap();
        assert_eq!(
            dav().home(&start, CALDAV).await.unwrap().path(),
            "/cal/anna/"
        );
    }

    #[tokio::test]
    async fn the_password_stays_on_safe_addresses() {
        let far = Url::parse("http://example.com/dav").unwrap();
        assert!(matches!(dav().get(&far).await, Err(DavError::Unsafe)));
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .respond_with(
                ResponseTemplate::new(302).insert_header("Location", "https://evil.example/x"),
            )
            .mount(&server)
            .await;
        let url = Url::parse(&server.uri()).unwrap();
        assert!(matches!(dav().get(&url).await, Err(DavError::Unsafe)));
        let u = |s| Url::parse(s).unwrap();
        assert!(same_domain(
            &u("https://caldav.icloud.com"),
            &u("https://p1-caldav.icloud.com")
        ));
    }

    #[tokio::test]
    async fn without_a_token_compares_the_etags() {
        let server = MockServer::start().await;
        Mock::given(method("PROPFIND"))
            .respond_with(xml(
                "<response><href>/c/</href><propstat><prop><resourcetype><collection/></resourcetype><sync-token>t1</sync-token></prop><status>HTTP/1.1 200 OK</status></propstat></response>\
                 <response><href>/c/a.ics</href><propstat><prop><getetag>\"1\"</getetag><resourcetype/></prop><status>HTTP/1.1 200 OK</status></propstat></response>\
                 <response><href>/c/b.ics</href><propstat><prop><getetag>\"2\"</getetag><resourcetype/></prop><status>HTTP/1.1 200 OK</status></propstat></response>",
            ))
            .mount(&server)
            .await;
        let base = Url::parse(&server.uri()).unwrap().join("/c/").unwrap();
        let at = |n: &str| base.join(n).unwrap().to_string();
        let known = HashMap::from([
            (at("a.ics"), "\"1\"".to_owned()),
            (at("b.ics"), "\"old\"".to_owned()),
            (at("gone.ics"), "\"3\"".to_owned()),
        ]);
        let c = dav().changes(&base, None, &known).await.unwrap();
        assert_eq!(c.changed, [at("b.ics")]);
        assert_eq!(c.deleted, [at("gone.ics")]);
        assert_eq!(c.sync_token.as_deref(), Some("t1"));
    }
}
