//! Reading mail and acting on conversations.

use std::collections::BTreeSet;

use flymail_core::agents::{Area, Details, Level};
use flymail_core::mail::{Address, Category};
use flymail_mail::compose::plain_text;
use flymail_mcp_server::{Block, Limit, Plan, Prefix, Reply, ToolError, ToolResult};
use flymail_store::mail::{
    self as repo, AttachmentRow, FolderRow, MessageRow, ThreadQuery, ThreadRow,
};
use flymail_store::ops::{self, Action};
use flymail_store::search::Search;
use flymail_store::{compose, contacts};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use super::ctx::{Ctx, args, cut, iso, plain, what, with_text};
use crate::commands::mail::{attachment_bytes, display_filename, executable_reason, stored_body};

/// Characters of a body, and of all the bodies of a conversation.
const MAX_BODY: usize = 60_000;
const MAX_THREAD: usize = 200_000;
const PAGE: u32 = 20;
const MAX_BYTES: usize = 1_000_000;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Format {
    #[default]
    Text,
    HtmlSanitized,
}

#[derive(Serialize)]
struct Person<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    name: Option<&'a str>,
    email: &'a str,
}

fn people(list: &[Address]) -> Vec<Person<'_>> {
    list.iter()
        .map(|a| Person {
            name: a.name.as_deref(),
            email: &a.email,
        })
        .collect()
}

fn thread_json(t: &ThreadRow) -> Value {
    json!({
        "thread_id": Prefix::Thread.id(t.id),
        "account_id": Prefix::Account.id(t.account_id),
        "subject": t.subject,
        "snippet": t.snippet,
        "people": people(&t.participants),
        "last_message": iso(t.last_message_at),
        "messages": t.message_count,
        "unread": t.unread_count,
        "starred": t.starred,
        "category": t.category,
        "attachments": t.attachment_preview.iter().map(|a| &a.name).collect::<Vec<_>>(),
        "has_invitation": t.has_invite,
    })
}

fn attachment_json(a: &AttachmentRow) -> Value {
    json!({
        "attachment_id": Prefix::Attachment.id(a.id),
        "name": display_filename(a.filename.as_deref(), &a.mime_type),
        "type": a.mime_type,
        "bytes": a.size_bytes,
    })
}

// ---------------------------------------------------------------------------------------------
// Reading

pub async fn list_accounts(ctx: Ctx) -> ToolResult<Plan> {
    let areas = [
        (Area::Mail, "mail"),
        (Area::Calendar, "calendar"),
        (Area::Contacts, "contacts"),
    ];
    let mut seen: Vec<(i64, Value)> = Vec::new();
    for (area, name) in areas {
        for a in ctx.accounts(area).await? {
            let i = seen
                .iter()
                .position(|(id, _)| *id == a.id)
                .unwrap_or_else(|| {
                    let account = json!({
                        "account_id": Prefix::Account.id(a.id),
                        "email": a.email,
                        "label": a.label,
                        "status": a.status,
                        "mail": Level::None, "calendar": Level::None, "contacts": Level::None,
                    });
                    seen.push((a.id, account));
                    seen.len() - 1
                });
            seen[i].1[name] = json!(ctx.level(a.id, area));
        }
    }
    for b in ctx.store()?.read(contacts::books).await? {
        if let Some((_, account)) = seen
            .iter_mut()
            .find(|(id, a)| *id == b.account_id && a["contacts"] != json!(Level::None))
        {
            let book = json!({
                "address_book_id": Prefix::Book.id(b.id), "name": b.name, "read_only": b.read_only
            });
            match account["address_books"].as_array_mut() {
                Some(list) => list.push(book),
                None => account["address_books"] = json!([book]),
            }
        }
    }
    let all: Vec<Value> = seen.into_iter().map(|(_, a)| a).collect();
    Ok(Plan::new(move || async move {
        plain(&json!({ "accounts": all, "may_delete_permanently":
            ctx.profile.settings.delete_permanently }))
    }))
}

