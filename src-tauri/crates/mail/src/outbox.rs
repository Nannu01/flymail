//! The operation queue, for every provider (`docs/ARCHITECTURE.md` §4.5): the order of the
//! operations, undoing what the server refuses, building the messages to send.
//!
//! Operations run in order. A network error stops the queue, which resumes later; an answer
//! that will not change by trying again undoes the change in the cache and tells the user.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use flymail_core::mail::Address;
use flymail_store::Store;
use flymail_store::compose::{self as drafts, DraftRow, File};
use flymail_store::mail::{self as repo, AttachmentRecord};
use flymail_store::ops::{self, Op, Payload};
use flymail_store::snooze;

use crate::compose::{self, Attached, Outgoing, QUOTE_OPEN};
use crate::gmail::api::GmailError;
use crate::headers::Headers;
use crate::imap::ImapError;
use crate::sanitize;
use crate::smtp::SmtpError;
use crate::sync::{Drained, EventSink, SyncError, SyncEvent};

const DAY: i64 = 24 * 3600 * 1000;
/// Server errors on the same operation before giving up on it.
const MAX_SERVER_ERRORS: u32 = 10;
/// Largest inline image taken from a remote draft into the editor.
pub(crate) const MAX_INLINE: usize = 5 * 1024 * 1024;

/// What the shared code needs to know of an account.
#[derive(Clone, Copy)]
pub(crate) struct Ctx<'a> {
    pub store: &'a Store,
    pub account: i64,
    pub account_email: &'a str,
    pub events: &'a EventSink,
}

impl Ctx<'_> {
    pub fn emit(&self, event: SyncEvent) {
        (self.events)(event);
    }
}

/// The part of the queue that depends on the provider.
pub(crate) trait Remote: Sync {
    fn ctx(&self) -> Ctx<'_>;

    /// Runs one operation on the server.
    fn run_op(&self, op: &Op) -> impl Future<Output = Result<(), SyncError>> + Send;

    fn attachment_bytes(
        &self,
        message: i64,
        part_id: &str,
        remote: Option<&str>,
    ) -> impl Future<Output = Result<Vec<u8>, SyncError>> + Send;
}

/// Runs everything that is due.
pub(crate) async fn drain<R: Remote>(r: &R) -> Result<Drained, SyncError> {
    let account = r.ctx().account;
    let mut ran = 0;
    loop {
        let Some(op) = r
            .ctx()
            .store
            .write(move |tx| ops::take_next(tx, account))
            .await?
        else {
            let next = r
                .ctx()
                .store
                .read(move |c| ops::next_due(c, account))
                .await?;
            return Ok(Drained { ran, next });
        };
        ran += 1;
        let id = op.id;
        match r.run_op(&op).await {
            Ok(()) => {
                r.ctx()
                    .store
                    .write(move |tx| ops::set_state(tx, id, "done", None))
                    .await?;
            }
            Err(e) if retry_later(&e, op.attempts) => {
                let detail = e.to_string();
                r.ctx()
                    .store
                    .write(move |tx| ops::set_state(tx, id, "queued", Some(&detail)))
                    .await?;
                return Err(e);
            }
            Err(e) => {
                tracing::warn!(account, op = id, error = %e, "operation refused");
                give_up(r, op, readable(&e)).await?;
            }
        }
    }
}

/// Undoes in the cache what the server refused.
pub(crate) async fn give_up<R: Remote>(r: &R, op: Op, detail: String) -> Result<(), SyncError> {
    let account = r.ctx().account;
    let text = detail.clone();
    let draft = r
        .ctx()
        .store
        .write(move |tx| {
            match &op.payload {
                Payload::SetLabels { changes } => {
                    ops::fail_labels(tx, op.id, op.account_id, changes, &text)?;
                }
                Payload::Send { draft, .. } => {
                    drafts::set_draft_state(tx, *draft, "failed", None, Some(&text))?;
                    ops::set_state(tx, op.id, "failed", Some(&text))?;
                    return Ok(Some(*draft));
                }
                // The text stays on this computer.
                Payload::SaveDraft { .. }
                | Payload::DeleteDraft { .. }
                | Payload::Erase { .. }
                | Payload::StoreSent { .. } => {
                    ops::set_state(tx, op.id, "failed", Some(&text))?;
                }
            }
            Ok(None)
        })
        .await?;
    r.ctx().emit(SyncEvent::Refused {
        account,
        draft,
        detail,
    });
    r.ctx().emit(SyncEvent::Changed { account });
    if draft.is_some() {
        r.ctx().emit(SyncEvent::Drafts { account });
    }
    Ok(())
}

