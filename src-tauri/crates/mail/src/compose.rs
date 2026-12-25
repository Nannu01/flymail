//! Builds the messages to send: HTML with a text alternative, inline images, attachments
//! (`docs/ARCHITECTURE.md` §4.5).

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use flymail_core::mail::Address;
use mail_builder::MessageBuilder;
use mail_builder::headers::address::Address as MimeAddress;
use mail_builder::headers::content_type::ContentType;
use mail_builder::mime::MimePart;

use crate::imap::content::html_to_text;

/// Class of the quoted original: Gmail and other clients recognize it and fold it.
pub const QUOTE_OPEN: &str = "<div class=\"gmail_quote\">";

/// Type of the file with the answer to an invitation (RFC 6047).
pub const INVITE_REPLY: &str = "text/calendar; method=REPLY";

#[derive(Debug, Clone)]
pub struct Attached {
    pub filename: String,
    pub mime: String,
    pub data: Vec<u8>,
}

/// An image shown inside the text, referenced as `cid:`.
#[derive(Debug, Clone)]
pub struct Inline {
    pub cid: String,
    pub mime: String,
    pub data: Vec<u8>,
}

#[derive(Debug, Clone)]
pub struct Outgoing {
    pub from: Address,
    pub to: Vec<Address>,
    pub cc: Vec<Address>,
    pub bcc: Vec<Address>,
    pub subject: String,
    pub html: String,
    pub inline: Vec<Inline>,
    pub files: Vec<Attached>,
    /// Without angle brackets.
    pub message_id: String,
    pub in_reply_to: Option<String>,
    pub references: Vec<String>,
    /// Seconds since the epoch.
    pub date: i64,
}

/// The readable text of an HTML body.
#[must_use]
pub fn plain_text(html: &str) -> String {
    html_to_text(html)
}

/// 128 random bits in hexadecimal.
#[must_use]
pub fn random_id() -> String {
    let mut buf = [0u8; 16];
    getrandom::fill(&mut buf).expect("the OS random number generator is available");
    buf.iter().fold(String::with_capacity(32), |mut out, b| {
        use std::fmt::Write as _;
        let _ = write!(out, "{b:02x}");
        out
    })
}

/// A new `Message-ID` for a sender.
#[must_use]
pub fn message_id(sender: &str) -> String {
    let domain = sender
        .rsplit_once('@')
        .map(|(_, d)| d)
        .filter(|d| !d.is_empty())
        .unwrap_or("flymail.invalid");
    format!("{}@{domain}", random_id())
}

/// A header value must not be able to start a new header.
fn one_line(s: &str) -> String {
    s.replace(['\r', '\n'], " ").trim().to_owned()
}

fn list(addresses: &[Address]) -> MimeAddress<'static> {
    MimeAddress::new_list(
        addresses
            .iter()
            .map(|a| {
                MimeAddress::new_address(
                    a.name.as_deref().map(one_line).filter(|n| !n.is_empty()),
                    one_line(&a.email),
                )
            })
            .collect(),
    )
}

/// The complete message (RFC 5322).
pub fn build(m: &Outgoing) -> std::io::Result<Vec<u8>> {
    let html = format!("<!DOCTYPE html><html><body>{}</body></html>", m.html);
    let mut out = MessageBuilder::new()
        .message_id(one_line(&m.message_id))
        .date(m.date)
        .from(list(std::slice::from_ref(&m.from)))
        .subject(one_line(&m.subject))
        .text_body(html_to_text(&html))
        .html_body(html.clone());
    if !m.to.is_empty() {
        out = out.to(list(&m.to));
    }
    if !m.cc.is_empty() {
        out = out.cc(list(&m.cc));
    }
    // Gmail delivers to these and takes the header off.
    if !m.bcc.is_empty() {
        out = out.bcc(list(&m.bcc));
    }
    if let Some(id) = &m.in_reply_to {
        out = out.in_reply_to(one_line(id));
    }
    if !m.references.is_empty() {
        out = out.references(m.references.iter().map(|r| one_line(r)).collect::<Vec<_>>());
    }
    for i in &m.inline {
        out = out.inline(i.mime.clone(), i.cid.clone(), i.data.clone());
    }
    for f in &m.files {
        if f.mime == INVITE_REPLY {
            // Calendar programs look for the answer among the alternatives of the text.
            let calendar = ContentType::new("text/calendar")
                .attribute("charset", "utf-8")
                .attribute("method", "REPLY");
            let ics = String::from_utf8_lossy(&f.data).into_owned();
            out = out.body(MimePart::new(
                "multipart/alternative",
                vec![
                    MimePart::new("text/plain", html_to_text(&html)),
                    MimePart::new("text/html", html.clone()),
                    MimePart::new(calendar, ics),
                ],
            ));
            continue;
        }
        // An attached message or multipart must stay a plain file.
        let mime = if f.mime.starts_with("multipart/") || !f.mime.contains('/') {
            "application/octet-stream".to_owned()
        } else {
            one_line(&f.mime)
        };
        out = out.attachment(mime, one_line(&f.filename), f.data.clone());
    }
    out.write_to_vec()
}

