//! The content of messages: structure, texts, previews, whatever server they come from.
//!
//! Gmail's API and IMAP describe a message in the same shape here ([`Part`]), so everything
//! after the download is shared.

use std::collections::{BTreeMap, HashMap};

use flymail_store::Store;
use flymail_store::mail::{self as repo, BodyRecord};
use mail_parser::{DateTime, MessageParser};

use super::{Client, Fetched, Value};
use crate::gmail::api::{Body, Header, Message, Part};
use crate::sync::SyncError;
use crate::{headers, sanitize};

/// Text parts larger than this are downloaded only when the message is opened.
pub const MAX_BODY: i64 = 2 * 1024 * 1024;
/// Bytes of the body read to make the preview shown in lists.
const PREVIEW_PLAIN: usize = 1200;
const PREVIEW_HTML: usize = 16 * 1024;

/// A `FETCH` answer in the shape of the API's, so both follow the same path from here on.
pub fn message(
    f: &Fetched,
    id: String,
    thread_id: Option<String>,
    labels: Vec<String>,
) -> Option<Message> {
    // `17-Jul-2026 02:44:25 -0700`
    let date = f.get("INTERNALDATE")?.text()?.replacen('-', " ", 2);
    let at = DateTime::parse_rfc822(date.trim())?.to_timestamp() * 1000;
    let mut payload = f
        .get("BODYSTRUCTURE")
        .and_then(Value::list)
        .map(structure)
        .unwrap_or_default();
    let mut top: Vec<Header> = headers::split(f.header_fields().unwrap_or_default())
        .into_iter()
        .map(|(name, value)| Header { name, value })
        .collect();
    // The structure's own headers (transfer encoding, disposition) of a one-part message.
    for h in payload.headers.take().unwrap_or_default() {
        if !top.iter().any(|t| t.name.eq_ignore_ascii_case(&h.name)) {
            top.push(h);
        }
    }
    payload.headers = Some(top);
    Some(Message {
        id,
        thread_id,
        label_ids: Some(labels),
        snippet: None,
        history_id: None,
        internal_date: Some(at.to_string()),
        size_estimate: f
            .get("RFC822.SIZE")
            .and_then(Value::number)
            .and_then(|n| i64::try_from(n).ok()),
        payload: Some(payload),
    })
}

/// Downloads and sanitizes the texts of messages: UID → id of the cached message. Those with a
/// part larger than `limit` are left for when they are opened.
pub async fn bodies(
    imap: &mut Client,
    todo: &BTreeMap<u32, i64>,
    limit: i64,
) -> Result<Vec<(i64, BodyRecord)>, SyncError> {
    let uids: Vec<u32> = todo.keys().copied().collect();
    let mut out = Vec::new();
    // Messages with the same layout are fetched together.
    let mut layouts: BTreeMap<(Option<TextPart>, Option<TextPart>), Vec<u32>> = BTreeMap::new();
    for f in imap.uid_fetch(&uids, "UID BODYSTRUCTURE").await? {
        let Some(payload) = f.get("BODYSTRUCTURE").and_then(Value::list).map(structure) else {
            continue;
        };
        let html = text_part(&payload, "text/html").map(TextPart::new);
        let plain = text_part(&payload, "text/plain").map(TextPart::new);
        if [&html, &plain]
            .into_iter()
            .flatten()
            .all(|p| p.size <= limit)
        {
            layouts
                .entry((
                    html.map(TextPart::without_size),
                    plain.map(TextPart::without_size),
                ))
                .or_default()
                .push(f.uid);
        }
    }
    for ((html, plain), uids) in layouts {
        let sections: Vec<String> = [&html, &plain]
            .into_iter()
            .flatten()
            .map(|p| format!("BODY.PEEK[{}]", p.section))
            .collect();
        let fetched = imap
            .uid_fetch(&uids, &format!("UID {}", sections.join(" ")))
            .await?;
        let raw: Vec<_> = fetched
            .iter()
            .filter_map(|f| {
                let bytes = |p: &Option<TextPart>| {
                    p.as_ref()
                        .and_then(|p| f.section(&p.section))
                        .map(<[u8]>::to_vec)
                };
                Some((*todo.get(&f.uid)?, bytes(&html), bytes(&plain)))
            })
            .collect();
        // Sanitizing is CPU work: keep it off the async threads.
        let bodies = tokio::task::spawn_blocking(move || {
            raw.into_iter()
                .map(|(id, h, p)| {
                    let h = h.zip(html.as_ref()).map(|(b, part)| part.decode(&b, true));
                    let p = p
                        .zip(plain.as_ref())
                        .map(|(b, part)| part.decode(&b, false));
                    (id, build_body(id, h.as_deref(), p.as_deref()))
                })
                .collect::<Vec<_>>()
        })
        .await
        .map_err(|e| SyncError::Other(e.to_string()))?;
        out.extend(bodies);
    }
    Ok(out)
}

