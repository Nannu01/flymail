//! Message headers parsed with `mail-parser` (encoded words, address groups, odd dates).

use flymail_core::mail::Address;
use mail_parser::{HeaderValue, MessageParser};

/// The headers Flymail stores or uses to classify a message.
#[derive(Debug, Clone, Default)]
#[allow(clippy::struct_excessive_bools, reason = "each one is a header")]
pub struct Headers {
    pub subject: String,
    pub from: Option<Address>,
    pub to: Vec<Address>,
    pub cc: Vec<Address>,
    pub bcc: Vec<Address>,
    pub reply_to: Vec<Address>,
    /// `Date:` in milliseconds.
    pub date: Option<i64>,
    pub message_id: Option<String>,
    pub in_reply_to: Option<String>,
    pub references: Vec<String>,
    pub list_unsubscribe: Option<String>,
    /// `List-Unsubscribe-Post` (RFC 8058), believed only if the sender is not forged.
    pub one_click_unsubscribe: bool,
    pub list_id: Option<String>,
    pub list_post: bool,
    pub auto_submitted: Option<String>,
    pub precedence: Option<String>,
    /// Bulk-sending platforms: `Feedback-ID`, `X-Mailchimp-*`, `X-SG-EID`, `X-Campaign`…
    pub bulk_platform: bool,
    pub content_type: Option<String>,
    /// The server that received the message checked that it comes from the domain it says.
    pub authenticated: bool,
}

/// Header names worth asking the provider for (Gmail `metadataHeaders`).
pub const WANTED: &[&str] = &[
    "Subject",
    "From",
    "To",
    "Cc",
    "Bcc",
    "Reply-To",
    "Date",
    "Message-ID",
    "In-Reply-To",
    "References",
    "List-Unsubscribe",
    "List-Unsubscribe-Post",
    "List-Id",
    "List-Post",
    "Auto-Submitted",
    "Precedence",
    "Feedback-ID",
    "X-Mailchimp-Campaign",
    "X-SG-EID",
    "X-Campaign",
    "X-CSA-Complaints",
    "Content-Type",
    "Authentication-Results",
];

const BULK_HEADERS: &[&str] = &[
    "feedback-id",
    "x-mailchimp-campaign",
    "x-sg-eid",
    "x-campaign",
    "x-csa-complaints",
];

/// Reads `Authentication-Results`, first the header on top. Only the first server named is
/// believed: it is the last one the message went through, those below may be written by anybody.
fn authenticated(from: &Address, results: &[String]) -> bool {
    let server = |v: &str| {
        v.split([';', ' '])
            .next()
            .unwrap_or_default()
            .to_lowercase()
    };
    let Some(first) = results.first().map(|v| server(v)) else {
        return false;
    };
    // "dkim-verifier.icloud.com" and "dmarc.icloud.com" are the same server.
    let family = |s: &str| {
        let parts: Vec<&str> = s.rsplitn(3, '.').collect();
        parts.iter().take(2).copied().collect::<Vec<_>>().join(".")
    };
    let Some((_, domain)) = from.email.rsplit_once('@') else {
        return false;
    };
    let domain = domain.to_lowercase();
    let aligned = |d: &str| {
        let d = d.trim_start_matches('@');
        d.contains('.')
            && (d == domain
                || domain.ends_with(&format!(".{d}"))
                || d.ends_with(&format!(".{domain}")))
    };
    results
        .iter()
        .take_while(|v| family(&server(v)) == family(&first))
        .any(|v| {
            v.to_lowercase().split(';').skip(1).any(|check| {
                let mut words = check.split_whitespace();
                match words.next() {
                    Some("dmarc=pass") => true,
                    Some("dkim=pass") => words.any(|w| {
                        w.strip_prefix("header.d=")
                            .or_else(|| w.strip_prefix("header.i="))
                            .is_some_and(|d| aligned(d.rsplit('@').next().unwrap_or(d)))
                    }),
                    _ => false,
                }
            })
        })
}

fn addresses(value: &HeaderValue<'_>) -> Vec<Address> {
    let Some(list) = value.as_address() else {
        return Vec::new();
    };
    list.iter()
        .filter_map(|a| {
            let email = a.address.as_deref()?.trim().to_owned();
            if !email.contains('@') {
                return None;
            }
            let name = a
                .name
                .as_deref()
                .map(|n| n.trim().trim_matches('"').trim().to_owned())
                .filter(|n| !n.is_empty() && !n.eq_ignore_ascii_case(&email));
            Some(Address { name, email })
        })
        .collect()
}