/// Turns the `data:` images of the editor into inline parts: many clients (Gmail among them)
/// do not show `data:` images.
#[must_use]
pub fn extract_data_images(html: &str) -> (String, Vec<Inline>) {
    const START: &str = "src=\"data:image/";
    let mut out = String::with_capacity(html.len());
    let mut images = Vec::new();
    let mut rest = html;
    while let Some(i) = rest.find(START) {
        let value = &rest[i + 5..];
        let Some(end) = value.find('"') else { break };
        let url = &value[..end];
        let decoded = url
            .strip_prefix("data:")
            .and_then(|u| u.split_once(";base64,"))
            .and_then(|(mime, data)| Some((mime.to_owned(), BASE64.decode(data).ok()?)));
        if let Some((mime, data)) = decoded {
            let cid = format!("{}@flymail", random_id());
            out.push_str(&rest[..i]);
            out.push_str("src=\"cid:");
            out.push_str(&cid);
            images.push(Inline { cid, mime, data });
        } else {
            out.push_str(&rest[..i + 5 + end]);
        }
        rest = &rest[i + 5 + end..];
    }
    out.push_str(rest);
    (out, images)
}

/// An empty paragraph has no height in most clients: a line break keeps the blank line.
#[must_use]
pub fn keep_blank_lines(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(i) = rest.find("></p>") {
        let empty = rest[..i]
            .rfind('<')
            .is_some_and(|t| rest[t..].starts_with("<p ") || rest[t..i] == *"<p");
        out.push_str(&rest[..=i]);
        if empty {
            out.push_str("<br>");
        }
        rest = &rest[i + 1..];
    }
    out.push_str(rest);
    out
}

/// Moves the signature (the editor's `<div data-signature>`) after the quoted text.
#[must_use]
pub fn split_signature(body: &str) -> (String, String) {
    let Some(start) = body.find("<div data-signature") else {
        return (body.to_owned(), String::new());
    };
    let mut depth = 0usize;
    let mut at = start;
    while let Some(i) = body[at..].find('<') {
        let tag = &body[at + i..];
        if tag.starts_with("<div") {
            depth += 1;
        } else if tag.starts_with("</div>") {
            depth -= 1;
            if depth == 0 {
                let end = at + i + "</div>".len();
                return (
                    format!("{}{}", &body[..start], &body[end..]),
                    body[start..end].to_owned(),
                );
            }
        }
        at += i + 1;
    }
    (body.to_owned(), String::new())
}

/// Checks a single `name@domain` address, loosely: the server has the last word.
#[must_use]
pub fn valid_address(email: &str) -> bool {
    let Some((local, domain)) = email.rsplit_once('@') else {
        return false;
    };
    !local.is_empty()
        && domain.contains('.')
        && !domain.starts_with('.')
        && !domain.ends_with('.')
        && !email
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || matches!(c, '<' | '>' | ',' | ';'))
}

#[cfg(test)]
mod tests {
    use super::*;
    use mail_parser::{MessageParser, MimeHeaders};

    fn addr(name: Option<&str>, email: &str) -> Address {
        Address {
            name: name.map(Into::into),
            email: email.into(),
        }
    }