pub(crate) async fn mark_started<R: Remote>(
    r: &R,
    op: i64,
    draft: i64,
    message_id: &str,
    started: Option<i64>,
) -> Result<(), SyncError> {
    let payload = Payload::Send {
        draft,
        message_id: message_id.to_owned(),
        started,
    };
    r.ctx()
        .store
        .write(move |tx| ops::set_payload(tx, op, &payload))
        .await?;
    Ok(())
}

/// The message left: its draft goes away, here and on Gmail, and the wait for an answer starts.
pub(crate) async fn sent<R: Remote>(
    r: &R,
    draft: &DraftRow,
    message_id: &str,
) -> Result<(), SyncError> {
    let account = r.ctx().account;
    let id = draft.id;
    let remote = draft.remote_draft_id.clone();
    let wait = draft.follow_up_days;
    let message_id = message_id.to_owned();
    r.ctx()
        .store
        .write(move |tx| {
            if let Some(days) = wait {
                let until = repo::now_ms() + i64::from(days) * DAY;
                snooze::follow_up(tx, account, &message_id, until)?;
            }
            if let Some(remote) = remote {
                ops::enqueue(tx, account, &Payload::DeleteDraft { remote }, 0)?;
            }
            drafts::delete_draft(tx, id)
        })
        .await?;
    r.ctx().emit(SyncEvent::Sent { account, draft: id });
    r.ctx().emit(SyncEvent::Drafts { account });
    Ok(())
}

/// The complete message of a draft, and the conversation it belongs to.
pub(crate) async fn render<R: Remote>(
    r: &R,
    draft: &DraftRow,
    message_id: &str,
) -> Result<(Vec<u8>, Option<String>), SyncError> {
    let account = r.ctx().account;
    let (source, signature) = (draft.source_message_id, draft.signature_id);
    let (from, threading, below) = r
        .ctx()
        .store
        .read(move |c| {
            let from = repo::get_account(c, account)?;
            let threading = match source {
                Some(m) => drafts::threading(c, m)?,
                None => None,
            };
            let below = drafts::list_signatures(c)?
                .iter()
                .any(|s| Some(s.id) == signature && !s.above_quote);
            Ok((from, threading, below))
        })
        .await?;
    // A forwarded message starts a new conversation.
    let threading = threading.filter(|_| draft.mode.starts_with("reply"));
    let quote = resolve_quote(r, &draft.quote_html).await?;
    let body = compose::keep_blank_lines(&draft.body_html);
    let html = if quote.is_empty() {
        body
    } else if below {
        let (body, signature) = compose::split_signature(&body);
        format!("{body}<br>{QUOTE_OPEN}{quote}</div>{signature}")
    } else {
        format!("{body}<br>{QUOTE_OPEN}{quote}</div>")
    };
    let (html, inline) = compose::extract_data_images(&html);
    let mut files = Vec::new();
    for f in &draft.attachments {
        files.push(Attached {
            filename: f.filename.clone(),
            mime: f.mime.clone(),
            data: file_bytes(r, f).await?,
        });
    }
    let mut references = Vec::new();
    let mut in_reply_to = None;
    let mut thread = None;
    if let Some(t) = threading {
        references = t.references;
        if let Some(id) = t.message_id {
            references.retain(|r| *r != id);
            references.push(id.clone());
            in_reply_to = Some(id);
        }
        // Conversation ids belong to one mailbox: answering from another account, the
        // headers alone keep the thread together.
        if t.account_id == account {
            thread = t.remote_thread;
        }
    }
    let mime = compose::build(&Outgoing {
        from: Address {
            name: from
                .map(|a| a.display_name)
                .filter(|n| !n.trim().is_empty() && !n.contains('@')),
            email: r.ctx().account_email.to_owned(),
        },
        to: draft.to.clone(),
        cc: draft.cc.clone(),
        bcc: draft.bcc.clone(),
        subject: draft.subject.clone(),
        html,
        inline,
        files,
        message_id: message_id.to_owned(),
        in_reply_to,
        references,
        date: repo::now_ms() / 1000,
    })
    .map_err(|e| SyncError::Other(e.to_string()))?;
    Ok((mime, thread))
}

/// The bytes of a draft's file. Those of forwarded messages are downloaded once.
async fn file_bytes<R: Remote>(r: &R, file: &File) -> Result<Vec<u8>, SyncError> {
    let key = file.key.clone();
    if let Some(data) = r
        .ctx()
        .store
        .read(move |c| drafts::get_blob(c, &key))
        .await?
    {
        return Ok(data);
    }
    let missing = || SyncError::Other(format!("the attachment {} is missing", file.filename));
    let id = file.attachment_id.ok_or_else(missing)?;
    let data = received_attachment(r, id).await?.ok_or_else(missing)?;
    if !file.key.is_empty() {
        let (key, copy) = (file.key.clone(), data.clone());
        r.ctx()
            .store
            .write(move |tx| drafts::put_blob(tx, &key, &copy))
            .await?;
    }
    Ok(data)
}

