//! Leaving a mailing list (`List-Unsubscribe`, RFC 2369 and RFC 8058).

use flymail_net::{Posted, Untrusted};
use url::Url;

/// The answer matters, not what it says.
const BODY: &str = "List-Unsubscribe=One-Click";

/// How the sender of a message takes requests to unsubscribe, the easiest way first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Way {
    /// A request, without opening anything.
    OneClick(Url),
    /// A message to send.
    Mail {
        to: String,
        subject: String,
        body: String,
    },
    /// A page to open in the browser.
    Page(Url),
}

/// Reads `List-Unsubscribe`: addresses between angle brackets, separated by commas.
/// `one_click` says whether a request to the web address is enough.
#[must_use]
pub fn ways(header: &str, one_click: bool) -> Vec<Way> {
    let mut mail = None;
    let mut page = None;
    let mut rest = header;
    while let Some(start) = rest.find('<') {
        let Some(end) = rest[start..].find('>') else {
            break;
        };
        // Long addresses are folded on several lines.
        let address: String = rest[start + 1..start + end]
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect();
        rest = &rest[start + end + 1..];
        let Ok(url) = Url::parse(&address) else {
            continue;
        };
        match url.scheme() {
            "mailto" if mail.is_none() => mail = mailto(&url),
            "https" | "http" if page.is_none() && url.host().is_some() => page = Some(url),
            _ => {}
        }
    }
    let click = page
        .clone()
        .filter(|u| one_click && u.scheme() == "https")
        .map(Way::OneClick);
    click
        .into_iter()
        .chain(mail)
        .chain(page.map(Way::Page))
        .collect()
}

fn decode(s: &str) -> String {
    // Here a plus is a plus.
    url::form_urlencoded::parse(format!("x={}", s.replace('+', "%2B")).as_bytes())
        .next()
        .map(|(_, v)| v.into_owned())
        .unwrap_or_default()
}

fn mailto(url: &Url) -> Option<Way> {
    let to = decode(url.path());
    if !crate::compose::valid_address(&to) {
        return None;
    }
    let mut subject = String::new();
    let mut body = String::new();
    for pair in url.query().unwrap_or_default().split('&') {
        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
        match name.to_ascii_lowercase().as_str() {
            "subject" => subject = decode(value).replace(['\r', '\n'], " "),
            "body" => body = decode(value),
            // Copies to other people are not for the sender of a newsletter to ask.
            _ => {}
        }
    }
    if subject.trim().is_empty() {
        subject = "unsubscribe".into();
    }
    Some(Way::Mail { to, subject, body })
}

/// Sends the request of [`Way::OneClick`].
pub async fn one_click(http: &Untrusted, url: Url) -> Posted {
    http.post_form(url, BODY).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_easiest_way_comes_first() {
        let header = "<mailto:leave+abc@news.example?subject=Via%20da+qui&cc=x@y.it>,\r\n \
                      <https://news.example/u?id=1\r\n 2>";
        let page = Url::parse("https://news.example/u?id=12").unwrap();
        let mail = Way::Mail {
            to: "leave+abc@news.example".into(),
            subject: "Via da+qui".into(),
            body: String::new(),
        };
        assert_eq!(ways(header, false), [mail.clone(), Way::Page(page.clone())]);
        assert_eq!(
            ways(header, true),
            [Way::OneClick(page.clone()), mail, Way::Page(page)]
        );
    }

    #[test]
    fn odd_headers_offer_nothing_dangerous() {
        assert_eq!(ways("https://senza.parentesi/", true), []);
        assert_eq!(
            ways("<javascript:alert(1)>, <file:///etc/passwd>", true),
            []
        );
        assert_eq!(ways("<mailto:a@x.it,b@y.it>", true), []);
        // In clear anybody could read or change it: only as a page.
        assert_eq!(
            ways("<http://x.it/u>", true),
            [Way::Page(Url::parse("http://x.it/u").unwrap())]
        );
        let odd = ways("<mailto:a@x.it?subject=a%0d%0aBcc:%20z@z.it>", false);
        assert!(matches!(&odd[..], [Way::Mail { subject, .. }] if !subject.contains('\n')));
    }
}