fn ids(value: &HeaderValue<'_>) -> Vec<String> {
    match value {
        HeaderValue::Text(t) => vec![t.to_string()],
        HeaderValue::TextList(list) => list.iter().map(ToString::to_string).collect(),
        _ => Vec::new(),
    }
}

/// Splits a raw header block (as IMAP returns it) into unfolded `(name, value)` pairs.
#[must_use]
pub fn split(block: &[u8]) -> Vec<(String, String)> {
    let text = String::from_utf8_lossy(block);
    let mut out: Vec<(String, String)> = Vec::new();
    for line in text.lines() {
        if line.starts_with([' ', '\t']) {
            if let Some((_, value)) = out.last_mut() {
                value.push(' ');
                value.push_str(line.trim());
            }
        } else if let Some((name, value)) = line.split_once(':') {
            out.push((name.trim().to_owned(), value.trim().to_owned()));
        }
    }
    out
}

/// Parses `(name, value)` pairs as they came from the provider.
#[must_use]
pub fn parse<'a>(pairs: impl IntoIterator<Item = (&'a str, &'a str)>) -> Headers {
    let mut raw = String::new();
    let mut bulk_platform = false;
    let mut results = Vec::new();
    for (name, value) in pairs {
        // A header value must not be able to start a new header.
        let value = value.replace(['\r', '\n'], " ");
        if BULK_HEADERS.contains(&name.to_ascii_lowercase().as_str()) {
            bulk_platform = true;
        }
        if name.eq_ignore_ascii_case("Authentication-Results") {
            results.push(value.trim().to_owned());
        }
        raw.push_str(name);
        raw.push_str(": ");
        raw.push_str(&value);
        raw.push_str("\r\n");
    }
    raw.push_str("\r\n");
    let Some(msg) = MessageParser::default().parse_headers(raw.as_bytes()) else {
        return Headers::default();
    };
    let text = |name: &str| {
        msg.header_raw(name)
            .map(|v| v.trim().to_owned())
            .filter(|v| !v.is_empty())
    };
    let first = |v: Vec<String>| v.into_iter().next();
    let from = first_address(msg.header("From"));
    let authenticated = from.as_ref().is_some_and(|f| authenticated(f, &results));
    Headers {
        authenticated,
        subject: msg.subject().unwrap_or_default().trim().to_owned(),
        from,
        to: msg.header("To").map(addresses).unwrap_or_default(),
        cc: msg.header("Cc").map(addresses).unwrap_or_default(),
        bcc: msg.header("Bcc").map(addresses).unwrap_or_default(),
        reply_to: msg.header("Reply-To").map(addresses).unwrap_or_default(),
        date: msg.date().map(|d| d.to_timestamp() * 1000),
        message_id: msg.message_id().map(ToOwned::to_owned),
        in_reply_to: first(ids(msg.in_reply_to())),
        references: ids(msg.references()),
        list_unsubscribe: text("List-Unsubscribe"),
        one_click_unsubscribe: authenticated
            && text("List-Unsubscribe-Post")
                .is_some_and(|v| v.to_lowercase().contains("one-click")),
        list_id: text("List-Id").map(|v| normalize_list_id(&v)),
        list_post: text("List-Post").is_some_and(|v| !v.eq_ignore_ascii_case("no")),
        auto_submitted: text("Auto-Submitted").map(|v| v.to_lowercase()),
        precedence: text("Precedence").map(|v| v.to_lowercase()),
        bulk_platform,
        content_type: text("Content-Type").map(|v| v.to_lowercase()),
    }
}

fn first_address(value: Option<&HeaderValue<'_>>) -> Option<Address> {
    value.map(addresses).and_then(|v| v.into_iter().next())
}