/// Only for attachments of this account: ids of another one mean nothing to Gmail here.
async fn received_attachment<R: Remote>(r: &R, id: i64) -> Result<Option<Vec<u8>>, SyncError> {
    let account = r.ctx().account;
    let found = r
        .ctx()
        .store
        .read(move |c| {
            let Some(a) = repo::get_attachment(c, id)? else {
                return Ok(None);
            };
            let owner = repo::message_remote(c, a.message_id)?;
            Ok(owner.filter(|o| o.0 == account).map(|_| a))
        })
        .await?;
    let Some(a) = found else { return Ok(None) };
    Ok(Some(
        r.attachment_bytes(a.message_id, &a.part_id, a.remote_id.as_deref())
            .await?,
    ))
}

/// Replaces the sanitizer's placeholders in a quoted message with images that will still
/// be there for who receives it.
async fn resolve_quote<R: Remote>(r: &R, quote: &str) -> Result<String, SyncError> {
    const KINDS: [(&str, &str, char, bool); 4] = [
        ("src=\"flymail-img:", "src=\"", '"', true),
        ("src=\"flymail-cid:", "src=\"", '"', false),
        ("url(flymail-img:", "url(", ')', true),
        ("url(flymail-cid:", "url(", ')', false),
    ];
    let quote = sanitize::without_trackers(quote);
    let mut out = String::with_capacity(quote.len());
    let mut rest = &*quote;
    loop {
        let next = KINDS
            .into_iter()
            .filter_map(|k| rest.find(k.0).map(|i| (i, k)))
            .min_by_key(|(i, _)| *i);
        let Some((i, (prefix, start, last, remote))) = next else {
            break;
        };
        let value = &rest[i + prefix.len()..];
        let Some(end) = value.find(last) else { break };
        let url = match value[..end].split_once('/') {
            Some((message, name)) => {
                let message: i64 = message.parse().unwrap_or(0);
                if remote {
                    remote_image(r, message, name).await?.map(|u| {
                        if last == ')' {
                            sanitize::css_address(&u)
                        } else {
                            escape(&u)
                        }
                    })
                } else {
                    inline_image(r, message, name).await?
                }
            }
            None => None,
        };
        out.push_str(&rest[..i]);
        out.push_str(start);
        out.push_str(url.as_deref().unwrap_or_default());
        rest = &value[end..];
    }
    out.push_str(rest);
    Ok(out.replace(" data-flymail-remote=\"\"", ""))
}

async fn remote_image<R: Remote>(
    r: &R,
    message: i64,
    index: &str,
) -> Result<Option<String>, SyncError> {
    let index: usize = index.parse().unwrap_or(usize::MAX);
    let body = r
        .ctx()
        .store
        .read(move |c| repo::get_body(c, message))
        .await?;
    Ok(body.and_then(|b| b.remote_images.get(index).cloned()))
}

async fn inline_image<R: Remote>(
    r: &R,
    message: i64,
    name: &str,
) -> Result<Option<String>, SyncError> {
    let cid = decode_component(name);
    let Some(a) = r
        .ctx()
        .store
        .read(move |c| repo::attachment_by_content_id(c, message, &cid))
        .await?
    else {
        return Ok(None);
    };
    let key = format!("att-{}", a.id);
    let file = File {
        key,
        attachment_id: Some(a.id),
        filename: String::new(),
        mime: a.mime_type.clone(),
        size: 0,
    };
    match file_bytes(r, &file).await {
        Ok(data) => Ok(Some(data_url(&a.mime_type, &data))),
        Err(e) if retry_later(&e, 0) => Err(e),
        // An image missing from the quoted text is no reason not to send.
        Err(_) => Ok(None),
    }
}

/// Sanitizes a piece of a remote draft for the editor. Its inline images stay as placeholders
/// for [`embed`].
pub(crate) fn editable(html: &str) -> String {
    if html.is_empty() {
        return String::new();
    }
    sanitize::clean_html(html, 0)
        .with_addresses(0)
        // The line breaks added when sending (`keep_blank_lines`).
        .replace("><br></p>", "></p>")
}

/// How an inline image appears: as a picture, or behind the text.
fn placeholders(cid: &str) -> [String; 2] {
    let encoded: String = url::form_urlencoded::byte_serialize(cid.as_bytes()).collect();
    [
        format!("src=\"flymail-cid:0/{encoded}\""),
        format!("url(flymail-cid:0/{encoded})"),
    ]
}

/// Whether a text from [`editable`] shows this attachment.
pub(crate) fn shows(html: &str, a: &AttachmentRecord) -> bool {
    a.is_inline
        && a.content_id
            .as_deref()
            .is_some_and(|cid| placeholders(cid).iter().any(|p| html.contains(p)))
}