fn folder_json(f: &FolderRow) -> Value {
    json!({
        "folder_id": Prefix::Folder.id(f.id),
        "name": f.name,
        "role": f.role.as_deref().unwrap_or("custom"),
        "conversations": f.total,
        "unread": f.unread,
    })
}

pub async fn list_folders(ctx: Ctx, raw: Map<String, Value>) -> ToolResult<Plan> {
    #[derive(Deserialize)]
    struct Args {
        account_id: String,
    }
    let a: Args = args(raw)?;
    let account = ctx.among(Area::Mail, Some(&a.account_id)).await?[0];
    Ok(Plan::new(move || async move {
        let all = ctx.store()?.read(repo::list_folders).await?;
        let own: Vec<Value> = all
            .iter()
            .filter(|f| f.account_id == account)
            .map(folder_json)
            .collect();
        plain(&own)
    })
    .need(account, Area::Mail, Level::Read))
}

fn cursor(text: Option<&str>) -> ToolResult<Option<(i64, i64)>> {
    let Some(text) = text else { return Ok(None) };
    text.split_once('.')
        .and_then(|(at, id)| Some((at.parse().ok()?, id.parse().ok()?)))
        .map(Some)
        .ok_or_else(|| ToolError::invalid("cursor: use next_cursor of the previous page"))
}

fn page(ctx: &Ctx, threads: &[ThreadRow], next: Option<(i64, i64)>) -> ToolResult<Reply> {
    let note = match (threads.len(), next) {
        (0, _) => "No conversations.".to_owned(),
        (n, None) => format!("{n} conversations."),
        (n, Some((at, id))) => {
            format!("{n} conversations; there are more: next_cursor is \"{at}.{id}\".")
        }
    };
    ctx.found(&note, &threads.iter().map(thread_json).collect::<Vec<_>>())
}

pub async fn search_mail(ctx: Ctx, raw: Map<String, Value>) -> ToolResult<Plan> {
    #[derive(Deserialize)]
    struct Args {
        query: String,
        account_id: Option<String>,
        limit: Option<u32>,
        cursor: Option<String>,
    }
    let a: Args = args(raw)?;
    let accounts = ctx.among(Area::Mail, a.account_id.as_deref()).await?;
    let after = cursor(a.cursor.as_deref())?;
    let mut search = Search::parse(&a.query, repo::now_ms());
    if !search.ignored.is_empty() {
        return Err(ToolError::invalid(format!(
            "these parts of the query make no sense: {}",
            search.ignored.join(", ")
        )));
    }
    if search.is_empty() {
        return Err(ToolError::invalid(
            "the query is empty: list_threads lists a folder",
        ));
    }
    search.accounts = Some(accounts);
    let limit = a.limit.unwrap_or(PAGE).clamp(1, 50);
    Ok(Plan::new(move || async move {
        let found = ctx
            .store()?
            .read(move |c| search.run(c, after, limit))
            .await?;
        page(&ctx, &found.threads, found.next)
    }))
}

pub async fn list_threads(ctx: Ctx, raw: Map<String, Value>) -> ToolResult<Plan> {
    #[derive(Deserialize)]
    struct Args {
        folder_id: Option<String>,
        account_id: Option<String>,
        role: Option<String>,
        category: Option<Category>,
        #[serde(default)]
        unread_only: bool,
        limit: Option<u32>,
        cursor: Option<String>,
    }
    let a: Args = args(raw)?;
    let accounts = ctx.among(Area::Mail, a.account_id.as_deref()).await?;
    let all = ctx.store()?.read(repo::list_folders).await?;
    let mut seen = all.iter().filter(|f| accounts.contains(&f.account_id));
    let folders: Vec<i64> = if let Some(id) = &a.folder_id {
        let id = Prefix::Folder.parse(id)?;
        let folder = seen.find(|f| f.id == id);
        vec![folder.ok_or_else(|| ToolError::not_found("Folder"))?.id]
    } else {
        let role = a.role.as_deref().unwrap_or("inbox");
        seen.filter(|f| f.role.as_deref() == Some(role))
            .map(|f| f.id)
            .collect()
    };
    let limit = a.limit.unwrap_or(PAGE).clamp(1, 50);
    let q = ThreadQuery {
        folders,
        category: a.category,
        unread_only: a.unread_only,
        read_only: false,
        attachments_only: false,
        before: cursor(a.cursor.as_deref())?,
        limit: limit + 1,
    };
    Ok(Plan::new(move || async move {
        if q.folders.is_empty() {
            return page(&ctx, &[], None);
        }
        let mut rows = ctx
            .store()?
            .read(move |c| repo::list_threads(c, &q))
            .await?;
        let more = rows.len() > limit as usize;
        rows.truncate(limit as usize);
        let next = rows
            .last()
            .filter(|_| more)
            .map(|t| (t.last_message_at, t.id));
        page(&ctx, &rows, next)
    }))
}

