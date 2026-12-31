//! Gmail API message → store record.

use flymail_core::mail::{AttachmentKind, Category, CategorySource};
use flymail_store::lessons::Arrived;
use flymail_store::mail::{AttachmentRecord, MessageRecord, SenderFacts};
use flymail_store::ops::Change;

use super::api::{Message, Part};
use crate::classify::{self, Input};
use crate::headers::{self, Headers};

/// Synthetic label holding every message outside Trash and Spam ("Tutti i messaggi").
pub const ALL_MAIL: &str = "__ALL__";

/// A message converted but not yet classified: classification needs facts from the database,
/// read in the same write transaction.
#[derive(Debug, Clone)]
pub struct Prepared {
    pub record: MessageRecord,
    pub headers: Headers,
    pub provider_labels: Vec<String>,
}

impl Prepared {
    /// Fills in the category from the classifier.
    pub fn classify(&mut self, account_email: &str, facts: &SenderFacts, replies_to_me: bool) {
        let rule = facts.rule.as_ref().map(|(c, why)| (*c, why.as_str()));
        let decision = classify::classify(&Input {
            headers: &self.headers,
            provider_labels: &self.provider_labels,
            account_email,
            rule,
            lessons: &facts.lessons,
            sent_to_sender: facts.sent_count,
            replies_to_me,
        });
        self.record.category = decision.category;
        self.record.category_source = decision.source;
        self.record.category_reason = Some(decision.reason);
    }

    /// What the lessons about spam need to know.
    pub(crate) fn arrived(&self) -> Arrived {
        Arrived {
            remote_id: self.record.remote_id.clone(),
            sender: self
                .record
                .from
                .as_ref()
                .map(|a| a.email.clone())
                .unwrap_or_default(),
            received_at: self.record.received_at,
            authenticated: self.headers.authenticated,
        }
    }

    /// Applies a local change the server does not know yet.
    pub(super) fn apply(&mut self, change: &Change) {
        let r = &mut self.record;
        r.labels.retain(|l| l != ALL_MAIL);
        if !r.is_read {
            r.labels.push("UNREAD".into());
        }
        change.apply(&mut r.labels);
        let has = |l: &str| r.labels.iter().any(|x| x == l);
        r.is_read = !has("UNREAD");
        r.is_starred = has("STARRED");
        let hidden = has("TRASH") || has("SPAM");
        r.labels.retain(|l| l != "UNREAD");
        if !hidden {
            r.labels.push(ALL_MAIL.to_owned());
        }
    }
}

fn is_noreply(email: &str) -> bool {
    let local = email.split('@').next().unwrap_or_default().to_lowercase();
    local.contains("noreply") || local.contains("no-reply") || local.contains("donotreply")
}

/// Attachments in the part tree. Body parts (the text/plain and text/html alternatives without a
/// file name) are not attachments, even when Gmail stores a large one by reference.
pub fn attachments(payload: &Part) -> Vec<AttachmentRecord> {
    payload
        .walk()
        .into_iter()
        .filter_map(|p| {
            let mime = p.mime();
            if mime.starts_with("multipart/") {
                return None;
            }
            let filename = p.filename.clone().filter(|f| !f.trim().is_empty());
            let body = p.body.clone().unwrap_or_default();
            let disposition = p
                .header("Content-Disposition")
                .unwrap_or_default()
                .to_lowercase();
            let content_id = p
                .header("Content-ID")
                .map(|v| {
                    v.trim()
                        .trim_start_matches('<')
                        .trim_end_matches('>')
                        .to_owned()
                })
                .filter(|v| !v.is_empty());
            let is_body_text = filename.is_none()
                && (mime == "text/plain" || mime == "text/html")
                && !disposition.starts_with("attachment");
            if is_body_text {
                return None;
            }
            // The invitation itself, which the reader shows as a card.
            let is_invitation = filename.is_none() && mime == "text/calendar";
            if filename.is_none()
                && body.attachment_id.is_none()
                && content_id.is_none()
                && !is_invitation
            {
                return None;
            }
            let is_inline = is_invitation
                || content_id.is_some()
                    && mime.starts_with("image/")
                    && !disposition.starts_with("attachment");
            let name = filename.clone().unwrap_or_default();
            Some(AttachmentRecord {
                part_id: p.part_id.clone().unwrap_or_default(),
                remote_id: body.attachment_id,
                kind: AttachmentKind::classify(&name, &mime),
                filename,
                mime_type: if mime.is_empty() {
                    "application/octet-stream".into()
                } else {
                    mime
                },
                size_bytes: body.size,
                content_id,
                is_inline,
            })
        })
        .collect()
}