/// Saves downloaded texts, and previews from them for the messages without one.
pub async fn store_bodies(store: &Store, bodies: Vec<(i64, BodyRecord)>) -> Result<(), SyncError> {
    store
        .write(move |tx| {
            let mut threads = std::collections::BTreeSet::new();
            for (id, body) in &bodies {
                repo::save_body(tx, *id, body)?;
                let text = body.text_plain.as_deref().unwrap_or_default();
                threads.extend(repo::fill_snippet(tx, *id, &shorten(text))?);
            }
            repo::refresh_threads(tx, &threads)
        })
        .await?;
    Ok(())
}

/// `BODYSTRUCTURE` as the API's part tree, with the API's part numbers (from zero).
#[must_use]
pub fn structure(value: &[Value]) -> Part {
    fn build(value: &[Value], id: String, depth: usize) -> Part {
        if matches!(value.first(), Some(Value::List(_))) {
            let children: Vec<&[Value]> = value.iter().map_while(Value::list).collect();
            let subtype = value
                .get(children.len())
                .and_then(Value::text)
                .unwrap_or_else(|| "mixed".into());
            let parts = if depth > 20 {
                Vec::new()
            } else {
                children
                    .iter()
                    .enumerate()
                    .map(|(i, child)| {
                        let child_id = if id.is_empty() {
                            i.to_string()
                        } else {
                            format!("{id}.{i}")
                        };
                        build(child, child_id, depth + 1)
                    })
                    .collect()
            };
            return Part {
                part_id: Some(id),
                mime_type: Some(format!("multipart/{}", subtype.to_lowercase())),
                parts: Some(parts),
                ..Part::default()
            };
        }
        let text = |i: usize| value.get(i).and_then(Value::text);
        let mime = format!(
            "{}/{}",
            text(0).unwrap_or_else(|| "application".into()),
            text(1).unwrap_or_else(|| "octet-stream".into())
        )
        .to_lowercase();
        let type_params = params(value.get(2));
        // Its position depends on the type: look for the only list that starts with a word
        // and holds parameters.
        let disposition = value.iter().skip(7).find_map(|v| {
            let list = v.list()?;
            let kind = list.first()?.text()?.to_lowercase();
            matches!(kind.as_str(), "attachment" | "inline").then(|| (kind, params(list.get(1))))
        });
        let mut headers = vec![header("Content-Type", mime.clone(), &type_params)];
        if let Some(id) = text(3) {
            headers.push(header("Content-ID", id, &[]));
        }
        if let Some(encoding) = text(5) {
            headers.push(header("Content-Transfer-Encoding", encoding, &[]));
        }
        let mut filename = file_name(&type_params, "name");
        if let Some((kind, disposition_params)) = disposition {
            filename = file_name(&disposition_params, "filename").or(filename);
            headers.push(header("Content-Disposition", kind, &disposition_params));
        }
        if filename.is_none() && mime == "message/rfc822" {
            filename = Some("messaggio.eml".into());
        }
        Part {
            part_id: Some(id),
            mime_type: Some(mime),
            filename: Some(filename.unwrap_or_default()),
            headers: Some(headers),
            body: Some(Body {
                attachment_id: None,
                size: value
                    .get(6)
                    .and_then(Value::number)
                    .and_then(|n| i64::try_from(n).ok()),
                data: None,
            }),
            parts: None,
        }
    }
    build(value, String::new(), 0)
}