/// A message with its body, no longer than `room` characters.
async fn message_json(ctx: &Ctx, m: &MessageRow, format: Format, room: usize) -> Value {
    let mut out = json!({
        "message_id": Prefix::Message.id(m.id),
        "from": m.from.as_ref().map(|f| Person { name: f.name.as_deref(), email: &f.email }),
        "to": people(&m.to),
        "date": iso(m.received_at),
        "subject": m.subject,
        "unread": !m.is_read,
        "starred": m.is_starred,
        "attachments": m.attachments.iter().filter(|a| !a.is_inline).map(attachment_json)
            .collect::<Vec<_>>(),
    });
    if !m.cc.is_empty() {
        out["cc"] = json!(people(&m.cc));
    }
    if m.is_draft {
        out["draft"] = true.into();
    }
    if m.has_calendar_invite {
        out["has_invitation"] = true.into();
    }
    let body = match stored_body(&ctx.app, m).await {
        Ok(b) => match format {
            Format::HtmlSanitized => b.html_safe.unwrap_or_default(),
            Format::Text => b
                .text_plain
                .filter(|t| !t.trim().is_empty())
                .unwrap_or_else(|| plain_text(b.html_safe.as_deref().unwrap_or_default())),
        },
        Err(e) => {
            out["body_unavailable"] = format!("only the start of the text: {e}").into();
            m.snippet.clone()
        }
    };
    let (body, truncated) = cut(&body.replace("\r\n", "\n"), room);
    out["body"] = body.into();
    if truncated {
        out["body_truncated"] = true.into();
    }
    out
}

async fn thread_messages(ctx: &Ctx, id: i64) -> ToolResult<(ThreadRow, Vec<MessageRow>)> {
    let missing = || ToolError::not_found("Conversation");
    let found = ctx.store()?.read(move |c| repo::get_thread(c, id)).await?;
    let (thread, messages) = found.ok_or_else(missing)?;
    ctx.visible(Area::Mail, thread.account_id, "Conversation")
        .await?;
    Ok((thread, messages))
}

pub async fn message(ctx: &Ctx, id: &str) -> ToolResult<MessageRow> {
    let id = Prefix::Message.parse(id)?;
    let found = ctx.store()?.read(move |c| repo::get_message(c, id)).await?;
    let m = found.ok_or_else(|| ToolError::not_found("Message"))?;
    ctx.visible(Area::Mail, m.account_id, "Message").await?;
    Ok(m)
}

pub async fn get_thread(ctx: Ctx, raw: Map<String, Value>) -> ToolResult<Plan> {
    #[derive(Deserialize)]
    struct Args {
        thread_id: String,
        #[serde(default)]
        format: Format,
    }
    let a: Args = args(raw)?;
    let (thread, messages) = thread_messages(&ctx, Prefix::Thread.parse(&a.thread_id)?).await?;
    let account = thread.account_id;
    Ok(Plan::new(move || async move {
        let mut room = MAX_THREAD;
        // The newest matter most, if there is not room for all.
        let mut all = Vec::with_capacity(messages.len());
        for m in messages.iter().rev() {
            let one = message_json(&ctx, m, a.format, room.min(MAX_BODY)).await;
            room -= one["body"].as_str().map_or(0, |b| b.chars().count());
            all.push(one);
        }
        all.reverse();
        let note = format!("{} messages, oldest first.", all.len());
        let mut out = thread_json(&thread);
        out["messages"] = all.into();
        ctx.found(&note, &out)
    })
    .need(account, Area::Mail, Level::Read)
    .touching(vec![a.thread_id]))
}