    #[test]
    fn builds_html_text_inline_images_and_attachments() {
        let (html, inline) = extract_data_images(
            "<p>Ciao <b>Zoë</b>, è pronto</p><img src=\"data:image/png;base64,iVBORw0KGgo=\" alt=\"x\">",
        );
        assert_eq!(inline.len(), 1);
        assert!(html.contains(&format!("src=\"cid:{}\"", inline[0].cid)));
        let raw = build(&Outgoing {
            from: addr(Some("Niccolò"), "me@gmail.com"),
            to: vec![addr(Some("Rossi, Mario"), "mario@polito.it")],
            cc: vec![],
            bcc: vec![addr(None, "nascosto@x.it")],
            subject: "Perché no\r\nX-Evil: 1".into(),
            html,
            inline,
            files: vec![Attached {
                filename: "relazione così.pdf".into(),
                mime: "application/pdf".into(),
                data: vec![7; 5 * 1024 * 1024],
            }],
            message_id: message_id("me@gmail.com"),
            in_reply_to: Some("b@x".into()),
            references: vec!["a@x".into(), "b@x".into()],
            date: 1_797_758_100,
        })
        .unwrap();
        let m = MessageParser::default().parse(&raw).unwrap();
        assert_eq!(m.subject(), Some("Perché no  X-Evil: 1"));
        assert!(m.header("X-Evil").is_none());
        let to = m.to().unwrap().first().unwrap();
        assert_eq!(to.name.as_deref(), Some("Rossi, Mario"));
        assert!(m.message_id().unwrap().ends_with("@gmail.com"));
        assert_eq!(m.references().as_text_list().unwrap().len(), 2);
        assert!(m.body_text(0).unwrap().contains("Ciao Zoë, è pronto"));
        assert!(m.body_html(0).unwrap().contains("<b>Zoë</b>"));
        let pdf = m
            .attachments()
            .find(|a| a.attachment_name() == Some("relazione così.pdf"))
            .unwrap();
        assert_eq!(pdf.len(), 5 * 1024 * 1024);
        assert!(m.attachments().any(|a| a.content_id().is_some()));
        // Lines within what SMTP allows.
        assert!(raw.split(|b| *b == b'\n').all(|l| l.len() <= 999));
    }

    #[test]
    fn answers_to_invitations_are_among_the_alternatives() {
        let raw = build(&Outgoing {
            from: addr(None, "me@x.it"),
            to: vec![addr(None, "capo@x.it")],
            cc: vec![],
            bcc: vec![],
            subject: "Accettato: Riunione".into(),
            html: "<p>Io ha accettato</p>".into(),
            inline: vec![],
            files: vec![Attached {
                filename: "invite.ics".into(),
                mime: INVITE_REPLY.into(),
                data: b"BEGIN:VCALENDAR\r\nMETHOD:REPLY\r\nEND:VCALENDAR\r\n".to_vec(),
            }],
            message_id: "a@x.it".into(),
            in_reply_to: None,
            references: vec![],
            date: 1_797_758_100,
        })
        .unwrap();
        let text = String::from_utf8_lossy(&raw);
        let m = MessageParser::default().parse(&raw).unwrap();
        assert_eq!(m.content_type().unwrap().ctype(), "multipart", "{text}");
        let calendar = m
            .parts
            .iter()
            .find_map(|p| p.content_type().filter(|t| t.subtype() == Some("calendar")))
            .unwrap();
        assert_eq!(calendar.attribute("method"), Some("REPLY"));
        assert!(m.body_text(0).unwrap().contains("Io ha accettato"));
    }

    #[test]
    fn signatures_move_as_a_whole() {
        let (rest, sig) =
            split_signature("<p>a</p><div data-signature=\"3\"><div>N</div><p>x</p></div><p>b</p>");
        assert_eq!(rest, "<p>a</p><p>b</p>");
        assert_eq!(sig, "<div data-signature=\"3\"><div>N</div><p>x</p></div>");
        assert_eq!(split_signature("<p>a</p>").1, "");
    }

    #[test]
    fn blank_lines_survive() {
        assert_eq!(
            keep_blank_lines("<p>a</p><p></p><p style=\"margin:0\"></p><p><b>x</b></p><pre></pre>"),
            "<p>a</p><p><br></p><p style=\"margin:0\"><br></p><p><b>x</b></p><pre></pre>"
        );
    }

    #[test]
    fn addresses_are_checked() {
        assert!(valid_address("a.b+c@studenti.polito.it"));
        for bad in ["", "a", "a@", "@b.it", "a@b", "a b@c.it", "a@b.it,c@d.it"] {
            assert!(!valid_address(bad), "{bad}");
        }
    }
}
