//! Reading mail from the local cache (`docs/ARCHITECTURE.md` §4.5): lists come from SQLite
//! only; bodies and attachments are downloaded on first use.

use std::borrow::Cow;
use std::sync::Arc;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use flymail_core::mail::{Address, AttachmentKind, Category, CategorySource, Services};
use flymail_core::settings::RemoteImages;
use flymail_mail::sanitize::without_trackers;
use flymail_mail::unsubscribe::{Way, ways};
use flymail_store::lessons;
use flymail_store::mail::{self as repo, AttachmentRow, MessageRow, ThreadQuery, ThreadRow};
use flymail_store::search::Search;
use serde::{Deserialize, Serialize};
use specta::Type;
use specta_typescript::Number;
use tauri::{AppHandle, State};
#[cfg(desktop)]
use tauri_plugin_dialog::DialogExt;

use crate::error::{CommandError, CommandResult, ErrorKind};
use crate::state::AppState;
use crate::sync::SyncProgress;

/// A database id. JavaScript numbers hold ids exactly up to 2^53.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Type)]
#[serde(transparent)]
pub struct Id(#[specta(type = Number)] pub i64);

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Account {
    pub id: Id,
    pub provider: String,
    pub email: String,
    pub display_name: String,
    pub label: String,
    /// `palette:<id>` or `oklch(L C H)` (`docs/UI_SPEC.md` §2.2).
    pub color: String,
    /// `syncing`, `ok`, `offline`, `error` or `auth_required`.
    pub status: String,
    pub status_detail: Option<String>,
    /// Signatures for new messages and for replies and forwards.
    pub signature_new: Option<Id>,
    pub signature_reply: Option<Id>,
    /// A server of this account uses the legacy TLS mode.
    pub legacy: bool,
    /// `auto`, `letter`, `photo` or `icon:<name>`.
    pub icon: String,
    /// Pictures as `data:` URLs: the user's own, and the provider's (Google, iCloud).
    pub photo: Option<String>,
    pub provider_photo: Option<String>,
    /// What the user wants of this account.
    pub services: Services,
}

fn data_url(webp: &[u8]) -> String {
    format!("data:image/webp;base64,{}", BASE64.encode(webp))
}

impl From<repo::AccountRow> for Account {
    fn from(a: repo::AccountRow) -> Self {
        Self {
            id: Id(a.id),
            provider: a.provider,
            email: a.email,
            display_name: a.display_name,
            label: a.label,
            color: a.color,
            status: a.status,
            status_detail: a.status_detail,
            signature_new: a.signature_new.map(Id),
            signature_reply: a.signature_reply.map(Id),
            legacy: a.legacy,
            icon: a.icon,
            photo: a.photo.as_deref().map(data_url),
            provider_photo: a.provider_photo.as_deref().map(data_url),
            services: a.services,
        }
    }
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Folder {
    pub id: Id,
    pub account_id: Id,
    pub remote_id: String,
    pub name: String,
    /// `inbox`, `sent`, `drafts`, `trash`, `spam`, `starred`, `important`, `all` or `custom`.
    pub role: String,
    pub color: Option<String>,
    pub hidden: bool,
    #[specta(type = Number)]
    pub total: i64,
    #[specta(type = Number)]
    pub unread: i64,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct AttachmentPreview {
    pub name: String,
    pub kind: AttachmentKind,
    #[specta(type = Number)]
    pub size: i64,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
#[allow(
    clippy::struct_excessive_bools,
    reason = "each one shows something of its own"
)]
pub struct Thread {
    pub id: Id,
    pub account_id: Id,
    pub subject: String,
    pub snippet: String,
    pub participants: Vec<Address>,
    /// Milliseconds since the epoch.
    #[specta(type = Number)]
    pub last_message_at: i64,
    pub message_count: u32,
    pub unread_count: u32,
    pub starred: bool,
    pub has_invite: bool,
    pub attachment_count: u32,
    pub attachments: Vec<AttachmentPreview>,
    pub category: Category,
    /// "Ricorda dopo": when it comes back to the inbox, or came back if `reminded`.
    #[specta(type = Option<Number>)]
    pub snoozed_until: Option<i64>,
    pub reminded: bool,
    /// The reminder is about an answer: until then the conversation stays where it is, and
    /// `reminded` means that nobody answered.
    pub waiting_reply: bool,
}

fn count(n: i64) -> u32 {
    u32::try_from(n.max(0)).unwrap_or(u32::MAX)
}

impl From<ThreadRow> for Thread {
    fn from(t: ThreadRow) -> Self {
        Self {
            id: Id(t.id),
            account_id: Id(t.account_id),
            subject: t.subject,
            snippet: t.snippet,
            participants: t.participants,
            last_message_at: t.last_message_at,
            message_count: count(t.message_count),
            unread_count: count(t.unread_count),
            starred: t.starred,
            has_invite: t.has_invite,
            attachment_count: count(t.attachment_count),
            attachments: t
                .attachment_preview
                .into_iter()
                .map(|a| AttachmentPreview {
                    name: a.name,
                    kind: a.kind,
                    size: a.size,
                })
                .collect(),
            category: t.category,
            snoozed_until: t.snoozed_until,
            reminded: t.snooze_returned,
            waiting_reply: t.waiting_reply,
        }
    }
}

#[derive(Debug, Clone, Copy, Deserialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum QuickFilter {
    All,
    Unread,
    Read,
    Attachments,
}

#[derive(Debug, Clone, Copy, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Cursor {
    #[specta(type = Number)]
    pub at: i64,
    pub id: Id,
}