/// `Lista studenti <studenti.polito.it>` → `studenti.polito.it`.
fn normalize_list_id(raw: &str) -> String {
    let id = match (raw.rfind('<'), raw.rfind('>')) {
        (Some(a), Some(b)) if a < b => &raw[a + 1..b],
        _ => raw,
    };
    id.trim().to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_encoded_words_groups_and_ids() {
        let h = parse([
            (
                "Subject",
                "=?UTF-8?B?Q2lhbywgw6ggcHJvbnRvIGlsIHZlcmJhbGU=?=",
            ),
            ("From", "\"Rossi, Mario\" <Mario.Rossi@polito.it>"),
            (
                "To",
                "Studenti: anna@polito.it, luca@polito.it;, me@gmail.com",
            ),
            ("Date", "Sun, 20 Dec 2026 10:15:00 +0100"),
            ("Message-ID", "<abc@mail.polito.it>"),
            ("References", "<a@x> <b@x>"),
            ("In-Reply-To", "<b@x>"),
            ("List-Id", "Avvisi <avvisi.polito.it>"),
            ("List-Post", "NO"),
            ("Feedback-ID", "1:2:3"),
        ]);
        assert_eq!(h.subject, "Ciao, è pronto il verbale");
        let from = h.from.unwrap();
        assert_eq!(from.name.as_deref(), Some("Rossi, Mario"));
        assert_eq!(from.email, "Mario.Rossi@polito.it");
        assert_eq!(h.to.len(), 3);
        assert_eq!(h.date, Some(1_797_758_100_000));
        assert_eq!(h.message_id.as_deref(), Some("abc@mail.polito.it"));
        assert_eq!(h.references, ["a@x", "b@x"]);
        assert_eq!(h.in_reply_to.as_deref(), Some("b@x"));
        assert_eq!(h.list_id.as_deref(), Some("avvisi.polito.it"));
        assert!(!h.list_post);
        assert!(h.bulk_platform);
    }

    #[test]
    fn believes_only_the_server_that_received_the_message() {
        let check = |from: &str, results: &[&str]| {
            let mut pairs = vec![("From", from)];
            pairs.extend(results.iter().map(|r| ("Authentication-Results", *r)));
            parse(pairs).authenticated
        };
        let google = "mx.google.com; dkim=pass header.i=@shop.it header.s=s1; spf=fail; \
                      dmarc=pass (p=NONE sp=NONE dis=NONE) header.from=shop.it";
        assert!(check("news@shop.it", &[google]));
        assert!(check(
            "news@mail.shop.it",
            &["mail.x.it; dkim=pass header.d=shop.it"]
        ));
        assert!(check(
            "a@shop.it",
            &[
                "bimi.icloud.com; bimi=none",
                "dmarc.icloud.com; dmarc=pass header.from=shop.it"
            ]
        ));
        // Signed by somebody else.
        assert!(!check(
            "news@shop.it",
            &["mail.x.it; dkim=pass header.d=evil.com; dmarc=fail"]
        ));
        assert!(!check(
            "news@shop.it",
            &["mail.x.it; dkim=pass header.d=notshop.it"]
        ));
        // Written by the sender, under the one of the real server.
        assert!(!check(
            "news@shop.it",
            &["mx.google.com; dmarc=fail", "evil.com; dmarc=pass"]
        ));
        assert!(!check("news@shop.it", &[]));
        assert!(!check("news@shop.it", &["mail.x.it; none"]));
    }

    #[test]
    fn leaves_a_list_with_one_request_only_for_who_really_wrote() {
        let one_click = |results: &str, post: &str| {
            parse([
                ("From", "news@shop.it"),
                ("Authentication-Results", results),
                ("List-Unsubscribe", "<https://shop.it/u>"),
                ("List-Unsubscribe-Post", post),
            ])
            .one_click_unsubscribe
        };
        let good = "mx.google.com; dmarc=pass header.from=shop.it";
        assert!(one_click(good, "List-Unsubscribe=One-Click"));
        assert!(!one_click(good, ""));
        assert!(!one_click(
            "mx.google.com; dmarc=fail",
            "List-Unsubscribe=One-Click"
        ));
    }

    #[test]
    fn survives_garbage() {
        let h = parse([
            ("From", "not an address"),
            ("Date", "ieri"),
            ("Subject", ""),
        ]);
        assert!(h.from.is_none());
        assert!(h.date.is_none());
        assert_eq!(h.subject, "");
        // A newline inside a value cannot inject a header.
        let h = parse([("Subject", "ciao\r\nBcc: spy@evil.com")]);
        assert!(h.bcc.is_empty());
    }
}