pub async fn get_message(ctx: Ctx, raw: Map<String, Value>) -> ToolResult<Plan> {
    #[derive(Deserialize)]
    struct Args {
        message_id: String,
        #[serde(default)]
        format: Format,
    }
    let a: Args = args(raw)?;
    let m = message(&ctx, &a.message_id).await?;
    let account = m.account_id;
    Ok(Plan::new(move || async move {
        let mut out = message_json(&ctx, &m, a.format, MAX_BODY).await;
        out["thread_id"] = Prefix::Thread.id(m.thread_id).into();
        ctx.found("One message.", &out)
    })
    .need(account, Area::Mail, Level::Read)
    .touching(vec![a.message_id]))
}

/// An attachment the profile can see, with its message's account.
pub async fn attachment(ctx: &Ctx, id: &str) -> ToolResult<(AttachmentRow, i64)> {
    let id = Prefix::Attachment.parse(id)?;
    let found = ctx
        .store()?
        .read(move |c| {
            let Some(a) = repo::get_attachment(c, id)? else {
                return Ok(None);
            };
            Ok(repo::get_message(c, a.message_id)?.map(|m| (a, m.account_id)))
        })
        .await?;
    let (a, account) = found.ok_or_else(|| ToolError::not_found("Attachment"))?;
    ctx.visible(Area::Mail, account, "Attachment").await?;
    Ok((a, account))
}

pub async fn get_attachment(ctx: Ctx, raw: Map<String, Value>) -> ToolResult<Plan> {
    #[derive(Deserialize)]
    struct Args {
        attachment_id: String,
        max_bytes: Option<usize>,
    }
    let a: Args = args(raw)?;
    let (file, account) = attachment(&ctx, &a.attachment_id).await?;
    let max = a.max_bytes.unwrap_or(MAX_BYTES).clamp(1, 5 * MAX_BYTES);
    Ok(Plan::new(move || async move {
        let bytes = attachment_bytes(&ctx.app, &file).await?;
        if executable_reason(&file, &bytes).is_some() {
            return Err(ToolError::invalid(
                "this file is a program: Flymail does not hand it out",
            ));
        }
        let about = attachment_json(&file);
        let text = if bytes.starts_with(b"%PDF-") {
            super::pdf::text(&bytes).await
        } else {
            readable(&file, &bytes)
        };
        if let Some(text) = text.filter(|t| !t.trim().is_empty()) {
            let (text, truncated) = cut(&text, max);
            return ctx.found(
                if truncated {
                    "The start of its text."
                } else {
                    "Its text."
                },
                &json!({ "attachment": about, "text": text }),
            );
        }
        if bytes.len() > max {
            return Err(ToolError::invalid(format!(
                "the file has no text and is {} bytes: more than max_bytes",
                bytes.len()
            )));
        }
        let reply = ctx.found("The file is attached.", &about)?;
        let mime = file.mime_type.to_ascii_lowercase();
        let image = ["image/png", "image/jpeg", "image/gif", "image/webp"].contains(&&*mime);
        let data = bytes.to_vec();
        Ok(with_text(
            reply,
            if image {
                Block::Image { mime, data }
            } else {
                Block::File {
                    name: Prefix::Attachment.id(file.id),
                    mime,
                    data,
                }
            },
        ))
    })
    .need(account, Area::Mail, Level::Read)
    .touching(vec![a.attachment_id]))
}