/// Puts an inline image in the text.
pub(crate) fn embed(html: &str, a: &AttachmentRecord, data: &[u8]) -> String {
    let cid = a.content_id.as_deref().unwrap_or_default();
    if data.len() > MAX_INLINE {
        return html.to_owned();
    }
    let [picture, behind] = placeholders(cid);
    let url = data_url(&a.mime_type, data);
    html.replace(&picture, &format!("src=\"{url}\""))
        .replace(&behind, &format!("url({url})"))
}

/// The text written by the user and the quoted original of a remote draft.
pub(crate) fn split_quote(html: &str) -> (&str, &str) {
    match html.find("<div class=\"gmail_quote") {
        Some(i) => html.split_at(i),
        None => (html, ""),
    }
}

/// A draft found on the server.
pub(crate) struct Imported {
    pub headers: Headers,
    pub body: String,
    pub quote: String,
    pub files: Vec<File>,
    pub remote_draft: String,
    pub remote_message: String,
}

/// Saves a draft found on the server among the local ones, over `existing` if it is one of them.
pub(crate) async fn save_imported(
    ctx: Ctx<'_>,
    found: Imported,
    existing: Option<DraftRow>,
) -> Result<i64, SyncError> {
    let account = ctx.account;
    Ok(ctx
        .store
        .write(move |tx| {
            let h = found.headers;
            let mut row = existing.unwrap_or_default();
            row.account_id = account;
            if row.id == 0 {
                row.mode = "new".into();
                if let Some(parent) = &h.in_reply_to
                    && let Some(source) = drafts::message_by_header(tx, account, parent)?
                {
                    row.mode = "reply".into();
                    row.source_message_id = Some(source);
                }
            }
            row.to = h.to;
            row.cc = h.cc;
            row.bcc = h.bcc;
            row.subject = h.subject;
            row.body_html = found.body;
            row.quote_html = found.quote;
            row.attachments = found.files;
            if row.id == 0 {
                row.id = drafts::insert_draft(tx, &row)?;
            } else {
                drafts::update_draft(tx, &row)?;
            }
            drafts::set_draft_remote(
                tx,
                row.id,
                Some(&found.remote_draft),
                Some(&found.remote_message),
            )?;
            Ok(row.id)
        })
        .await?)
}

/// Worth another attempt later, instead of giving up on the operation.
fn retry_later(e: &SyncError, attempts: u32) -> bool {
    match e {
        // The server is reachable but keeps failing on this one: do not block the others forever.
        SyncError::Gmail(GmailError::Api { status, .. }) if *status >= 500 => {
            attempts < MAX_SERVER_ERRORS
        }
        SyncError::Store(_) => attempts < MAX_SERVER_ERRORS,
        // The access, the certificate or the settings need the user: the changes wait.
        SyncError::Gmail(GmailError::Auth(_))
        | SyncError::Imap(ImapError::Auth(_) | ImapError::Connect(_))
        | SyncError::Smtp(SmtpError::Connect(_)) => true,
        // "Try again later" for hours means no.
        SyncError::Smtp(SmtpError::Refused { code, .. }) if (400..500).contains(code) => {
            attempts < MAX_SERVER_ERRORS
        }
        other => other.is_transient(),
    }
}

/// What to tell the user about a refusal.
pub(crate) fn readable(e: &SyncError) -> String {
    match e {
        SyncError::Gmail(GmailError::Api { message, .. }) if !message.is_empty() => message.clone(),
        SyncError::Smtp(SmtpError::Uncertain) => {
            "Il server non ha confermato l'invio: controlla che il messaggio non sia già arrivato \
             prima di riprovare"
                .into()
        }
        SyncError::Smtp(SmtpError::Auth(detail)) => {
            format!("Il server di invio ha rifiutato nome utente o password ({detail})")
        }
        other => other.to_string(),
    }
}

pub(crate) fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('"', "&quot;")
}

fn data_url(mime: &str, data: &[u8]) -> String {
    let mime = if mime.starts_with("image/") && !mime.contains(['"', ';', ' ']) {
        mime
    } else {
        "image/png"
    };
    format!("data:{mime};base64,{}", BASE64.encode(data))
}

fn decode_component(s: &str) -> String {
    url::form_urlencoded::parse(format!("x={s}").as_bytes())
        .next()
        .map(|(_, v)| v.into_owned())
        .unwrap_or_default()
}

/// Plain text as paragraphs for the editor.
pub(crate) fn paragraphs(text: &str) -> String {
    text.lines()
        .map(|l| {
            let l = l.replace('&', "&amp;").replace('<', "&lt;");
            if l.trim().is_empty() {
                "<p></p>".to_owned()
            } else {
                format!("<p>{l}</p>")
            }
        })
        .collect()
}