fn params(value: Option<&Value>) -> Vec<(String, String)> {
    value
        .and_then(Value::list)
        .unwrap_or_default()
        .chunks_exact(2)
        .filter_map(|p| Some((p[0].text()?.to_lowercase(), p[1].text()?)))
        .collect()
}

fn header(name: &str, value: String, params: &[(String, String)]) -> Header {
    let mut value = value;
    for (k, v) in params {
        value.push_str("; ");
        value.push_str(k);
        if k.ends_with('*') {
            value.push('=');
            value.push_str(v);
        } else {
            value.push_str("=\"");
            value.push_str(&v.replace('\\', "\\\\").replace('"', "\\\""));
            value.push('"');
        }
    }
    Header {
        name: name.into(),
        value: value.replace(['\r', '\n'], " "),
    }
}

/// The file name in the parameters: plain, RFC 2231 (`filename*0*=…`) or with encoded words.
fn file_name(params: &[(String, String)], key: &str) -> Option<String> {
    if !params.iter().any(|(k, _)| k.starts_with(key)) {
        return None;
    }
    let h = header("Content-Disposition", "attachment".into(), params);
    let raw = format!("{}: {}\r\n\r\n", h.name, h.value);
    let parsed = MessageParser::default().parse_headers(raw.as_bytes())?;
    let name = parsed
        .header("Content-Disposition")?
        .as_content_type()?
        .attribute(key)?
        .to_owned();
    let name = if name.contains("=?") {
        headers::parse([("Subject", name.as_str())]).subject
    } else {
        name
    };
    let name = name.trim().to_owned();
    (!name.is_empty()).then_some(name)
}

/// Where a text part is and how to decode it.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct TextPart {
    pub section: String,
    content_type: String,
    encoding: String,
    size: i64,
}

impl TextPart {
    #[must_use]
    pub fn new(part: &Part) -> Self {
        Self {
            section: section(part.part_id.as_deref().unwrap_or_default()),
            content_type: part
                .header("Content-Type")
                .map_or_else(|| part.mime(), str::to_owned),
            encoding: part
                .header("Content-Transfer-Encoding")
                .unwrap_or("7bit")
                .to_lowercase(),
            size: part.body.as_ref().and_then(|b| b.size).unwrap_or(0),
        }
    }

    /// Parts that differ only by size can be fetched and decoded together.
    fn without_size(self) -> Self {
        Self { size: 0, ..self }
    }

    #[must_use]
    pub fn decode(&self, bytes: &[u8], html: bool) -> String {
        decode_part(&self.content_type, &self.encoding, bytes, html)
    }
}

/// IMAP section of an API part: `""` → `1`, `0.1` → `1.2`.
#[must_use]
pub fn section(part_id: &str) -> String {
    if part_id.is_empty() {
        return "1".into();
    }
    part_id
        .split('.')
        .map(|n| (n.parse::<u32>().unwrap_or(0) + 1).to_string())
        .collect::<Vec<_>>()
        .join(".")
}

/// The first words of each message, by UID.
pub async fn previews(
    imap: &mut Client,
    messages: &[(u32, Message)],
) -> Result<HashMap<u32, String>, SyncError> {
    let mut groups: BTreeMap<(TextPart, bool), Vec<u32>> = BTreeMap::new();
    for (uid, m) in messages {
        let Some(payload) = &m.payload else { continue };
        let part = text_part(payload, "text/plain")
            .filter(|p| p.body.as_ref().and_then(|b| b.size).unwrap_or(0) > 0)
            .map(|p| (TextPart::new(p).without_size(), false))
            .or_else(|| {
                text_part(payload, "text/html").map(|p| (TextPart::new(p).without_size(), true))
            });
        if let Some(part) = part {
            groups.entry(part).or_default().push(*uid);
        }
    }
    let mut out = HashMap::new();
    for ((part, html), uids) in groups {
        let limit = if html { PREVIEW_HTML } else { PREVIEW_PLAIN };
        let items = format!("UID BODY.PEEK[{}]<0.{limit}>", part.section);
        for f in imap.uid_fetch(&uids, &items).await? {
            let Some(bytes) = f.section(&part.section) else {
                continue;
            };
            let text = part.decode(whole_units(bytes, &part.encoding), html);
            let text = if html {
                html_to_text(cut_style(&text))
            } else {
                text
            };
            out.insert(f.uid, shorten(&text));
        }
    }
    Ok(out)
}