fn readable(file: &AttachmentRow, bytes: &[u8]) -> Option<String> {
    let mime = file.mime_type.to_ascii_lowercase();
    let html = mime == "text/html";
    let texty = mime.starts_with("text/")
        || ["json", "xml", "yaml", "javascript"]
            .iter()
            .any(|t| mime.ends_with(t));
    let text = std::str::from_utf8(bytes)
        .ok()
        .map(str::to_owned)
        .or_else(|| texty.then(|| String::from_utf8_lossy(bytes).into_owned()))
        .filter(|t| !t.contains('\0'))?;
    Some(if html { plain_text(&text) } else { text })
}

pub async fn list_templates(ctx: Ctx) -> ToolResult<Plan> {
    if ctx.accounts(Area::Mail).await?.is_empty() {
        return Err(ToolError::not_found("Mail account"));
    }
    Ok(Plan::new(move || async move {
        let rows = ctx.store()?.read(compose::list_templates).await?;
        let all: Vec<Value> = rows
            .iter()
            .map(|t| {
                json!({
                    "template_id": Prefix::Template.id(t.id),
                    "name": t.name,
                    "subject": t.subject,
                    "body": plain_text(&t.body_html),
                    "variables": super::compose::variables(&format!("{} {}", t.subject, t.body_html)),
                })
            })
            .collect();
        plain(&all)
    }))
}

// ---------------------------------------------------------------------------------------------
// Acting on conversations

/// The conversations of some ids, each once, all visible.
async fn conversations(ctx: &Ctx, ids: &[String]) -> ToolResult<Vec<ThreadRow>> {
    if ids.is_empty() {
        return Err(ToolError::invalid("ids is empty"));
    }
    if ids.len() > 500 {
        return Err(ToolError::invalid("at most 500 ids at a time"));
    }
    let mut threads = Vec::new();
    for id in ids {
        let thread = if let Some(m) = Prefix::Message.try_parse(id) {
            let found = ctx.store()?.read(move |c| repo::get_message(c, m)).await?;
            found.ok_or_else(|| ToolError::not_found(id))?.thread_id
        } else {
            Prefix::Thread.parse(id)?
        };
        if !threads.contains(&thread) {
            threads.push(thread);
        }
    }
    let wanted = threads.clone();
    let rows = ctx
        .store()?
        .read(move |c| repo::threads_by_id(c, &wanted))
        .await?;
    let visible = ctx.accounts(Area::Mail).await?;
    let seen = |t: &&ThreadRow| visible.iter().any(|a| a.id == t.account_id);
    if rows.iter().filter(seen).count() < threads.len() {
        return Err(ToolError::not_found("One of the conversations"));
    }
    Ok(rows)
}

fn subjects(threads: &[ThreadRow]) -> Vec<String> {
    threads.iter().map(|t| t.subject.clone()).collect()
}

fn listed(threads: &[ThreadRow]) -> Details {
    Details {
        items: threads
            .iter()
            .map(|t| {
                let who = t.participants.first().map_or("", |a| {
                    a.name
                        .as_deref()
                        .filter(|n| !n.is_empty())
                        .unwrap_or(&a.email)
                });
                let subject = if t.subject.trim().is_empty() {
                    "(senza oggetto)"
                } else {
                    &t.subject
                };
                format!("{who} — {subject}")
            })
            .collect(),
        ..Details::default()
    }
}