/// Converts a `messages.get` (metadata or full) answer.
pub fn prepare(msg: &Message) -> Option<Prepared> {
    let payload = msg.payload.clone().unwrap_or_default();
    let headers = headers::parse(
        payload
            .headers
            .iter()
            .flatten()
            .map(|h| (h.name.as_str(), h.value.as_str())),
    );
    let labels: Vec<String> = msg.label_ids.clone().unwrap_or_default();
    let has = |l: &str| labels.iter().any(|x| x == l);
    let mut folder_labels: Vec<String> =
        labels.iter().filter(|l| *l != "UNREAD").cloned().collect();
    if !has("TRASH") && !has("SPAM") {
        folder_labels.push(ALL_MAIL.to_owned());
    }
    let received_at = msg
        .internal_date
        .as_deref()
        .and_then(|d| d.parse::<i64>().ok())
        .or(headers.date)?;
    let attachments = attachments(&payload);
    let has_calendar_invite = payload.walk().iter().any(|p| {
        let m = p.mime();
        m == "text/calendar" || m == "application/ics"
    });
    let sender = headers
        .from
        .as_ref()
        .map(|a| a.email.as_str())
        .unwrap_or_default();
    let is_automated = headers.auto_submitted.as_deref().is_some_and(|v| v != "no")
        || matches!(
            headers.precedence.as_deref(),
            Some("bulk" | "list" | "junk")
        )
        || is_noreply(sender);
    let record = MessageRecord {
        remote_id: msg.id.clone(),
        remote_thread_id: msg.thread_id.clone().unwrap_or_else(|| msg.id.clone()),
        message_id_hdr: headers.message_id.clone(),
        in_reply_to: headers.in_reply_to.clone(),
        references: headers.references.clone(),
        subject: headers.subject.clone(),
        from: headers.from.clone(),
        to: headers.to.clone(),
        cc: headers.cc.clone(),
        bcc: headers.bcc.clone(),
        reply_to: headers.reply_to.clone(),
        sent_at: headers.date,
        received_at,
        snippet: crate::sanitize::html_unescape(msg.snippet.as_deref().unwrap_or_default()),
        size_bytes: msg.size_estimate,
        is_read: !has("UNREAD"),
        is_starred: has("STARRED"),
        is_draft: has("DRAFT"),
        has_calendar_invite,
        list_unsubscribe: headers.list_unsubscribe.clone(),
        one_click_unsubscribe: headers.one_click_unsubscribe,
        list_id: headers.list_id.clone(),
        is_automated,
        category: Category::People,
        category_source: CategorySource::Heuristic,
        category_reason: None,
        labels: folder_labels,
        attachments,
    };
    Some(Prepared {
        provider_labels: labels
            .into_iter()
            .filter(|l| l.starts_with("CATEGORY_"))
            .collect(),
        record,
        headers,
    })
}

#[cfg(test)]
mod tests {
    use super::super::api::{Body, Header};
    use super::*;

    fn part(
        id: &str,
        mime: &str,
        filename: &str,
        headers: &[(&str, &str)],
        att: Option<&str>,
    ) -> Part {
        Part {
            part_id: Some(id.into()),
            mime_type: Some(mime.into()),
            filename: Some(filename.into()),
            headers: Some(
                headers
                    .iter()
                    .map(|(n, v)| Header {
                        name: (*n).into(),
                        value: (*v).into(),
                    })
                    .collect(),
            ),
            body: Some(Body {
                attachment_id: att.map(Into::into),
                size: Some(1234),
                data: None,
            }),
            parts: None,
        }
    }

    #[test]
    fn converts_a_message_with_attachments_and_an_inline_image() {
        let payload = Part {
            mime_type: Some("multipart/mixed".into()),
            headers: Some(vec![
                Header {
                    name: "From".into(),
                    value: "Anna <anna@polito.it>".into(),
                },
                Header {
                    name: "Subject".into(),
                    value: "Relazione".into(),
                },
            ]),
            parts: Some(vec![
                Part {
                    part_id: Some("0".into()),
                    mime_type: Some("multipart/related".into()),
                    parts: Some(vec![
                        part("0.0", "text/html", "", &[], None),
                        part(
                            "0.1",
                            "image/png",
                            "logo.png",
                            &[
                                ("Content-ID", "<logo@x>"),
                                ("Content-Disposition", "inline"),
                            ],
                            Some("A1"),
                        ),
                    ]),
                    ..Part::default()
                },
                part("1", "application/pdf", "Relazione.pdf", &[], Some("A2")),
                part(
                    "2",
                    "application/octet-stream",
                    "fattura.pdf.exe",
                    &[],
                    Some("A3"),
                ),
                part("3", "text/calendar", "invite.ics", &[], Some("A4")),
            ]),
            ..Part::default()
        };
        let msg = Message {
            id: "m1".into(),
            thread_id: Some("t1".into()),
            label_ids: Some(vec![
                "INBOX".into(),
                "UNREAD".into(),
                "CATEGORY_UPDATES".into(),
            ]),
            snippet: Some("Ciao &amp; grazie, l&#39;ho letto".into()),
            history_id: None,
            internal_date: Some("1700000000000".into()),
            size_estimate: Some(10),
            payload: Some(payload),
        };
        let p = prepare(&msg).unwrap();
        let r = &p.record;
        assert_eq!(r.snippet, "Ciao & grazie, l'ho letto");
        assert!(!r.is_read);
        assert!(r.has_calendar_invite);
        assert_eq!(r.received_at, 1_700_000_000_000);
        assert!(r.labels.contains(&ALL_MAIL.to_owned()));
        assert!(!r.labels.contains(&"UNREAD".to_owned()));
        assert_eq!(p.provider_labels, ["CATEGORY_UPDATES"]);
        let kinds: Vec<_> = r
            .attachments
            .iter()
            .map(|a| (a.part_id.as_str(), a.kind, a.is_inline))
            .collect();
        assert_eq!(
            kinds,
            [
                ("0.1", AttachmentKind::Image, true),
                ("1", AttachmentKind::Pdf, false),
                ("2", AttachmentKind::Executable, false),
                ("3", AttachmentKind::Calendar, false),
            ]
        );
    }
}