/// Drops an encoded character cut in half by the partial fetch.
fn whole_units<'a>(bytes: &'a [u8], encoding: &str) -> &'a [u8] {
    if encoding == "base64" {
        let mut symbols = 0;
        let mut end = 0;
        for (i, b) in bytes.iter().enumerate() {
            if !b.is_ascii_whitespace() {
                symbols += 1;
                if symbols % 4 == 0 {
                    end = i + 1;
                }
            }
        }
        &bytes[..end]
    } else if encoding == "quoted-printable" {
        let tail = bytes.len().saturating_sub(2);
        match bytes[tail..].iter().position(|b| *b == b'=') {
            Some(i) => &bytes[..tail + i],
            None => bytes,
        }
    } else {
        bytes
    }
}

/// Without its end, a style sheet would be read as text.
fn cut_style(html: &str) -> &str {
    let lower = html.to_ascii_lowercase();
    match lower.rfind("<style") {
        Some(start) if !lower[start..].contains("</style") => &html[..start],
        _ => html,
    }
}

/// One line of at most 200 characters.
#[must_use]
pub fn shorten(text: &str) -> String {
    let mut out = String::new();
    let mut count = 0;
    for word in text.split_whitespace() {
        let word = word.trim_matches(|c: char| {
            c == '\u{fffd}'
                || c == '\u{feff}'
                || ('\u{200b}'..='\u{200f}').contains(&c)
                || c == '\u{34f}'
        });
        if word.is_empty() {
            continue;
        }
        if count > 0 {
            out.push(' ');
            count += 1;
        }
        for c in word.chars() {
            if count >= 200 {
                return out;
            }
            out.push(c);
            count += 1;
        }
    }
    out
}

/// Undoes the transfer encoding of an attachment.
#[must_use]
pub fn decode_bytes(encoding: &str, bytes: &[u8]) -> Vec<u8> {
    use mail_parser::decoders::base64::base64_decode;
    use mail_parser::decoders::quoted_printable::quoted_printable_decode;
    let decoded = match encoding.trim().to_ascii_lowercase().as_str() {
        "base64" => base64_decode(bytes),
        "quoted-printable" => quoted_printable_decode(bytes),
        _ => None,
    };
    decoded.unwrap_or_else(|| bytes.to_vec())
}

/// The first body part of type `mime` that is not an attachment.
pub fn text_part<'a>(payload: &'a Part, mime: &str) -> Option<&'a Part> {
    payload.walk().into_iter().find(|p| {
        p.mime() == mime
            && p.filename.as_deref().unwrap_or_default().is_empty()
            && !p
                .header("Content-Disposition")
                .unwrap_or_default()
                .to_lowercase()
                .starts_with("attachment")
    })
}

/// Decodes a body part from its transfer encoding and charset (latin-1, windows-1252,
/// ISO-2022-JP…) by letting `mail-parser` read it as a one-part message.
pub fn decode_part(content_type: &str, encoding: &str, bytes: &[u8], html: bool) -> String {
    let content_type = content_type.replace(['\r', '\n'], " ");
    let encoding = encoding.replace(['\r', '\n'], " ");
    let mut raw =
        format!("Content-Type: {content_type}\r\nContent-Transfer-Encoding: {encoding}\r\n\r\n")
            .into_bytes();
    raw.extend_from_slice(bytes);
    let parsed = mail_parser::MessageParser::default().parse(&raw);
    let text = parsed.as_ref().and_then(|m| {
        if html {
            m.body_html(0).map(std::borrow::Cow::into_owned)
        } else {
            m.body_text(0).map(std::borrow::Cow::into_owned)
        }
    });
    text.unwrap_or_else(|| String::from_utf8_lossy(bytes).into_owned())
}