/// A plan on conversations: `run` gets their ids and returns the queued operations.
fn on_threads(
    ctx: Ctx,
    threads: &[ThreadRow],
    verb: &str,
    run: impl FnOnce(
        &flymail_store::rusqlite::Transaction<'_>,
        &[i64],
    ) -> Result<Option<Vec<i64>>, flymail_store::StoreError>
    + Send
    + 'static,
) -> Plan {
    let ids: Vec<i64> = threads.iter().map(|t| t.id).collect();
    let accounts: BTreeSet<i64> = threads.iter().map(|t| t.account_id).collect();
    let (touched, n) = (accounts.clone(), ids.len());
    let mut plan = Plan::new(move || async move {
        let done = ctx.store()?.write(move |tx| run(tx, &ids)).await?;
        let mut undo = done.ok_or_else(|| {
            ToolError::invalid("one of the conversations has nothing in the trash: trash it first")
        })?;
        ctx.queued(&undo, &touched).await?;
        if ctx.tool.name == "delete_permanently" {
            undo.clear();
        }
        Ok(Reply {
            undo,
            ..plain(&json!({ "done": true, "conversations": n }))?
        })
    });
    for account in accounts {
        plan = plan.need(account, Area::Mail, Level::Confirm);
    }
    plan.count = n;
    plan.touching(threads.iter().map(|t| Prefix::Thread.id(t.id)).collect())
        .about(
            format!("{verb} {}", what(&subjects(threads))),
            listed(threads),
        )
}

fn acting(ctx: Ctx, threads: &[ThreadRow], verb: &str, actions: Vec<Action>) -> Plan {
    on_threads(ctx, threads, verb, move |tx, ids| {
        let mut done = Vec::new();
        for action in &actions {
            done.extend(ops::act(tx, ids, action)?);
        }
        Ok(Some(done))
    })
}

#[derive(Deserialize)]
struct Ids {
    ids: Vec<String>,
}

pub async fn act(ctx: Ctx, raw: Map<String, Value>) -> ToolResult<Plan> {
    let a: Ids = args(raw)?;
    let threads = conversations(&ctx, &a.ids).await?;
    let (verb, action) = match ctx.tool.name {
        "archive" => ("Archiviare", Action::Archive),
        "trash" => ("Cestinare", Action::Trash),
        "mark_read" => ("Segnare come lette", Action::Read),
        _ => ("Segnare come non lette", Action::Unread),
    };
    let sensitive = action == Action::Trash;
    let plan = acting(ctx, &threads, verb, vec![action]);
    Ok(if sensitive {
        plan.sensitive(Limit::Changes)
    } else {
        plan
    })
}

pub async fn star(ctx: Ctx, raw: Map<String, Value>) -> ToolResult<Plan> {
    #[derive(Deserialize)]
    struct Args {
        ids: Vec<String>,
        starred: bool,
    }
    let a: Args = args(raw)?;
    let threads = conversations(&ctx, &a.ids).await?;
    let (verb, action) = if a.starred {
        ("Contrassegnare", Action::Star)
    } else {
        ("Togliere il contrassegno a", Action::Unstar)
    };
    Ok(acting(ctx, &threads, verb, vec![action]))
}

/// Every one of the conversations has something in the trash.
async fn in_trash(ctx: &Ctx, threads: &[ThreadRow]) -> ToolResult<()> {
    let ids: Vec<i64> = threads.iter().map(|t| t.id).collect();
    let n = i64::try_from(ids.len()).unwrap_or(i64::MAX);
    let labels = ctx
        .store()?
        .read(move |c| ops::labels_of_threads(c, &ids))
        .await?;
    if labels.iter().any(|(l, count)| l == "TRASH" && *count >= n) {
        Ok(())
    } else {
        Err(ToolError::invalid(
            "these conversations are not all in the trash",
        ))
    }
}

pub async fn restore(ctx: Ctx, raw: Map<String, Value>) -> ToolResult<Plan> {
    let a: Ids = args(raw)?;
    let threads = conversations(&ctx, &a.ids).await?;
    in_trash(&ctx, &threads).await?;
    let verb = "Ripristinare dal cestino";
    Ok(acting(ctx, &threads, verb, vec![Action::ToInbox]))
}

pub async fn delete_permanently(ctx: Ctx, raw: Map<String, Value>) -> ToolResult<Plan> {
    let a: Ids = args(raw)?;
    let threads = conversations(&ctx, &a.ids).await?;
    if ctx.profile.settings.delete_permanently {
        in_trash(&ctx, &threads).await?;
    }
    let plan = on_threads(ctx, &threads, "Eliminare per sempre", |tx, ids| {
        ops::erase(tx, ids)
    });
    Ok(Plan {
        permanent: true,
        ..plan
    }
    .sensitive(Limit::Changes))
}

