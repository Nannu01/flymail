//! Acting on messages, writing and sending them (`docs/UI_SPEC.md` §4.3, §8, §9).
//!
//! Every change is saved here and queued for the server in one transaction: the interface
//! never waits for the network (`docs/ARCHITECTURE.md` §4.5).

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use flymail_core::mail::{Address, Category};
use flymail_mail::compose as mime;
use flymail_mail::sanitize::text_to_html;
use flymail_mail::unsubscribe::{self, Way, ways};
use flymail_net::{Posted, Untrusted};
use flymail_store::compose::{self as repo, DraftRow, File, SignatureRow, TemplateRow};
use flymail_store::lessons;
use flymail_store::mail::{self, MessageRow, now_ms};
use flymail_store::ops::{self, Action};
use flymail_store::snooze;
use serde::{Deserialize, Serialize};
use specta::Type;
use specta_typescript::Number;
use tauri::State;

use super::mail::{Id, Thread, display_filename, rewrite_sources, stored_body};
use crate::error::{CommandError, CommandResult, ErrorKind};
use crate::state::AppState;

/// Gmail's limit on the attachments of a message.
const MAX_ATTACHMENTS: i64 = 25 * 1024 * 1024;
/// Pause in typing before a draft goes to Gmail, and the same with heavy attachments.
const UPLOAD_DELAY: i64 = 2_000;
const UPLOAD_DELAY_HEAVY: i64 = 15_000;
const HEAVY: i64 = 2 * 1024 * 1024;

#[derive(Debug, Clone, Deserialize, Type)]
#[serde(
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    tag = "kind"
)]
pub enum ThreadAction {
    Archive,
    Trash,
    Spam,
    ToInbox,
    Read,
    Unread,
    Star,
    Unstar,
    /// `label` is a folder's `remoteId`.
    MoveTo {
        label: String,
    },
    AddLabel {
        label: String,
    },
    RemoveLabel {
        label: String,
    },
}