/// The readable text of an HTML body.
pub(crate) fn html_to_text(html: &str) -> String {
    let mut raw = b"Content-Type: text/html; charset=utf-8\r\n\r\n".to_vec();
    raw.extend_from_slice(html.as_bytes());
    mail_parser::MessageParser::default()
        .parse(&raw)
        .and_then(|m| m.body_text(0).map(std::borrow::Cow::into_owned))
        .unwrap_or_default()
}

/// Sanitized HTML and plain text for the store. Without a text part, the text (for search and
/// agents) comes from the HTML.
#[must_use]
pub fn build_body(message: i64, html: Option<&str>, plain: Option<&str>) -> BodyRecord {
    let (html_safe, remote_images, trackers) = match (html, plain) {
        (Some(html), _) => {
            let clean = sanitize::clean_html(html, message);
            (clean.html, clean.remote_images, clean.trackers_blocked)
        }
        (None, Some(text)) => (sanitize::text_to_html(text), Vec::new(), 0),
        (None, None) => (String::new(), Vec::new(), 0),
    };
    let text_plain = plain.map(str::to_owned).or_else(|| html.map(html_to_text));
    BodyRecord {
        text_plain,
        html_safe: Some(html_safe),
        remote_images,
        trackers_blocked: trackers,
        sanitizer_version: sanitize::SANITIZER_VERSION,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::imap::value::parse;

    fn tree(raw: &str) -> Part {
        structure(parse(raw.as_bytes())[0].list().unwrap())
    }

    #[test]
    fn converts_body_structures() {
        let p = tree(
            "(((\"TEXT\" \"PLAIN\" (\"CHARSET\" \"utf-8\") NIL NIL \"QUOTED-PRINTABLE\" 12 1 NIL NIL NIL)\
             (\"TEXT\" \"HTML\" (\"CHARSET\" \"utf-8\") NIL NIL \"BASE64\" 90 2 NIL NIL NIL) \
             \"ALTERNATIVE\" (\"BOUNDARY\" \"x\") NIL NIL)\
             (\"IMAGE\" \"PNG\" (\"NAME\" \"logo.png\") \"<logo@x>\" NIL \"BASE64\" 500 NIL (\"INLINE\" (\"FILENAME\" \"logo.png\")) NIL)\
             (\"APPLICATION\" \"PDF\" NIL NIL NIL \"BASE64\" 9000 NIL (\"ATTACHMENT\" (\"FILENAME\" \"=?UTF-8?Q?Universit=C3=A0.pdf?=\")) NIL) \
             \"MIXED\" (\"BOUNDARY\" \"y\") NIL NIL)",
        );
        assert_eq!(p.mime(), "multipart/mixed");
        let html = text_part(&p, "text/html").unwrap();
        assert_eq!(html.part_id.as_deref(), Some("0.1"));
        assert_eq!(TextPart::new(html).section, "1.2");
        let files = crate::gmail::convert::attachments(&p);
        assert_eq!(files.len(), 2);
        assert!(files[0].is_inline);
        assert_eq!(files[0].content_id.as_deref(), Some("logo@x"));
        assert_eq!(files[1].filename.as_deref(), Some("Università.pdf"));
        assert_eq!(
            (files[1].part_id.as_str(), files[1].size_bytes),
            ("2", Some(9000))
        );
    }

    #[test]
    fn a_single_part_message_is_section_one() {
        let p = tree("(\"text\" \"plain\" NIL NIL NIL \"7BIT\" 5 1)");
        assert_eq!(p.part_id.as_deref(), Some(""));
        assert_eq!(section(""), "1");
        assert!(text_part(&p, "text/plain").is_some());
    }

    #[test]
    fn previews_survive_truncation() {
        assert_eq!(whole_units(b"Y2lh\r\nbyB", "base64"), b"Y2lh");
        assert_eq!(whole_units(b"citt=C3=A", "quoted-printable"), b"citt=C3");
        assert_eq!(cut_style("<p>Ciao</p><style>a{"), "<p>Ciao</p>");
        assert_eq!(shorten("  a \n\u{200b} b\t c "), "a b c");
        assert_eq!(shorten(&"è".repeat(300)).chars().count(), 200);
    }
}