/// A folder of the account of all these conversations.
async fn folder_of(ctx: &Ctx, id: &str, threads: &[ThreadRow]) -> ToolResult<FolderRow> {
    let id = Prefix::Folder.parse(id)?;
    let all = ctx.store()?.read(repo::list_folders).await?;
    let folder = all
        .into_iter()
        .find(|f| f.id == id)
        .ok_or_else(|| ToolError::not_found("Folder"))?;
    ctx.visible(Area::Mail, folder.account_id, "Folder").await?;
    if threads.iter().any(|t| t.account_id != folder.account_id) {
        return Err(ToolError::invalid(
            "the folder belongs to another account than some of the conversations",
        ));
    }
    Ok(folder)
}

pub async fn move_to_folder(ctx: Ctx, raw: Map<String, Value>) -> ToolResult<Plan> {
    #[derive(Deserialize)]
    struct Args {
        ids: Vec<String>,
        folder_id: String,
    }
    let a: Args = args(raw)?;
    let threads = conversations(&ctx, &a.ids).await?;
    let folder = folder_of(&ctx, &a.folder_id, &threads).await?;
    let action = match folder.role.as_deref() {
        None | Some("custom") => Action::MoveTo(folder.remote_id.clone()),
        Some("inbox") => Action::ToInbox,
        Some("spam") => Action::Spam,
        Some("trash") => Action::Trash,
        Some("all" | "archive") => Action::Archive,
        Some(_) => return Err(ToolError::invalid("nothing can be moved to this folder")),
    };
    let sensitive = action == Action::Trash;
    let verb = format!("Spostare in «{}»", folder.name);
    let plan = acting(ctx, &threads, &verb, vec![action]);
    Ok(if sensitive {
        plan.sensitive(Limit::Changes)
    } else {
        plan
    })
}

pub async fn set_labels(ctx: Ctx, raw: Map<String, Value>) -> ToolResult<Plan> {
    #[derive(Deserialize)]
    struct Args {
        ids: Vec<String>,
        #[serde(default)]
        add: Vec<String>,
        #[serde(default)]
        remove: Vec<String>,
    }
    let a: Args = args(raw)?;
    let threads = conversations(&ctx, &a.ids).await?;
    let mut actions = Vec::new();
    let mut names = Vec::new();
    for (list, sign) in [(&a.add, '+'), (&a.remove, '−')] {
        for id in list {
            let f = folder_of(&ctx, id, &threads).await?;
            // The trash, the inbox… have tools of their own, with their own checks.
            if f.role.as_deref().is_some_and(|r| r != "custom") {
                return Err(ToolError::invalid(format!(
                    "\"{}\" is not a label: use archive, trash, star or move_to_folder",
                    f.name
                )));
            }
            names.push(format!("{sign}{}", f.name));
            actions.push(if sign == '+' {
                Action::AddLabel(f.remote_id)
            } else {
                Action::RemoveLabel(f.remote_id)
            });
        }
    }
    if actions.is_empty() {
        return Err(ToolError::invalid("no labels to add or remove"));
    }
    let verb = format!("Etichettare ({})", names.join(", "));
    Ok(acting(ctx, &threads, &verb, actions))
}

pub async fn set_category(ctx: Ctx, raw: Map<String, Value>) -> ToolResult<Plan> {
    #[derive(Deserialize)]
    struct Args {
        ids: Vec<String>,
        category: Category,
        #[serde(default)]
        remember_sender: bool,
    }
    let a: Args = args(raw)?;
    let threads = conversations(&ctx, &a.ids).await?;
    let scope = if a.remember_sender {
        "sender"
    } else {
        "message"
    };
    Ok(on_threads(
        ctx,
        &threads,
        "Cambiare categoria a",
        move |tx, ids| {
            for id in ids {
                repo::set_thread_category(tx, *id, a.category, scope)?;
            }
            Ok(Some(Vec::new()))
        },
    ))
}