#[derive(Debug, Clone, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ThreadListQuery {
    /// Threads in any of these folders (the unified inbox passes every inbox).
    pub folders: Vec<Id>,
    pub category: Option<Category>,
    pub filter: QuickFilter,
    /// Keyset pagination: the last thread of the previous page.
    pub after: Option<Cursor>,
    pub limit: u32,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CategoryCount {
    pub category: Category,
    pub total: u32,
    pub unread: u32,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Attachment {
    pub id: Id,
    pub message_id: Id,
    pub filename: String,
    pub mime_type: String,
    #[specta(type = Option<Number>)]
    pub size: Option<i64>,
    pub content_id: Option<String>,
    pub is_inline: bool,
    pub kind: AttachmentKind,
}

impl From<AttachmentRow> for Attachment {
    fn from(a: AttachmentRow) -> Self {
        Self {
            id: Id(a.id),
            message_id: Id(a.message_id),
            filename: display_filename(a.filename.as_deref(), &a.mime_type),
            mime_type: a.mime_type,
            size: a.size_bytes,
            content_id: a.content_id,
            is_inline: a.is_inline,
            kind: a.kind,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum UnsubscribeWay {
    /// A request to the site of the sender, without opening it.
    OneClick,
    /// A message to an address.
    Mail,
    /// A page to open in the browser.
    Page,
}

/// How to leave the mailing list of a message.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Unsubscribe {
    pub way: UnsubscribeWay,
    /// The site, or the address of the message.
    pub to: String,
}

impl From<Way> for Unsubscribe {
    fn from(w: Way) -> Self {
        let host = |u: &url::Url| u.host_str().unwrap_or_default().to_owned();
        match &w {
            Way::OneClick(u) => Self {
                way: UnsubscribeWay::OneClick,
                to: host(u),
            },
            Way::Mail { to, .. } => Self {
                way: UnsubscribeWay::Mail,
                to: to.clone(),
            },
            Way::Page(u) => Self {
                way: UnsubscribeWay::Page,
                to: host(u),
            },
        }
    }
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
#[allow(clippy::struct_excessive_bools, reason = "mirrors the message flags")]
pub struct Message {
    pub id: Id,
    pub account_id: Id,
    pub thread_id: Id,
    pub subject: String,
    pub from: Option<Address>,
    pub to: Vec<Address>,
    pub cc: Vec<Address>,
    pub reply_to: Vec<Address>,
    #[specta(type = Number)]
    pub received_at: i64,
    pub snippet: String,
    pub is_read: bool,
    pub is_starred: bool,
    pub is_draft: bool,
    pub has_calendar_invite: bool,
    pub unsubscribe: Option<Unsubscribe>,
    pub category: Category,
    pub category_source: CategorySource,
    /// Why the classifier chose the category, e.g. `heuristic:list-unsubscribe`.
    pub category_reason: Option<String>,
    pub attachments: Vec<Attachment>,
}

impl From<MessageRow> for Message {
    fn from(m: MessageRow) -> Self {
        Self {
            id: Id(m.id),
            account_id: Id(m.account_id),
            thread_id: Id(m.thread_id),
            subject: m.subject,
            from: m.from,
            to: m.to,
            cc: m.cc,
            reply_to: m.reply_to,
            received_at: m.received_at,
            snippet: m.snippet,
            is_read: m.is_read,
            is_starred: m.is_starred,
            is_draft: m.is_draft,
            has_calendar_invite: m.has_calendar_invite,
            unsubscribe: m
                .list_unsubscribe
                .and_then(|h| ways(&h, m.one_click_unsubscribe).into_iter().next())
                .map(Into::into),
            category: m.category,
            category_source: m.category_source,
            category_reason: m.category_reason,
            attachments: m.attachments.into_iter().map(Into::into).collect(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ThreadDetail {
    pub thread: Thread,
    /// Oldest first.
    pub messages: Vec<Message>,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct MessageBody {
    /// Sanitized HTML, image sources already pointing at the app's own protocols (or
    /// replaced by a transparent pixel while remote images are blocked).
    pub html: String,
    /// The body was plain text: the reader can use the app's colors and font.
    pub plain: bool,
    pub remote_images: u32,
    pub images_shown: bool,
    pub trackers_blocked: u32,
}

#[derive(Debug, Clone, Copy, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum ImageScope {
    /// This message, until the app restarts.
    Once,
    /// Always for this sender.
    Sender,
    /// Always for the sender's domain.
    Domain,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    tag = "outcome"
)]
pub enum SaveOutcome {
    Saved {
        path: String,
    },
    Cancelled,
    /// Not saved: the file is (or hides) a program. Saving again with `force` writes it.
    Suspicious {
        reason: String,
    },
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SaveAllOutcome {
    pub cancelled: bool,
    pub saved: u32,
    /// Files left out because they are (or hide) programs.
    pub skipped: Vec<String>,
}

// ---------------------------------------------------------------------------------------------
// Commands

#[tauri::command]
#[specta::specta]
pub async fn list_accounts(state: State<'_, AppState>) -> CommandResult<Vec<Account>> {
    let store = state.store()?.clone();
    let rows = store.read(repo::list_accounts).await?;
    Ok(rows.into_iter().map(Into::into).collect())
}

#[tauri::command]
#[specta::specta]
pub async fn list_folders(state: State<'_, AppState>) -> CommandResult<Vec<Folder>> {
    let store = state.store()?.clone();
    let rows = store.read(repo::list_folders).await?;
    Ok(rows
        .into_iter()
        .map(|f| Folder {
            id: Id(f.id),
            account_id: Id(f.account_id),
            remote_id: f.remote_id,
            name: f.name,
            role: f.role.unwrap_or_else(|| "custom".into()),
            color: f.color,
            hidden: f.hidden,
            total: f.total,
            unread: f.unread,
        })
        .collect())
}

#[tauri::command]
#[specta::specta]
pub async fn list_threads(
    state: State<'_, AppState>,
    query: ThreadListQuery,
) -> CommandResult<Vec<Thread>> {
    let store = state.store()?.clone();
    let q = ThreadQuery {
        folders: query.folders.iter().map(|f| f.0).collect(),
        category: query.category,
        unread_only: query.filter == QuickFilter::Unread,
        read_only: query.filter == QuickFilter::Read,
        attachments_only: query.filter == QuickFilter::Attachments,
        before: query.after.map(|c| (c.at, c.id.0)),
        limit: query.limit.clamp(1, 10_000),
    };
    if q.folders.is_empty() {
        return Ok(Vec::new());
    }
    let rows = store.read(move |c| repo::list_threads(c, &q)).await?;
    Ok(rows.into_iter().map(Into::into).collect())
}

#[tauri::command]
#[specta::specta]
pub async fn category_counts(
    state: State<'_, AppState>,
    folders: Vec<Id>,
) -> CommandResult<Vec<CategoryCount>> {
    let store = state.store()?.clone();
    let folders: Vec<i64> = folders.iter().map(|f| f.0).collect();
    let rows = store
        .read(move |c| repo::category_counts(c, &folders))
        .await?;
    Ok(rows
        .into_iter()
        .map(|(category, total, unread)| CategoryCount {
            category,
            total: count(total),
            unread: count(unread),
        })
        .collect())
}

#[tauri::command]
#[specta::specta]
pub async fn get_thread(state: State<'_, AppState>, id: Id) -> CommandResult<ThreadDetail> {
    let store = state.store()?.clone();
    let (thread, messages) = store
        .read(move |c| repo::get_thread(c, id.0))
        .await?
        .ok_or_else(|| CommandError::new(ErrorKind::NotFound, "thread not found"))?;
    Ok(ThreadDetail {
        thread: thread.into(),
        messages: messages.into_iter().map(Into::into).collect(),
    })
}

/// The body from the cache, downloaded first if missing or cleaned by an old sanitizer.
pub async fn stored_body(
    state: &AppState,
    message: &MessageRow,
) -> CommandResult<repo::StoredBody> {
    let store = state.store()?.clone();
    let (id, account) = (message.id, message.account_id);
    let outdated = |b: &repo::StoredBody| {
        b.sanitizer_version < flymail_mail::sanitize::SANITIZER_VERSION || b.html_safe.is_none()
    };
    let mut body = store.read(move |c| repo::get_body(c, id)).await?;
    if body.as_ref().is_none_or(outdated) {
        let loaded = match state.mail()?.provider(account) {
            Some(p) => p.interactive().load_body(id).await.map_err(Into::into),
            None => Err(CommandError::new(
                ErrorKind::AccountUnavailable,
                "account offline",
            )),
        };
        match loaded {
            Ok(()) => body = store.read(move |c| repo::get_body(c, id)).await?,
            // Without network the text as it was cleaned before is better than nothing.
            Err(e) if body.as_ref().is_some_and(|b| b.html_safe.is_some()) => {
                tracing::debug!(error = %e, "showing the body of an old version");
            }
            Err(e) => return Err(e),
        }
    }
    body.ok_or_else(|| CommandError::new(ErrorKind::NotFound, "body not found"))
}

/// The message body, downloaded and sanitized on first use.
#[tauri::command]
#[specta::specta]
pub async fn get_message_body(state: State<'_, AppState>, id: Id) -> CommandResult<MessageBody> {
    let store = state.store()?.clone();
    let message = store
        .read(move |c| repo::get_message(c, id.0))
        .await?
        .ok_or_else(|| CommandError::new(ErrorKind::NotFound, "message not found"))?;
    let body = stored_body(&state, &message).await?;
    let sender = message.from.map(|a| a.email).unwrap_or_default();
    let allowed_once = state
        .images_once
        .lock()
        .map(|s| s.contains(&id.0))
        .unwrap_or(false);
    let (allowed, block_trackers) = store
        .read(move |c| {
            let privacy = flymail_store::settings::load(c)?.privacy;
            let allowed = allowed_once
                || privacy.remote_images == RemoteImages::Allow
                || repo::remote_content_allowed(c, &sender)?;
            Ok((allowed, privacy.block_trackers))
        })
        .await?;
    let plain = body
        .html_safe
        .as_deref()
        .is_some_and(|h| h.starts_with(flymail_mail::sanitize::PLAIN_MARKER));
    let html = body.html_safe.as_deref().unwrap_or_default();
    let html = if allowed && !block_trackers {
        Cow::Borrowed(html)
    } else {
        without_trackers(html)
    };
    let images = i64::try_from(body.remote_images.len()).unwrap_or(i64::MAX);
    Ok(MessageBody {
        html: rewrite_sources(&html, allowed),
        plain,
        // The pictures: a message with only trackers has nothing to load.
        remote_images: count((images - body.trackers_blocked).max(0)),
        images_shown: allowed,
        trackers_blocked: if block_trackers {
            count(body.trackers_blocked)
        } else {
            0
        },
    })
}

/// Allows the remote images of a message: once, or always for its sender or domain.
#[tauri::command]
#[specta::specta]
pub async fn show_remote_images(
    state: State<'_, AppState>,
    message: Id,
    scope: ImageScope,
) -> CommandResult<()> {
    let store = state.store()?.clone();
    if let Ok(mut once) = state.images_once.lock() {
        once.insert(message.0);
    }
    if matches!(scope, ImageScope::Once) {
        return Ok(());
    }
    let row = store
        .read(move |c| repo::get_message(c, message.0))
        .await?
        .ok_or_else(|| CommandError::new(ErrorKind::NotFound, "message not found"))?;
    let Some(from) = row.from else {
        return Ok(());
    };
    let (kind, value) = match scope {
        ImageScope::Domain => ("domain", from.domain().to_owned()),
        _ => ("sender", from.email.clone()),
    };
    if value.is_empty() {
        return Ok(());
    }
    store
        .write(move |tx| repo::allow_remote_content(tx, kind, &value))
        .await?;
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn sync_status(state: State<'_, AppState>) -> CommandResult<Vec<SyncProgress>> {
    Ok(state.mail()?.progress())
}

/// Syncs now (one account, or all).
#[tauri::command]
#[specta::specta]
pub fn sync_now(state: State<'_, AppState>, account: Option<Id>) -> CommandResult<()> {
    state.mail()?.wake(account.map(|a| a.0));
    Ok(())
}

/// Syncs now and waits for the end. Returns the accounts that could not be reached.
#[tauri::command]
#[specta::specta]
pub async fn refresh_mail(
    state: State<'_, AppState>,
    account: Option<Id>,
) -> CommandResult<Vec<Id>> {
    let failed = state.mail()?.refresh(account.map(|a| a.0)).await;
    Ok(failed.into_iter().map(Id).collect())
}

/// Saves an attachment where the user chooses.
#[tauri::command]
#[specta::specta]
pub async fn save_attachment(
    app: AppHandle,
    state: State<'_, AppState>,
    id: Id,
    force: bool,
) -> CommandResult<SaveOutcome> {
    let (att, bytes, name) = checked(&state, id, force).await?;
    let bytes = match bytes {
        Ok(b) => b,
        Err(reason) => return Ok(SaveOutcome::Suspicious { reason }),
    };
    Ok(match keep(&app, &name, &att.mime_type, &bytes).await? {
        Some(path) => SaveOutcome::Saved { path },
        None => SaveOutcome::Cancelled,
    })
}

/// An attachment with its name; instead of the content, why it looks dangerous.
pub(crate) async fn checked(
    state: &AppState,
    id: Id,
    force: bool,
) -> CommandResult<(AttachmentRow, Result<Arc<Vec<u8>>, String>, String)> {
    let att = state
        .store()?
        .read(move |c| repo::get_attachment(c, id.0))
        .await?
        .ok_or_else(|| CommandError::new(ErrorKind::NotFound, "attachment not found"))?;
    let bytes = attachment_bytes(state, &att).await?;
    let name = display_filename(att.filename.as_deref(), &att.mime_type);
    let bytes = match executable_reason(&att, &bytes) {
        Some(reason) if !force => Err(reason),
        _ => Ok(bytes),
    };
    Ok((att, bytes, name))
}

/// Writes a file where the user chooses. `None` if they gave up.
#[cfg(desktop)]
pub(crate) async fn keep(
    app: &AppHandle,
    name: &str,
    _mime: &str,
    bytes: &[u8],
) -> CommandResult<Option<String>> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.dialog()
        .file()
        .set_file_name(name)
        .save_file(move |path| {
            let _ = tx.send(path);
        });
    let Some(path) = rx.await.ok().flatten() else {
        return Ok(None);
    };
    let path = path
        .into_path()
        .map_err(|e| CommandError::new(ErrorKind::Invalid, e.to_string()))?;
    write_file(&path, bytes).await?;
    Ok(Some(path.display().to_string()))
}

/// On a phone files go among the downloads, without asking.
#[cfg(mobile)]
pub(crate) async fn keep(
    _app: &AppHandle,
    name: &str,
    mime: &str,
    bytes: &[u8],
) -> CommandResult<Option<String>> {
    let system = |e: String| CommandError::new(ErrorKind::System, e);
    let path = crate::phone::shared_dir().map_err(system)?.join(name);
    write_file(&path, bytes).await?;
    let saved = crate::phone::save(&path, name, mime).map_err(system);
    let _ = tokio::fs::remove_file(&path).await;
    saved.map(Some)
}

/// Saves every attachment of a message (not inline images) into a folder the user picks.
/// Programs and disguised programs are left out.
#[tauri::command]
#[specta::specta]
pub async fn save_all_attachments(
    app: AppHandle,
    state: State<'_, AppState>,
    message: Id,
) -> CommandResult<SaveAllOutcome> {
    let store = state.store()?.clone();
    let atts: Vec<AttachmentRow> = store
        .read(move |c| repo::attachments_of(c, message.0))
        .await?
        .into_iter()
        .filter(|a| !a.is_inline)
        .collect();
    #[cfg(mobile)]
    return all_to_downloads(&app, &state, atts).await;
    #[cfg(desktop)]
    all_to_folder(&app, &state, atts).await
}

#[cfg(mobile)]
async fn all_to_downloads(
    app: &AppHandle,
    state: &AppState,
    atts: Vec<AttachmentRow>,
) -> CommandResult<SaveAllOutcome> {
    let mut done = SaveAllOutcome {
        cancelled: false,
        saved: 0,
        skipped: Vec::new(),
    };
    for att in atts {
        let name = display_filename(att.filename.as_deref(), &att.mime_type);
        let bytes = attachment_bytes(state, &att).await?;
        if executable_reason(&att, &bytes).is_some() {
            done.skipped.push(name);
            continue;
        }
        keep(app, &name, &att.mime_type, &bytes).await?;
        done.saved += 1;
    }
    Ok(done)
}

#[cfg(desktop)]
async fn all_to_folder(
    app: &AppHandle,
    state: &AppState,
    atts: Vec<AttachmentRow>,
) -> CommandResult<SaveAllOutcome> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.dialog().file().pick_folder(move |path| {
        let _ = tx.send(path);
    });
    let Some(dir) = rx.await.ok().flatten() else {
        return Ok(SaveAllOutcome {
            cancelled: true,
            saved: 0,
            skipped: Vec::new(),
        });
    };
    let dir = dir
        .into_path()
        .map_err(|e| CommandError::new(ErrorKind::Invalid, e.to_string()))?;
    let mut saved = 0;
    let mut skipped = Vec::new();
    for att in atts {
        let name = display_filename(att.filename.as_deref(), &att.mime_type);
        let bytes = attachment_bytes(state, &att).await?;
        if executable_reason(&att, &bytes).is_some() {
            skipped.push(name);
            continue;
        }
        write_file(&unique_path(&dir, &name), &bytes).await?;
        saved += 1;
    }
    Ok(SaveAllOutcome {
        cancelled: false,
        saved,
        skipped,
    })
}

/// An operator recognized in a search (`from:mario`), shown as a chip.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SearchFilter {
    /// As typed, so the UI can remove it from the text.
    pub raw: String,
    pub operator: String,
    pub value: String,
    pub negated: bool,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SearchResults {
    /// Most recent match first.
    pub threads: Vec<Thread>,
    pub next: Option<PageCursor>,
    pub filters: Vec<SearchFilter>,
    /// Operators with a value that makes no sense, left out of the search.
    pub ignored: Vec<String>,
}

#[derive(Debug, Clone, Copy, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PageCursor {
    #[specta(type = Number)]
    pub at: i64,
    pub id: Id,
}

/// Searches the local mail of every account (`docs/DATA_MODEL.md` §3.3).
#[tauri::command]
#[specta::specta]
pub async fn search_mail(
    state: State<'_, AppState>,
    query: String,
    after: Option<Cursor>,
    limit: u32,
) -> CommandResult<SearchResults> {
    let store = state.store()?.clone();
    let mut search = Search::parse(&query, repo::now_ms());
    let filters = std::mem::take(&mut search.filters);
    let ignored = std::mem::take(&mut search.ignored);
    let page = store
        .read(move |c| search.run(c, after.map(|a| (a.at, a.id.0)), limit))
        .await?;
    Ok(SearchResults {
        threads: page.threads.into_iter().map(Into::into).collect(),
        next: page.next.map(|(at, id)| PageCursor { at, id: Id(id) }),
        filters: filters
            .into_iter()
            .map(|f| SearchFilter {
                raw: f.raw,
                operator: f.operator,
                value: f.value,
                negated: f.negated,
            })
            .collect(),
        ignored,
    })
}

/// What the reader can show of an attachment that is not an image.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    tag = "kind"
)]
pub enum FilePreview {
    /// The whole PDF, base64: pdf.js draws it in the app.
    Pdf {
        base64: String,
    },
    Text {
        text: String,
        truncated: bool,
    },
    /// The content is a program, whatever the name says.
    Suspicious {
        reason: String,
    },
    /// Too large, or not a type the app can show.
    Unsupported,
}

/// Larger PDFs are saved and opened elsewhere.
const MAX_PDF_PREVIEW: usize = 40 * 1024 * 1024;
const MAX_TEXT_PREVIEW: usize = 256 * 1024;

#[tauri::command]
#[specta::specta]
pub async fn preview_attachment(state: State<'_, AppState>, id: Id) -> CommandResult<FilePreview> {
    let store = state.store()?.clone();
    let att = store
        .read(move |c| repo::get_attachment(c, id.0))
        .await?
        .ok_or_else(|| CommandError::new(ErrorKind::NotFound, "attachment not found"))?;
    let bytes = attachment_bytes(&state, &att).await?;
    Ok(file_preview(&att, &bytes))
}

fn file_preview(att: &AttachmentRow, bytes: &[u8]) -> FilePreview {
    if let Some(reason) = executable_reason(att, bytes) {
        return FilePreview::Suspicious { reason };
    }
    match att.kind {
        // The specification allows some bytes before the header.
        AttachmentKind::Pdf
            if bytes.len() <= MAX_PDF_PREVIEW
                && bytes[..bytes.len().min(1024)]
                    .windows(5)
                    .any(|w| w == b"%PDF-") =>
        {
            FilePreview::Pdf {
                base64: BASE64.encode(bytes),
            }
        }
        AttachmentKind::Text | AttachmentKind::Code | AttachmentKind::Calendar
            if !bytes[..bytes.len().min(8192)].contains(&0) =>
        {
            let truncated = bytes.len() > MAX_TEXT_PREVIEW;
            FilePreview::Text {
                text: String::from_utf8_lossy(&bytes[..bytes.len().min(MAX_TEXT_PREVIEW)])
                    .into_owned(),
                truncated,
            }
        }
        _ => FilePreview::Unsupported,
    }
}

/// A sender or domain whose remote images always load.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ImagesAllowed {
    pub id: Id,
    /// `sender` or `domain`.
    pub scope: String,
    pub value: String,
}

#[tauri::command]
#[specta::specta]
pub async fn list_images_allowed(state: State<'_, AppState>) -> CommandResult<Vec<ImagesAllowed>> {
    let store = state.store()?.clone();
    Ok(store
        .read(repo::list_remote_allowed)
        .await?
        .into_iter()
        .map(|r| ImagesAllowed {
            id: Id(r.id),
            scope: r.scope,
            value: r.value,
        })
        .collect())
}

#[tauri::command]
#[specta::specta]
pub async fn remove_images_allowed(state: State<'_, AppState>, id: Id) -> CommandResult<()> {
    let store = state.store()?.clone();
    store
        .write(move |tx| repo::remove_remote_allowed(tx, id.0))
        .await?;
    Ok(())
}

#[derive(Debug, Clone, Copy, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum CategoryScope {
    /// Only the latest message of the thread.
    Message,
    /// The latest message, and from now on the ones like it.
    Similar,
    /// Always for its sender, older messages included.
    Sender,
    /// Always for the sender's domain.
    Domain,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CategoryRule {
    pub id: Id,
    /// `sender`, `domain` or `listId`.
    pub scope: String,
    pub value: String,
    pub category: Category,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CategoryChange {
    /// How many threads moved.
    pub moved: u32,
    /// For `undo_category`.
    pub undo: Id,
}

/// Moves threads to another Smart Inbox category (`docs/UI_SPEC.md` §4.2). Local only:
/// nothing changes on the server.
#[tauri::command]
#[specta::specta]
pub async fn set_category(
    state: State<'_, AppState>,
    threads: Vec<Id>,
    category: Category,
    scope: CategoryScope,
) -> CommandResult<CategoryChange> {
    let store = state.store()?.clone();
    let scope = match scope {
        CategoryScope::Message => "message",
        CategoryScope::Similar => "similar",
        CategoryScope::Sender => "sender",
        CategoryScope::Domain => "domain",
    };
    let (moved, before) = store
        .write(move |tx| {
            let mut moved = 0;
            let mut before = Vec::new();
            for thread in threads {
                before.extend(repo::category_before(tx, thread.0, scope)?);
                moved += repo::set_thread_category(tx, thread.0, category, scope)?;
            }
            Ok((moved, before))
        })
        .await?;
    let undo = state
        .category_undo
        .lock()
        .map(|mut u| u.push(before))
        .unwrap_or_default();
    Ok(CategoryChange {
        moved: count(i64::try_from(moved).unwrap_or(i64::MAX)),
        undo: Id(undo),
    })
}

/// Takes back a change of category, with what it taught. False if it was too long ago.
#[tauri::command]
#[specta::specta]
pub async fn undo_category(state: State<'_, AppState>, change: Id) -> CommandResult<bool> {
    let store = state.store()?.clone();
    let before = state
        .category_undo
        .lock()
        .ok()
        .and_then(|mut u| u.take(change.0));
    let Some(before) = before else {
        return Ok(false);
    };
    store
        .write(move |tx| {
            for b in before.iter().rev() {
                repo::restore_category(tx, b)?;
            }
            Ok(())
        })
        .await?;
    Ok(true)
}

#[tauri::command]
#[specta::specta]
pub async fn list_category_rules(state: State<'_, AppState>) -> CommandResult<Vec<CategoryRule>> {
    let store = state.store()?.clone();
    let rules = store.read(repo::list_category_rules).await?;
    Ok(rules
        .into_iter()
        .map(|r| CategoryRule {
            id: Id(r.id),
            scope: if r.scope == "list_id" {
                "listId".into()
            } else {
                r.scope
            },
            value: r.value,
            category: r.category,
        })
        .collect())
}

#[tauri::command]
#[specta::specta]
pub async fn delete_category_rule(state: State<'_, AppState>, id: Id) -> CommandResult<()> {
    let store = state.store()?.clone();
    store
        .write(move |tx| repo::delete_category_rule(tx, id.0))
        .await?;
    Ok(())
}

/// "From this sender, with a subject like this": learned from a correction.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Lesson {
    pub id: Id,
    pub sender: String,
    /// The words of the subject that count; empty if there are none.
    pub subject: String,
    pub category: Category,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SpamLesson {
    pub sender: String,
    pub spam: bool,
}

/// What the app has learned from the user's corrections.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Lessons {
    pub categories: Vec<Lesson>,
    pub spam: Vec<SpamLesson>,
}

#[tauri::command]
#[specta::specta]
pub async fn list_lessons(state: State<'_, AppState>) -> CommandResult<Lessons> {
    let (categories, spam) = state
        .store()?
        .read(|c| Ok((lessons::list(c)?, lessons::list_spam(c)?)))
        .await?;
    Ok(Lessons {
        categories: categories
            .into_iter()
            .map(|l| Lesson {
                id: Id(l.id),
                sender: l.sender,
                subject: l.subject,
                category: l.category,
            })
            .collect(),
        spam: spam
            .into_iter()
            .map(|l| SpamLesson {
                sender: l.sender,
                spam: l.spam,
            })
            .collect(),
    })
}

#[tauri::command]
#[specta::specta]
pub async fn forget_lesson(state: State<'_, AppState>, id: Id) -> CommandResult<()> {
    state
        .store()?
        .write(move |tx| lessons::forget(tx, id.0))
        .await?;
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub async fn forget_spam_lesson(state: State<'_, AppState>, sender: String) -> CommandResult<()> {
    state
        .store()?
        .write(move |tx| lessons::forget_spam(tx, &sender))
        .await?;
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Helpers (also used by the image protocols)

/// Downloads (or takes from the memory cache) the bytes of an attachment.
pub async fn attachment_bytes(
    state: &AppState,
    att: &AttachmentRow,
) -> CommandResult<Arc<Vec<u8>>> {
    if let Some(hit) = state.attachments.lock().ok().and_then(|c| c.get(att.id)) {
        return Ok(hit);
    }
    let store = state.store()?.clone();
    let message = att.message_id;
    let (account, _) = store
        .read(move |c| repo::message_remote(c, message))
        .await?
        .ok_or_else(|| CommandError::new(ErrorKind::NotFound, "message not found"))?;
    let provider = state
        .mail()?
        .provider(account)
        .ok_or_else(|| CommandError::new(ErrorKind::AccountUnavailable, "account offline"))?;
    let bytes = Arc::new(
        provider
            .interactive()
            .attachment_bytes(message, &att.part_id, att.remote_id.as_deref())
            .await?,
    );
    if let Ok(mut cache) = state.attachments.lock() {
        cache.put(att.id, bytes.clone());
    }
    Ok(bytes)
}

/// URL prefix of one of the app's protocols: `WebView2` (Windows) and the `WebView` of Android
/// know custom schemes as `http://<scheme>.localhost/`; the others use `<scheme>://localhost/`.
pub fn protocol_base(scheme: &str) -> String {
    if cfg!(any(windows, target_os = "android")) {
        format!("http://{scheme}.localhost/")
    } else {
        format!("{scheme}://localhost/")
    }
}

/// A transparent GIF shown in place of blocked remote images.
const BLANK: &str =
    "data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7";

/// Points the sanitizer's placeholders at the protocols (`docs/SECURITY.md` §4).
pub fn rewrite_sources(html: &str, remote_allowed: bool) -> String {
    const BEHIND: &str = "url(flymail-img:";
    let (img, cid) = (protocol_base("flymail-img"), protocol_base("flymail-cid"));
    let mut out = html
        .replace("src=\"flymail-cid:", &format!("src=\"{cid}"))
        .replace("url(flymail-cid:", &format!("url({cid}"));
    if remote_allowed {
        return out
            .replace("src=\"flymail-img:", &format!("src=\"{img}"))
            .replace(BEHIND, &format!("url({img}"));
    }
    // Behind the text there is no place to keep.
    while let Some(start) = out.find(BEHIND) {
        let end = out[start..].find(')').map_or(out.len(), |e| start + e + 1);
        out.replace_range(start..end, "none");
    }
    out.replace(
        "src=\"flymail-img:",
        &format!("src=\"{BLANK}\" data-flymail-blocked=\""),
    )
}

/// A safe file name: no folders, no control characters, never empty.
pub fn display_filename(name: Option<&str>, mime: &str) -> String {
    let cleaned: String = name
        .unwrap_or_default()
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') {
                '_'
            } else {
                c
            }
        })
        .collect();
    let cleaned = cleaned.trim().trim_start_matches('.').to_owned();
    if cleaned.is_empty() {
        let ext = mime.rsplit('/').next().unwrap_or("bin");
        format!("allegato.{ext}")
    } else {
        cleaned
    }
}

/// Why a file must not be saved without asking: it is a program, or its content is one
/// while its name says otherwise (`docs/UI_SPEC.md` §6).
pub(crate) fn executable_reason(att: &AttachmentRow, bytes: &[u8]) -> Option<String> {
    let magic = executable_magic(bytes);
    if att.kind == AttachmentKind::Executable {
        return Some("Il file è un programma.".into());
    }
    magic.map(|what| format!("Il nome non lo dice, ma il contenuto è un {what}."))
}

fn executable_magic(bytes: &[u8]) -> Option<&'static str> {
    let head = bytes.get(..4)?;
    match head {
        [b'M', b'Z', ..] => Some("programma Windows"),
        [0x7f, b'E', b'L', b'F'] => Some("programma Linux"),
        [0xfe, 0xed, 0xfa, 0xce | 0xcf]
        | [0xce | 0xcf, 0xfa, 0xed, 0xfe]
        | [0xca, 0xfe, 0xba, 0xbe] => Some("programma macOS"),
        [b'#', b'!', ..] => Some("script"),
        _ => None,
    }
}

#[cfg(desktop)]
fn unique_path(dir: &std::path::Path, name: &str) -> std::path::PathBuf {
    let first = dir.join(name);
    if !first.exists() {
        return first;
    }
    let (stem, ext) = name
        .rsplit_once('.')
        .map_or((name, String::new()), |(s, e)| (s, format!(".{e}")));
    (2..10_000)
        .map(|n| dir.join(format!("{stem} ({n}){ext}")))
        .find(|p| !p.exists())
        .unwrap_or(first)
}

pub(crate) async fn write_file(path: &std::path::Path, bytes: &[u8]) -> CommandResult<()> {
    tokio::fs::write(path, bytes).await.map_err(|e| {
        tracing::warn!(error = %e, "cannot save an attachment");
        CommandError::new(ErrorKind::Invalid, e.to_string())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filenames_cannot_escape_the_folder() {
        assert_eq!(
            display_filename(Some("../../etc/passwd"), "text/plain"),
            "_.._etc_passwd"
        );
        assert_eq!(display_filename(Some("..\\x.exe"), "x/y"), "_x.exe");
        assert_eq!(display_filename(None, "application/pdf"), "allegato.pdf");
        assert_eq!(
            display_filename(Some("Relazione.pdf"), "x"),
            "Relazione.pdf"
        );
    }

    #[test]
    fn programs_are_recognized_by_content() {
        assert_eq!(
            executable_magic(b"MZ\x90\x00rest"),
            Some("programma Windows")
        );
        assert_eq!(
            executable_magic(&[0xcf, 0xfa, 0xed, 0xfe, 7]),
            Some("programma macOS")
        );
        assert_eq!(executable_magic(b"%PDF-1.7"), None);
    }

    #[test]
    fn previews_check_the_content_not_the_name() {
        let att = |kind| AttachmentRow {
            id: 1,
            message_id: 1,
            part_id: "2".into(),
            remote_id: None,
            filename: Some("fattura.pdf".into()),
            mime_type: "application/pdf".into(),
            size_bytes: None,
            content_id: None,
            is_inline: false,
            kind,
            has_thumbnail: false,
        };
        let pdf = att(AttachmentKind::Pdf);
        assert!(matches!(
            file_preview(&pdf, b"%PDF-1.7 ..."),
            FilePreview::Pdf { .. }
        ));
        assert!(matches!(
            file_preview(&pdf, b"MZ\x90\x00"),
            FilePreview::Suspicious { .. }
        ));
        assert!(matches!(
            file_preview(&pdf, b"<html>"),
            FilePreview::Unsupported
        ));
        let text = att(AttachmentKind::Text);
        assert!(matches!(
            file_preview(&text, "però".as_bytes()),
            FilePreview::Text { text, truncated: false } if text == "però"
        ));
        assert!(matches!(
            file_preview(&text, &[1, 0, 2]),
            FilePreview::Unsupported
        ));
    }

    #[test]
    fn image_sources_follow_the_choice() {
        let html =
            r#"<img src="flymail-img:4/0" data-flymail-remote=""><img src="flymail-cid:4/a%40b">"#;
        let blocked = rewrite_sources(html, false);
        assert!(blocked.contains("data-flymail-blocked=\"4/0\""));
        assert!(!blocked.contains("flymail-img"));
        assert!(blocked.contains(&format!("{}4/a%40b", protocol_base("flymail-cid"))));
        assert!(
            rewrite_sources(html, true).contains(&format!("{}4/0", protocol_base("flymail-img")))
        );

        let behind = r#"<td style="background:url(flymail-img:4/1) #fff;color:red">"#;
        assert_eq!(
            rewrite_sources(behind, false),
            r#"<td style="background:none #fff;color:red">"#
        );
        assert!(
            rewrite_sources(behind, true)
                .contains(&format!("url({}4/1) #fff", protocol_base("flymail-img")))
        );
    }
}