impl From<ThreadAction> for Action {
    fn from(a: ThreadAction) -> Self {
        match a {
            ThreadAction::Archive => Self::Archive,
            ThreadAction::Trash => Self::Trash,
            ThreadAction::Spam => Self::Spam,
            ThreadAction::ToInbox => Self::ToInbox,
            ThreadAction::Read => Self::Read,
            ThreadAction::Unread => Self::Unread,
            ThreadAction::Star => Self::Star,
            ThreadAction::Unstar => Self::Unstar,
            ThreadAction::MoveTo { label } => Self::MoveTo(label),
            ThreadAction::AddLabel { label } => Self::AddLabel(label),
            ThreadAction::RemoveLabel { label } => Self::RemoveLabel(label),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum DraftMode {
    New,
    Reply,
    ReplyAll,
    Forward,
}

impl DraftMode {
    fn as_str(self) -> &'static str {
        match self {
            Self::New => "new",
            Self::Reply => "reply",
            Self::ReplyAll => "reply_all",
            Self::Forward => "forward",
        }
    }

    fn parse(s: &str) -> Self {
        match s {
            "reply" => Self::Reply,
            "reply_all" => Self::ReplyAll,
            "forward" => Self::Forward,
            _ => Self::New,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct DraftFile {
    pub key: String,
    /// An attachment of the forwarded message.
    pub attachment_id: Option<Id>,
    pub filename: String,
    pub mime: String,
    #[specta(type = Number)]
    pub size: i64,
}

impl From<File> for DraftFile {
    fn from(f: File) -> Self {
        Self {
            key: f.key,
            attachment_id: f.attachment_id.map(Id),
            filename: f.filename,
            mime: f.mime,
            size: f.size,
        }
    }
}

impl From<DraftFile> for File {
    fn from(f: DraftFile) -> Self {
        Self {
            key: f.key,
            attachment_id: f.attachment_id.map(|i| i.0),
            filename: f.filename,
            mime: f.mime,
            size: f.size,
        }
    }
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Draft {
    pub id: Id,
    pub account_id: Id,
    pub mode: DraftMode,
    pub to: Vec<Address>,
    pub cc: Vec<Address>,
    pub bcc: Vec<Address>,
    pub subject: String,
    /// Empty in lists.
    pub body_html: String,
    /// The quoted original, ready to show. Empty in lists.
    pub quote_html: String,
    pub attachments: Vec<DraftFile>,
    pub signature_id: Option<Id>,
    /// Tell the user if nobody answers within these days.
    pub follow_up_days: Option<u32>,
    /// `editing`, `queued`, `sending` or `failed`.
    pub state: String,
    /// When a queued message leaves (milliseconds).
    #[specta(type = Option<Number>)]
    pub send_at: Option<i64>,
    #[specta(type = Number)]
    pub updated_at: i64,
    pub last_error: Option<String>,
    /// Gmail has a copy.
    pub synced: bool,
}

impl From<DraftRow> for Draft {
    fn from(d: DraftRow) -> Self {
        Self {
            id: Id(d.id),
            account_id: Id(d.account_id),
            mode: DraftMode::parse(&d.mode),
            to: d.to,
            cc: d.cc,
            bcc: d.bcc,
            subject: d.subject,
            body_html: d.body_html,
            quote_html: rewrite_sources(&d.quote_html, false),
            attachments: d.attachments.into_iter().map(Into::into).collect(),
            signature_id: d.signature_id.map(Id),
            follow_up_days: d.follow_up_days,
            state: d.state,
            send_at: d.send_at,
            updated_at: d.updated_at,
            last_error: d.last_error,
            synced: d.remote_draft_id.is_some(),
        }
    }
}

/// What the editor saves.
#[derive(Debug, Clone, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct DraftInput {
    pub id: Id,
    pub account_id: Id,
    pub to: Vec<Address>,
    pub cc: Vec<Address>,
    pub bcc: Vec<Address>,
    pub subject: String,
    pub body_html: String,
    /// False when the user took the quoted text out.
    pub keep_quote: bool,
    pub attachments: Vec<DraftFile>,
    pub signature_id: Option<Id>,
    pub follow_up_days: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Signature {
    /// 0 for a new one.
    pub id: Id,
    pub name: String,
    pub body_html: String,
    /// In replies: above the quoted text instead of below it.
    pub above_quote: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Template {
    /// 0 for a new one.
    pub id: Id,
    pub name: String,
    pub subject: String,
    pub body_html: String,
    pub attachments: Vec<DraftFile>,
    /// Account to write from; the current one if missing.
    pub account_id: Option<Id>,
}

fn not_found(what: &str) -> CommandError {
    CommandError::new(ErrorKind::NotFound, format!("{what} not found"))
}

fn invalid(message: &str) -> CommandError {
    CommandError::new(ErrorKind::Invalid, message)
}

/// Tells the workers there is something to send, if the mail is running.
pub(crate) fn flush(state: &AppState) {
    if let Some(mail) = state.mail.get() {
        mail.flush();
    }
}

// ---------------------------------------------------------------------------------------------
// Actions on conversations

/// Applies an action to conversations. Returns the operations, for `undo_actions`.
#[tauri::command]
#[specta::specta]
pub async fn act_on_threads(
    state: State<'_, AppState>,
    threads: Vec<Id>,
    action: ThreadAction,
) -> CommandResult<Vec<Id>> {
    let action = Action::from(action);
    let threads: Vec<i64> = threads.iter().map(|t| t.0).collect();
    let ids = state
        .store()?
        .write(move |tx| {
            lessons::note_action(tx, &threads, &action)?;
            ops::act(tx, &threads, &action)
        })
        .await?;
    flush(&state);
    Ok(ids.into_iter().map(Id).collect())
}

/// Marks as read everything in some folders, or only a category of theirs. Returns the
/// operations, for `undo_actions`.
#[tauri::command]
#[specta::specta]
pub async fn mark_all_read(
    state: State<'_, AppState>,
    folders: Vec<Id>,
    category: Option<Category>,
) -> CommandResult<Vec<Id>> {
    let folders: Vec<i64> = folders.iter().map(|f| f.0).collect();
    let ids = state
        .store()?
        .write(move |tx| {
            let threads = mail::unread_threads(tx, &folders, category)?;
            ops::act(tx, &threads, &Action::Read)
        })
        .await?;
    flush(&state);
    Ok(ids.into_iter().map(Id).collect())
}

/// How many of some conversations have a label.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct LabelUse {
    /// `remoteId` of the folder.
    pub label: String,
    pub threads: u32,
}

#[tauri::command]
#[specta::specta]
pub async fn labels_of_threads(
    state: State<'_, AppState>,
    threads: Vec<Id>,
) -> CommandResult<Vec<LabelUse>> {
    let ids: Vec<i64> = threads.iter().map(|t| t.0).collect();
    let rows = state
        .store()?
        .read(move |c| ops::labels_of_threads(c, &ids))
        .await?;
    Ok(rows
        .into_iter()
        .map(|(label, n)| LabelUse {
            label,
            threads: u32::try_from(n).unwrap_or(0),
        })
        .collect())
}

#[tauri::command]
#[specta::specta]
pub async fn undo_actions(state: State<'_, AppState>, operations: Vec<Id>) -> CommandResult<()> {
    let ids: Vec<i64> = operations.iter().map(|o| o.0).collect();
    state
        .store()?
        .write(move |tx| {
            lessons::note_undo(tx, &ids)?;
            ops::undo(tx, &ids)
        })
        .await?;
    flush(&state);
    Ok(())
}

/// "Ricorda dopo": the conversations leave the inbox until `until`.
#[tauri::command]
#[specta::specta]
pub async fn snooze_threads(
    state: State<'_, AppState>,
    threads: Vec<Id>,
    until: Millis,
) -> CommandResult<()> {
    if until.0 <= now_ms() {
        return Err(invalid("the time to come back is in the past"));
    }
    let ids: Vec<i64> = threads.iter().map(|t| t.0).collect();
    state
        .store()?
        .write(move |tx| snooze::snooze(tx, &ids, until.0))
        .await?;
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub async fn unsnooze_threads(state: State<'_, AppState>, threads: Vec<Id>) -> CommandResult<()> {
    let ids: Vec<i64> = threads.iter().map(|t| t.0).collect();
    state
        .store()?
        .write(move |tx| snooze::unsnooze(tx, &ids))
        .await?;
    Ok(())
}

/// The conversations put off, the first to come back on top.
#[tauri::command]
#[specta::specta]
pub async fn list_snoozed(state: State<'_, AppState>) -> CommandResult<Vec<Thread>> {
    let rows = state.store()?.read(snooze::list).await?;
    Ok(rows.into_iter().map(Into::into).collect())
}

// ---------------------------------------------------------------------------------------------
// Drafts

fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn shown(a: &Address) -> String {
    match a.name.as_deref().filter(|n| !n.is_empty()) {
        Some(n) => format!("{} &lt;{}&gt;", escape(n), escape(&a.email)),
        None => escape(&a.email),
    }
}

fn shown_list(list: &[Address]) -> String {
    list.iter().map(shown).collect::<Vec<_>>().join(", ")
}

fn prefixed(subject: &str, prefix: &str, known: &[&str]) -> String {
    let lower = subject.trim().to_lowercase();
    if known.iter().any(|k| lower.starts_with(k)) {
        subject.trim().to_owned()
    } else {
        format!("{prefix} {}", subject.trim()).trim_end().to_owned()
    }
}

/// Who a reply goes to: `(to, cc)`. `mine` are the user's own addresses.
fn recipients(m: &MessageRow, mode: DraftMode, mine: &[String]) -> (Vec<Address>, Vec<Address>) {
    let is_mine = |a: &Address| mine.iter().any(|x| x.eq_ignore_ascii_case(&a.email));
    let sent_by_me = m.from.as_ref().is_some_and(is_mine);
    let mut to: Vec<Address> = if sent_by_me {
        m.to.clone()
    } else if m.reply_to.is_empty() {
        m.from.clone().into_iter().collect()
    } else {
        m.reply_to.clone()
    };
    let mut cc: Vec<Address> = Vec::new();
    if mode == DraftMode::ReplyAll {
        if !sent_by_me {
            cc.extend(m.to.iter().filter(|a| !is_mine(a)).cloned());
        }
        cc.extend(m.cc.iter().filter(|a| !is_mine(a)).cloned());
    }
    let mut seen: Vec<String> = Vec::new();
    let mut unique = |list: &mut Vec<Address>| {
        list.retain(|a| {
            let email = a.email.to_lowercase();
            let new = !seen.contains(&email);
            seen.push(email);
            new
        });
    };
    unique(&mut to);
    unique(&mut cc);
    (to, cc)
}

/// The original as it goes under a reply or in a forward. `when` is its date, already written
/// the way the user reads dates.
fn quote(m: &MessageRow, mode: DraftMode, when: &str, html: &str) -> String {
    let from = m.from.as_ref().map(shown).unwrap_or_default();
    if mode == DraftMode::Forward {
        let cc = if m.cc.is_empty() {
            String::new()
        } else {
            format!("Cc: {}<br>", shown_list(&m.cc))
        };
        return format!(
            "<div>---------- Messaggio inoltrato ----------<br>Da: {from}<br>Data: {}<br>\
             Oggetto: {}<br>A: {}<br>{cc}<br></div>{html}",
            escape(when),
            escape(&m.subject),
            shown_list(&m.to),
        );
    }
    format!(
        "<div>Il {} {from} ha scritto:<br></div><blockquote style=\"margin:0 0 0 0.8ex;\
         border-left:1px solid #cccccc;padding-left:1ex\">{html}</blockquote>",
        escape(when)
    )
}

/// The start of a message: an empty line, then the signature.
fn with_signature(signature: Option<&SignatureRow>) -> String {
    match signature {
        Some(s) => format!(
            "<p></p><div data-signature=\"{}\">{}</div>",
            s.id, s.body_html
        ),
        None => "<p></p>".to_owned(),
    }
}

/// A message to write, not saved yet: new, or from another one (`source`).
pub(crate) async fn prepare(
    state: &AppState,
    mode: DraftMode,
    source: Option<i64>,
    account: Option<i64>,
    to: Vec<Address>,
    when: &str,
) -> CommandResult<DraftRow> {
    let store = state.store()?.clone();
    let source = match source {
        Some(id) => Some(
            store
                .read(move |c| mail::get_message(c, id))
                .await?
                .ok_or_else(|| not_found("message"))?,
        ),
        None => None,
    };
    let mut draft = DraftRow {
        mode: mode.as_str().into(),
        to,
        ..DraftRow::default()
    };
    if let Some(m) = &source {
        let html = match stored_body(state, m).await {
            Ok(b) => b.html_safe.unwrap_or_default(),
            // Without network the start of the text is better than no reply at all.
            Err(e) => {
                tracing::debug!(error = %e, "quoting without the body");
                text_to_html(&m.snippet)
            }
        };
        draft.source_message_id = Some(m.id);
        draft.quote_html = quote(m, mode, when, &html);
        if mode == DraftMode::Forward {
            draft.subject = prefixed(&m.subject, "Fwd:", &["fwd:", "fw:", "i:"]);
            draft.attachments = m
                .attachments
                .iter()
                .filter(|a| !a.is_inline)
                .map(|a| File {
                    key: format!("att-{}", a.id),
                    attachment_id: Some(a.id),
                    filename: display_filename(a.filename.as_deref(), &a.mime_type),
                    mime: a.mime_type.clone(),
                    size: a.size_bytes.unwrap_or(0),
                })
                .collect();
        } else {
            draft.subject = prefixed(&m.subject, "Re:", &["re:", "r:"]);
        }
    }
    store
        .read(move |c| {
            let accounts = mail::list_accounts(c)?;
            let wanted = account.or_else(|| source.as_ref().map(|m| m.account_id));
            let mut senders = accounts.iter().filter(|a| a.services.mail);
            let Some(from) = senders
                .clone()
                .find(|a| Some(a.id) == wanted)
                .or_else(|| senders.next())
            else {
                return Ok(None);
            };
            draft.account_id = from.id;
            if let Some(m) = &source
                && mode != DraftMode::Forward
            {
                let mine: Vec<String> = accounts.iter().map(|a| a.email.clone()).collect();
                (draft.to, draft.cc) = recipients(m, mode, &mine);
            }
            draft.signature_id = if mode == DraftMode::New {
                from.signature_new
            } else {
                from.signature_reply
            };
            let signatures = repo::list_signatures(c)?;
            draft.body_html =
                with_signature(signatures.iter().find(|s| Some(s.id) == draft.signature_id));
            Ok(Some(draft))
        })
        .await?
        .ok_or_else(|| CommandError::new(ErrorKind::AccountUnavailable, "no account"))
}

/// Starts a message: new, or from another one (`source`).
#[tauri::command]
#[specta::specta]
pub async fn create_draft(
    state: State<'_, AppState>,
    mode: DraftMode,
    source: Option<Id>,
    account: Option<Id>,
    to: Vec<Address>,
    when: String,
) -> CommandResult<Draft> {
    let (source, account) = (source.map(|s| s.0), account.map(|a| a.0));
    let draft = prepare(&state, mode, source, account, to, &when).await?;
    let row = state
        .store()?
        .write(move |tx| {
            let id = repo::insert_draft(tx, &draft)?;
            repo::get_draft(tx, id)
        })
        .await?
        .ok_or_else(|| not_found("draft"))?;
    Ok(row.into())
}

/// The draft shown by a message of the Drafts folder.
pub(crate) async fn open_draft(state: &AppState, message: i64) -> CommandResult<DraftRow> {
    let store = state.store()?.clone();
    let row = store
        .read(move |c| mail::get_message(c, message))
        .await?
        .ok_or_else(|| not_found("message"))?;
    let provider = state
        .mail()?
        .provider(row.account_id)
        .ok_or_else(|| CommandError::new(ErrorKind::AccountUnavailable, "account offline"))?;
    let id = provider.interactive().open_draft_message(message).await?;
    let draft = store.read(move |c| repo::get_draft(c, id)).await?;
    draft.ok_or_else(|| not_found("draft"))
}

/// Opens in the editor the draft shown by a message of the Drafts folder.
#[tauri::command]
#[specta::specta]
pub async fn open_draft_message(state: State<'_, AppState>, message: Id) -> CommandResult<Draft> {
    Ok(open_draft(&state, message.0).await?.into())
}

#[tauri::command]
#[specta::specta]
pub async fn get_draft(state: State<'_, AppState>, id: Id) -> CommandResult<Draft> {
    let draft = state
        .store()?
        .read(move |c| repo::get_draft(c, id.0))
        .await?;
    Ok(draft.ok_or_else(|| not_found("draft"))?.into())
}

/// The messages being written or waiting to leave, without their text.
#[tauri::command]
#[specta::specta]
pub async fn list_drafts(state: State<'_, AppState>) -> CommandResult<Vec<Draft>> {
    let rows = state.store()?.read(repo::list_drafts).await?;
    Ok(rows
        .into_iter()
        .map(|mut d| {
            d.body_html.clear();
            d.quote_html.clear();
            d.into()
        })
        .collect())
}

/// Saves the text and, after a pause, uploads it to Gmail.
#[tauri::command]
#[specta::specta]
pub async fn save_draft(state: State<'_, AppState>, draft: DraftInput) -> CommandResult<()> {
    let saved = state
        .store()?
        .write(move |tx| {
            let Some(old) = repo::get_draft(tx, draft.id.0)? else {
                return Ok(None);
            };
            let row = DraftRow {
                account_id: draft.account_id.0,
                to: draft.to,
                cc: draft.cc,
                bcc: draft.bcc,
                subject: draft.subject,
                body_html: draft.body_html,
                quote_html: if draft.keep_quote {
                    old.quote_html.clone()
                } else {
                    String::new()
                },
                attachments: draft.attachments.into_iter().map(Into::into).collect(),
                signature_id: draft.signature_id.map(|s| s.0),
                follow_up_days: draft.follow_up_days.filter(|d| (1..=365).contains(d)),
                ..old.clone()
            };
            if !repo::update_draft(tx, &row)? {
                return Ok(Some(false));
            }
            if row.account_id != old.account_id {
                // It moves to the other mailbox: the copy in the old one goes away.
                ops::cancel_draft_upload(tx, row.id)?;
                if let Some(remote) = old.remote_draft_id {
                    let delete = ops::Payload::DeleteDraft { remote };
                    ops::enqueue(tx, old.account_id, &delete, 0)?;
                }
                repo::set_draft_remote(tx, row.id, None, None)?;
            }
            queue_upload(tx, &row)?;
            Ok(Some(true))
        })
        .await?;
    match saved {
        None => Err(not_found("draft")),
        Some(false) => Err(invalid("the message is being sent")),
        Some(true) => {
            flush(&state);
            Ok(())
        }
    }
}

pub(crate) fn queue_upload(
    tx: &flymail_store::rusqlite::Transaction<'_>,
    row: &DraftRow,
) -> Result<(), flymail_store::StoreError> {
    let size: i64 = row.attachments.iter().map(|a| a.size).sum::<i64>()
        + i64::try_from(row.body_html.len()).unwrap_or(0);
    let delay = if size > HEAVY {
        UPLOAD_DELAY_HEAVY
    } else {
        UPLOAD_DELAY
    };
    ops::enqueue_draft_upload(tx, row.account_id, row.id, now_ms() + delay)?;
    Ok(())
}

/// Deletes a draft, here and on Gmail.
#[tauri::command]
#[specta::specta]
pub async fn discard_draft(state: State<'_, AppState>, id: Id) -> CommandResult<()> {
    discard(&state, id.0).await
}

pub(crate) async fn discard(state: &AppState, id: i64) -> CommandResult<()> {
    let done = state
        .store()?
        .write(move |tx| {
            let Some(d) = repo::get_draft(tx, id)? else {
                return Ok(true);
            };
            if matches!(d.state.as_str(), "queued" | "sending") && !ops::cancel_send(tx, id)? {
                return Ok(false);
            }
            ops::cancel_draft_upload(tx, id)?;
            if let Some(remote) = d.remote_draft_id {
                ops::enqueue(tx, d.account_id, &ops::Payload::DeleteDraft { remote }, 0)?;
            }
            repo::delete_draft(tx, id)?;
            Ok(true)
        })
        .await?;
    if !done {
        return Err(invalid("the message is being sent"));
    }
    flush(state);
    Ok(())
}

/// A moment, in milliseconds since the epoch.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, Type)]
#[serde(transparent)]
pub struct Millis(#[specta(type = Number)] pub i64);

/// Sends a draft: at `at` (milliseconds), or after the time to undo. Returns when it leaves.
#[tauri::command]
#[specta::specta]
pub async fn send_draft(
    state: State<'_, AppState>,
    id: Id,
    at: Option<Millis>,
) -> CommandResult<Millis> {
    let id = id.0;
    let draft = state
        .store()?
        .read(move |c| repo::get_draft(c, id))
        .await?
        .ok_or_else(|| not_found("draft"))?;
    let when = send(&state, draft, at.map_or(0, |a| a.0), false).await?;
    Ok(Millis(when))
}

/// Why a message cannot leave, if anything stops it.
pub(crate) fn sendable(draft: &DraftRow) -> CommandResult<()> {
    if !matches!(draft.state.as_str(), "editing" | "failed") {
        return Err(invalid("already sent"));
    }
    let everyone = || draft.to.iter().chain(&draft.cc).chain(&draft.bcc);
    if everyone().next().is_none() {
        return Err(invalid("no recipients"));
    }
    if let Some(bad) = everyone().find(|a| !mime::valid_address(&a.email)) {
        return Err(invalid(&format!("invalid address: {}", bad.email)));
    }
    if draft.attachments.iter().map(|a| a.size).sum::<i64>() > MAX_ATTACHMENTS {
        return Err(CommandError::new(
            ErrorKind::TooLarge,
            "more than 25 MB of attachments",
        ));
    }
    Ok(())
}

/// Queues a draft, to leave at `at` but not before the time to undo. It is refused if the
/// draft is no longer the one given: what leaves is what was seen.
pub(crate) async fn send(
    state: &AppState,
    draft: DraftRow,
    at: i64,
    by_agent: bool,
) -> CommandResult<i64> {
    sendable(&draft)?;
    let id = draft.id;
    let when = state
        .store()?
        .write(move |tx| {
            if repo::get_draft(tx, id)?.is_none_or(|now| !same(&now, &draft)) {
                return Ok(None);
            }
            let undo = flymail_store::settings::load(tx)?.compose.undo_seconds;
            let when = at.max(now_ms() + i64::from(undo) * 1000);
            let sender = mail::get_account(tx, draft.account_id)?
                .map(|a| a.email)
                .unwrap_or_default();
            ops::cancel_draft_upload(tx, id)?;
            repo::set_draft_state(tx, id, "queued", Some(when), None)?;
            let send = ops::Payload::Send {
                draft: id,
                message_id: mime::message_id(&sender),
                started: None,
            };
            let op = ops::enqueue(tx, draft.account_id, &send, when)?;
            if by_agent {
                ops::mark_agent(tx, &[op])?;
            }
            Ok(Some(when))
        })
        .await?
        .ok_or_else(|| invalid("the draft has changed in the meantime"))?;
    flush(state);
    Ok(when)
}

/// The same message, whatever happened to its copies on the server.
fn same(a: &DraftRow, b: &DraftRow) -> bool {
    a.account_id == b.account_id
        && (&a.to, &a.cc, &a.bcc) == (&b.to, &b.cc, &b.bcc)
        && a.subject == b.subject
        && a.body_html == b.body_html
        && a.quote_html == b.quote_html
        && a.attachments == b.attachments
        && a.state == b.state
}

/// How a request to leave a mailing list ended.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    tag = "outcome"
)]
pub enum Unsubscribed {
    Done,
    /// The message that asks for it is leaving.
    Sending {
        draft: Id,
    },
    /// The user has to finish on this page.
    Page {
        url: String,
    },
    /// The site did not take the request; there may be a page to try.
    Refused {
        page: Option<String>,
    },
}

/// Asks the sender of a message to write no more, the way it says to (`Message::unsubscribe`).
#[tauri::command]
#[specta::specta]
pub async fn unsubscribe(state: State<'_, AppState>, message: Id) -> CommandResult<Unsubscribed> {
    let m = state
        .store()?
        .read(move |c| mail::get_message(c, message.0))
        .await?
        .ok_or_else(|| not_found("message"))?;
    let header = m.list_unsubscribe.as_deref().unwrap_or_default();
    let mut ways = ways(header, m.one_click_unsubscribe).into_iter();
    let first = ways
        .next()
        .ok_or_else(|| not_found("a way to unsubscribe"))?;
    match first {
        Way::Page(url) => Ok(Unsubscribed::Page { url: url.into() }),
        Way::OneClick(url) => match unsubscribe::one_click(&Untrusted::new(), url).await {
            Posted::Done => Ok(Unsubscribed::Done),
            Posted::Failed => Err(CommandError::new(ErrorKind::Network, "no answer")),
            Posted::Refused => Ok(Unsubscribed::Refused {
                page: ways.find_map(|w| match w {
                    Way::Page(url) => Some(url.into()),
                    _ => None,
                }),
            }),
        },
        Way::Mail { to, subject, body } => {
            let draft = DraftRow {
                account_id: m.account_id,
                mode: DraftMode::New.as_str().into(),
                to: vec![Address {
                    name: None,
                    email: to,
                }],
                subject,
                body_html: text_to_html(&body),
                ..DraftRow::default()
            };
            let row = state
                .store()?
                .write(move |tx| {
                    let id = repo::insert_draft(tx, &draft)?;
                    repo::get_draft(tx, id)
                })
                .await?
                .ok_or_else(|| not_found("draft"))?;
            let id = row.id;
            send(&state, row, 0, false).await?;
            Ok(Unsubscribed::Sending { draft: Id(id) })
        }
    }
}

/// Takes back a message that has not left yet. False if it is too late.
#[tauri::command]
#[specta::specta]
pub async fn cancel_send(state: State<'_, AppState>, id: Id) -> CommandResult<bool> {
    let id = id.0;
    let cancelled = state
        .store()?
        .write(move |tx| {
            if !ops::cancel_send(tx, id)? {
                return Ok(false);
            }
            repo::set_draft_state(tx, id, "editing", None, None)?;
            if let Some(d) = repo::get_draft(tx, id)? {
                queue_upload(tx, &d)?;
            }
            Ok(true)
        })
        .await?;
    flush(&state);
    Ok(cancelled)
}

/// Stores a file to attach (`data` in base64).
#[tauri::command]
#[specta::specta]
pub async fn add_draft_file(
    state: State<'_, AppState>,
    filename: String,
    mime: String,
    data: String,
) -> CommandResult<DraftFile> {
    let bytes = BASE64
        .decode(data)
        .map_err(|_| invalid("the file is not base64"))?;
    keep_file(&state, &filename, mime, bytes).await
}

/// Keeps a file for a draft.
pub(crate) async fn keep_file(
    state: &AppState,
    filename: &str,
    mime: String,
    bytes: Vec<u8>,
) -> CommandResult<DraftFile> {
    let size = i64::try_from(bytes.len()).unwrap_or(i64::MAX);
    if size > MAX_ATTACHMENTS {
        return Err(CommandError::new(ErrorKind::TooLarge, "more than 25 MB"));
    }
    let mime = if mime.contains('/') && mime.is_ascii() {
        mime
    } else {
        "application/octet-stream".to_owned()
    };
    let key = mime::random_id();
    let stored = key.clone();
    state
        .store()?
        .write(move |tx| repo::put_blob(tx, &stored, &bytes))
        .await?;
    Ok(DraftFile {
        key,
        attachment_id: None,
        filename: display_filename(Some(filename), &mime),
        mime,
        size,
    })
}

/// Addresses for the recipient fields, the most used first.
#[tauri::command]
#[specta::specta]
pub async fn suggest_addresses(
    state: State<'_, AppState>,
    text: String,
) -> CommandResult<Vec<Address>> {
    Ok(state
        .store()?
        .read(move |c| repo::suggest_addresses(c, &text, 8))
        .await?)
}

// ---------------------------------------------------------------------------------------------
// Signatures and templates

#[tauri::command]
#[specta::specta]
pub async fn list_signatures(state: State<'_, AppState>) -> CommandResult<Vec<Signature>> {
    let rows = state.store()?.read(repo::list_signatures).await?;
    Ok(rows
        .into_iter()
        .map(|s| Signature {
            id: Id(s.id),
            name: s.name,
            body_html: s.body_html,
            above_quote: s.above_quote,
        })
        .collect())
}

/// Creates or updates a signature. Returns its id.
#[tauri::command]
#[specta::specta]
pub async fn save_signature(state: State<'_, AppState>, signature: Signature) -> CommandResult<Id> {
    if signature.name.trim().is_empty() {
        return Err(invalid("a signature needs a name"));
    }
    let row = SignatureRow {
        id: signature.id.0,
        name: signature.name.trim().to_owned(),
        body_html: signature.body_html,
        above_quote: signature.above_quote,
    };
    let id = state
        .store()?
        .write(move |tx| repo::save_signature(tx, &row))
        .await?;
    Ok(Id(id))
}

#[tauri::command]
#[specta::specta]
pub async fn delete_signature(state: State<'_, AppState>, id: Id) -> CommandResult<()> {
    state
        .store()?
        .write(move |tx| repo::delete_signature(tx, id.0))
        .await?;
    Ok(())
}

/// The signatures an account uses for new messages and for replies.
#[tauri::command]
#[specta::specta]
pub async fn set_account_signatures(
    state: State<'_, AppState>,
    account: Id,
    for_new: Option<Id>,
    for_reply: Option<Id>,
) -> CommandResult<()> {
    state
        .store()?
        .write(move |tx| {
            repo::set_account_signatures(
                tx,
                account.0,
                for_new.map(|i| i.0),
                for_reply.map(|i| i.0),
            )
        })
        .await?;
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub async fn list_templates(state: State<'_, AppState>) -> CommandResult<Vec<Template>> {
    let rows = state.store()?.read(repo::list_templates).await?;
    Ok(rows
        .into_iter()
        .map(|t| Template {
            id: Id(t.id),
            name: t.name,
            subject: t.subject,
            body_html: t.body_html,
            attachments: t.attachments.into_iter().map(Into::into).collect(),
            account_id: t.account_id.map(Id),
        })
        .collect())
}

/// Creates or updates a template. Returns its id.
#[tauri::command]
#[specta::specta]
pub async fn save_template(state: State<'_, AppState>, template: Template) -> CommandResult<Id> {
    if template.name.trim().is_empty() {
        return Err(invalid("a template needs a name"));
    }
    let row = TemplateRow {
        id: template.id.0,
        name: template.name.trim().to_owned(),
        subject: template.subject,
        body_html: template.body_html,
        attachments: template.attachments.into_iter().map(Into::into).collect(),
        account_id: template.account_id.map(|a| a.0),
    };
    let id = state
        .store()?
        .write(move |tx| repo::save_template(tx, &row))
        .await?;
    Ok(Id(id))
}

#[tauri::command]
#[specta::specta]
pub async fn delete_template(state: State<'_, AppState>, id: Id) -> CommandResult<()> {
    state
        .store()?
        .write(move |tx| repo::delete_template(tx, id.0))
        .await?;
    Ok(())
}

/// Keeps the most used templates first.
#[tauri::command]
#[specta::specta]
pub async fn template_used(state: State<'_, AppState>, id: Id) -> CommandResult<()> {
    state
        .store()?
        .write(move |tx| repo::note_template_used(tx, id.0))
        .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use flymail_core::mail::{Category, CategorySource};

    fn addr(email: &str) -> Address {
        Address {
            name: None,
            email: email.into(),
        }
    }

    fn message(from: &str, to: &[&str], cc: &[&str]) -> MessageRow {
        MessageRow {
            id: 1,
            account_id: 1,
            thread_id: 1,
            remote_id: None,
            subject: "Esame <1>".into(),
            from: Some(addr(from)),
            to: to.iter().map(|a| addr(a)).collect(),
            cc: cc.iter().map(|a| addr(a)).collect(),
            reply_to: vec![],
            sent_at: None,
            received_at: 0,
            snippet: String::new(),
            is_read: true,
            is_starred: false,
            is_draft: false,
            has_calendar_invite: false,
            list_unsubscribe: None,
            one_click_unsubscribe: false,
            category: Category::People,
            category_source: CategorySource::Heuristic,
            category_reason: None,
            body_state: "none".into(),
            attachments: vec![],
        }
    }

    fn emails(list: &[Address]) -> Vec<&str> {
        list.iter().map(|a| a.email.as_str()).collect()
    }

    #[test]
    fn replies_go_to_the_right_people() {
        let mine = [
            "me@gmail.com".to_owned(),
            "io@studenti.polito.it".to_owned(),
        ];
        let m = message(
            "anna@x.it",
            &["ME@gmail.com", "luca@x.it"],
            &["prof@x.it", "anna@x.it", "io@studenti.polito.it"],
        );
        let (to, cc) = recipients(&m, DraftMode::Reply, &mine);
        assert_eq!((emails(&to), emails(&cc)), (vec!["anna@x.it"], vec![]));
        let (to, cc) = recipients(&m, DraftMode::ReplyAll, &mine);
        assert_eq!(emails(&to), ["anna@x.it"]);
        assert_eq!(emails(&cc), ["luca@x.it", "prof@x.it"]);
        // Answering one's own message continues towards the others.
        let sent = message("me@gmail.com", &["anna@x.it"], &["prof@x.it"]);
        let (to, cc) = recipients(&sent, DraftMode::ReplyAll, &mine);
        assert_eq!(
            (emails(&to), emails(&cc)),
            (vec!["anna@x.it"], vec!["prof@x.it"])
        );
        // `Reply-To` wins over `From`.
        let mut list = message("anna@x.it", &["lista@x.it"], &[]);
        list.reply_to = vec![addr("lista@x.it")];
        let (to, cc) = recipients(&list, DraftMode::ReplyAll, &mine);
        assert_eq!((emails(&to), emails(&cc)), (vec!["lista@x.it"], vec![]));
    }

    #[test]
    fn subjects_and_quotes() {
        assert_eq!(prefixed("Esame", "Re:", &["re:", "r:"]), "Re: Esame");
        assert_eq!(prefixed("RE: Esame", "Re:", &["re:", "r:"]), "RE: Esame");
        let m = message("anna@x.it", &["me@gmail.com"], &[]);
        let q = quote(&m, DraftMode::Forward, "24 dic", "<p>x</p>");
        assert!(q.contains("Oggetto: Esame &lt;1&gt;") && q.ends_with("<p>x</p>"));
        let q = quote(&m, DraftMode::Reply, "24 dic", "<p>x</p>");
        assert!(q.contains("Il 24 dic anna@x.it ha scritto:"));
    }
}
