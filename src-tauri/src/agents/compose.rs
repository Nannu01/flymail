//! Writing, answering and sending.

use chrono::{Datelike, Local};
use flymail_core::agents::{Area, Details, Level};
use flymail_core::mail::Address;
use flymail_mail::compose::{plain_text, valid_address};
use flymail_mail::sanitize::clean_html;
use flymail_mcp_server::{Limit, Plan, Prefix, Reply, ToolError, ToolResult};
use flymail_store::compose::{self as drafts, DraftRow, File};
use flymail_store::mail::{self as repo, AttachmentRow};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::ctx::{Ctx, args, iso, plain, what};
use super::mail::{attachment, message};
use crate::commands::compose::{
    DraftMode, discard, open_draft, prepare, queue_upload, send, sendable,
};
use crate::commands::mail::{attachment_bytes, display_filename};

const SIGNATURE: &str = "<div data-signature=";
const MONTHS: [&str; 12] = [
    "gennaio",
    "febbraio",
    "marzo",
    "aprile",
    "maggio",
    "giugno",
    "luglio",
    "agosto",
    "settembre",
    "ottobre",
    "novembre",
    "dicembre",
];
const DAYS: [&str; 7] = [
    "lunedì",
    "martedì",
    "mercoledì",
    "giovedì",
    "venerdì",
    "sabato",
    "domenica",
];

fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// `name@example.com` or `Name <name@example.com>`.
fn address(text: &str) -> ToolResult<Address> {
    let text = text.trim();
    let (name, email) = match text.strip_suffix('>').and_then(|t| t.rsplit_once('<')) {
        Some((name, email)) => (name.trim().trim_matches('"').trim(), email.trim()),
        None => ("", text),
    };
    if !valid_address(email) {
        return Err(ToolError::invalid(format!("\"{text}\" is not an address")));
    }
    Ok(Address {
        name: Some(name.to_owned()).filter(|n| !n.is_empty()),
        email: email.to_owned(),
    })
}

fn addresses(list: &[String]) -> ToolResult<Vec<Address>> {
    list.iter().map(|a| address(a)).collect()
}

/// The text of the agent as the editor writes it.
fn body(text: Option<&str>, html: Option<&str>) -> ToolResult<Option<String>> {
    match (text, html) {
        (Some(_), Some(_)) => Err(ToolError::invalid("body_text or body_html, not both")),
        (Some(text), None) => Ok(Some(paragraphs(text))),
        (None, Some(html)) => {
            // As for the messages received: no scripts, no forms, nothing hidden.
            let clean = clean_html(html, 0);
            let mut out = clean.html;
            for (i, url) in clean.remote_images.iter().enumerate() {
                out = out.replace(
                    &format!("src=\"flymail-img:0/{i}\""),
                    &format!("src=\"{}\"", escape(url)),
                );
            }
            Ok(Some(out))
        }
        (None, None) => Ok(None),
    }
}

fn paragraphs(text: &str) -> String {
    let text = text.replace("\r\n", "\n");
    let all: Vec<String> = text
        .trim_matches('\n')
        .split("\n\n")
        .map(|p| {
            format!(
                "<p>{}</p>",
                escape(p.trim_matches('\n')).replace('\n', "<br>")
            )
        })
        .collect();
    all.concat()
}

/// Puts a new text in place of the old one, above the signature.
fn write_body(draft: &mut DraftRow, new: &str) {
    let signature = draft
        .body_html
        .find(SIGNATURE)
        .map_or("", |i| &draft.body_html[i..]);
    draft.body_html = format!("{new}{signature}");
}

fn drop_signature(draft: &mut DraftRow) {
    if let Some(i) = draft.body_html.find(SIGNATURE) {
        draft.body_html.truncate(i);
    }
    draft.signature_id = None;
}

// ---------------------------------------------------------------------------------------------
// Templates (docs/UI_SPEC.md §9.2)

/// `{{ nome }}`: where it starts and ends, and its name.
fn next_variable(text: &str, from: usize) -> Option<(usize, usize, &str)> {
    let start = from + text.get(from..)?.find("{{")?;
    let end = start + text[start..].find("}}")? + 2;
    let name = text[start + 2..end - 2].trim();
    if !name.is_empty() && name.chars().all(|c| c.is_alphabetic() || c == '_') {
        Some((start, end, name))
    } else {
        next_variable(text, start + 2)
    }
}

pub fn variables(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut at = 0;
    while let Some((_, end, name)) = next_variable(text, at) {
        if !out.iter().any(|n| n == name) {
            out.push(name.to_owned());
        }
        at = end;
    }
    out
}

/// Fills in what is known; the rest stays, for the user.
fn fill(text: &str, to: Option<&Address>, me: &str, html: bool) -> String {
    let now = Local::now();
    let name = to.and_then(|t| t.name.as_deref()).unwrap_or_default();
    let (first, last) = name.trim().split_once(' ').unwrap_or((name.trim(), ""));
    let value = |variable: &str| -> Option<String> {
        let v = match variable.to_lowercase().as_str() {
            "nome" => first.to_owned(),
            "cognome" => last.trim().to_owned(),
            "email" => to.map(|t| t.email.clone()).unwrap_or_default(),
            "mio_nome" => me.to_owned(),
            "data" => now.format("%d/%m/%Y").to_string(),
            "oggi" => format!(
                "{} {} {}",
                DAYS[now.weekday().num_days_from_monday() as usize],
                now.day(),
                MONTHS[now.month0() as usize]
            ),
            _ => String::new(),
        };
        Some(v).filter(|v| !v.is_empty())
    };
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    while let Some((start, end, name)) = next_variable(text, at) {
        out.push_str(&text[at..start]);
        match value(name) {
            Some(v) if html => out.push_str(&escape(&v)),
            Some(v) => out.push_str(&v),
            None => out.push_str(&text[start..end]),
        }
        at = end;
    }
    out.push_str(&text[at..]);
    out
}

// ---------------------------------------------------------------------------------------------
// Plans

/// A file to attach: its bytes are copied, since the message may leave from another account.
async fn attach(ctx: &Ctx, draft: &mut DraftRow, files: Vec<AttachmentRow>) -> ToolResult<()> {
    for f in files {
        let bytes = attachment_bytes(&ctx.app, &f).await?;
        let key = flymail_mail::compose::random_id();
        draft.attachments.push(File {
            key: key.clone(),
            attachment_id: None,
            filename: display_filename(f.filename.as_deref(), &f.mime_type),
            mime: f.mime_type.clone(),
            size: i64::try_from(bytes.len()).unwrap_or(i64::MAX),
        });
        ctx.store()?
            .write(move |tx| drafts::put_blob(tx, &key, &bytes))
            .await?;
    }
    Ok(())
}

/// Saves a new draft as the agent's. It goes to the server like the user's own.
async fn insert(ctx: &Ctx, draft: DraftRow, upload: bool) -> ToolResult<DraftRow> {
    let author = format!("mcp:{}", ctx.profile.id);
    let row = ctx
        .store()?
        .write(move |tx| {
            let id = drafts::insert_draft(tx, &draft)?;
            drafts::set_draft_author(tx, id, &author)?;
            let row = drafts::get_draft(tx, id)?;
            if let (Some(row), true) = (&row, upload) {
                queue_upload(tx, row)?;
            }
            Ok(row)
        })
        .await?
        .ok_or_else(|| ToolError::not_found("Draft"))?;
    crate::commands::compose::flush(&ctx.app);
    ctx.app.emit("drafts-changed", row.account_id);
    Ok(row)
}

fn list(all: &[Address]) -> String {
    all.iter()
        .map(|a| match &a.name {
            Some(n) if !n.is_empty() => format!("{n} <{}>", a.email),
            _ => a.email.clone(),
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn draft_reply(ctx: &Ctx, note: &str, d: &DraftRow) -> ToolResult<Reply> {
    let id = Prefix::Draft.id(d.id);
    let mut reply = ctx.found(
        note,
        &json!({
            "draft_id": id,
            "account_id": Prefix::Account.id(d.account_id),
            "to": list(&d.to),
            "cc": list(&d.cc),
            "bcc": list(&d.bcc),
            "subject": d.subject,
            "attachments": d.attachments.iter().map(|f| &f.filename).collect::<Vec<_>>(),
            "text": plain_text(&d.body_html),
        }),
    )?;
    reply.targets.push(id);
    Ok(reply)
}

/// What the user has to see before it leaves.
async fn preview(ctx: &Ctx, d: &DraftRow, more: &[AttachmentRow]) -> ToolResult<(String, Details)> {
    let id = d.account_id;
    let from = ctx.store()?.read(move |c| repo::get_account(c, id)).await?;
    let files: Vec<String> = d
        .attachments
        .iter()
        .map(|f| f.filename.clone())
        .chain(
            more.iter()
                .map(|a| display_filename(a.filename.as_deref(), &a.mime_type)),
        )
        .collect();
    let mut details = Details::default()
        .fact("Da", from.map(|a| a.email).unwrap_or_default())
        .fact("A", list(&d.to))
        .fact("Cc", list(&d.cc))
        .fact("Ccn", list(&d.bcc))
        .fact("Oggetto", d.subject.clone())
        .fact("Allegati", files.join(", "));
    details.text = Some(plain_text(&d.body_html));
    let to = match &d.to[..] {
        [one] => one.email.clone(),
        many => format!("{} destinatari", many.len() + d.cc.len() + d.bcc.len()),
    };
    let subject = what(std::slice::from_ref(&d.subject));
    let summary = match d.mode.as_str() {
        "forward" => format!("Inoltrare {subject} a {to}"),
        "reply" | "reply_all" => format!("Rispondere a {to}: {subject}"),
        _ => format!("Inviare {subject} a {to}"),
    };
    Ok((summary, details))
}

/// Writes the draft and, if asked, sends it.
async fn finish(
    ctx: Ctx,
    draft: DraftRow,
    files: Vec<AttachmentRow>,
    leaves: bool,
) -> ToolResult<Plan> {
    let account = draft.account_id;
    ctx.visible(Area::Mail, account, "Account").await?;
    if leaves {
        sendable(&DraftRow {
            state: "editing".into(),
            ..draft.clone()
        })?;
    }
    let (summary, details) = preview(&ctx, &draft, &files).await?;
    let plan = Plan::new(move || async move {
        let mut draft = draft;
        attach(&ctx, &mut draft, files).await?;
        let row = insert(&ctx, draft, !leaves).await?;
        if leaves {
            go(&ctx, row).await
        } else {
            draft_reply(
                &ctx,
                "Draft saved, not sent: the user finds it in Flymail.",
                &row,
            )
        }
    });
    Ok(if leaves {
        plan.need(account, Area::Mail, Level::Confirm)
            .sensitive(Limit::Sends)
            .about(summary, details)
    } else {
        plan.need(account, Area::Mail, Level::Drafts)
    })
}

async fn go(ctx: &Ctx, draft: DraftRow) -> ToolResult<Reply> {
    let (id, account) = (Prefix::Draft.id(draft.id), draft.account_id);
    let when = send(&ctx.app, draft, 0, true).await?;
    ctx.app.emit("drafts-changed", account);
    let mut reply = plain(&json!({
        "queued": true,
        "leaves_at": iso(when),
        "note": "Until then the user can take it back in Flymail.",
    }))?;
    reply.targets.push(id);
    Ok(reply)
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "snake_case")]
enum Signature {
    #[default]
    Default,
    None,
}

#[derive(Deserialize)]
struct Message {
    draft_id: Option<String>,
    account_id: Option<String>,
    to: Option<Vec<String>>,
    #[serde(default)]
    cc: Vec<String>,
    #[serde(default)]
    bcc: Vec<String>,
    subject: Option<String>,
    body_text: Option<String>,
    body_html: Option<String>,
    #[serde(default)]
    attachments: Vec<String>,
    template_id: Option<String>,
    #[serde(default)]
    signature: Signature,
}

/// `create_draft` and `send_message`.
pub async fn write(ctx: Ctx, raw: Map<String, Value>) -> ToolResult<Plan> {
    let leaves = ctx.tool.name == "send_message";
    let only_draft = raw.len() == 1;
    let a: Message = args(raw)?;
    if let Some(id) = &a.draft_id {
        if !only_draft {
            return Err(ToolError::invalid(
                "with draft_id no other field: change the draft with update_draft first",
            ));
        }
        return send_existing(ctx, id).await;
    }
    let template = match &a.template_id {
        Some(id) => {
            let id = Prefix::Template.parse(id)?;
            let all = ctx.store()?.read(drafts::list_templates).await?;
            let found = all.into_iter().find(|t| t.id == id);
            Some(found.ok_or_else(|| ToolError::not_found("Template"))?)
        }
        None => None,
    };
    let visible = ctx.accounts(Area::Mail).await?;
    let from = match &a.account_id {
        Some(id) => ctx.among(Area::Mail, Some(id)).await?[0],
        None => template
            .as_ref()
            .and_then(|t| t.account_id)
            .filter(|id| visible.iter().any(|v| v.id == *id))
            .or_else(|| visible.first().map(|v| v.id))
            .ok_or_else(|| ToolError::not_found("Mail account"))?,
    };
    let to = addresses(a.to.as_deref().unwrap_or_default())?;
    let first = to.first().cloned();
    let mut draft = prepare(&ctx.app, DraftMode::New, None, Some(from), to, "").await?;
    if let Some(t) = template {
        let me = visible
            .iter()
            .find(|v| v.id == from)
            .map(|v| v.display_name.clone())
            .filter(|n| !n.contains('@'))
            .unwrap_or_default();
        draft.subject = fill(&t.subject, first.as_ref(), &me, false);
        write_body(&mut draft, &fill(&t.body_html, first.as_ref(), &me, true));
        draft.attachments = t.attachments;
    }
    draft.cc = addresses(&a.cc)?;
    draft.bcc = addresses(&a.bcc)?;
    if let Some(s) = a.subject {
        draft.subject = s;
    }
    if let Some(b) = body(a.body_text.as_deref(), a.body_html.as_deref())? {
        write_body(&mut draft, &b);
    }
    if matches!(a.signature, Signature::None) {
        drop_signature(&mut draft);
    }
    let mut files = Vec::new();
    for id in &a.attachments {
        files.push(attachment(&ctx, id).await?.0);
    }
    finish(ctx, draft, files, leaves).await
}

/// A draft of Flymail, or the one behind a message of the drafts folder.
async fn draft_of(ctx: &Ctx, id: &str) -> ToolResult<DraftRow> {
    let row = if Prefix::Message.try_parse(id).is_some() {
        let m = message(ctx, id).await?;
        if !m.is_draft {
            return Err(ToolError::invalid("this message is not a draft"));
        }
        // Opening it may download it: not for who could not change it anyway.
        flymail_mcp_server::Need {
            account: m.account_id,
            area: Area::Mail,
            level: Level::Drafts,
        }
        .check(&ctx.profile)?;
        open_draft(&ctx.app, m.id).await?
    } else {
        let id = Prefix::Draft.parse(id)?;
        let found = ctx.store()?.read(move |c| drafts::get_draft(c, id)).await?;
        found.ok_or_else(|| ToolError::not_found("Draft"))?
    };
    ctx.visible(Area::Mail, row.account_id, "Draft").await?;
    Ok(row)
}

async fn send_existing(ctx: Ctx, id: &str) -> ToolResult<Plan> {
    let draft = draft_of(&ctx, id).await?;
    sendable(&draft)?;
    let (summary, details) = preview(&ctx, &draft, &[]).await?;
    let (account, target) = (draft.account_id, Prefix::Draft.id(draft.id));
    // If the draft changes while the user reads, it does not leave (see `compose::send`).
    Ok(Plan::new(move || async move { go(&ctx, draft).await })
        .need(account, Area::Mail, Level::Confirm)
        .sensitive(Limit::Sends)
        .touching(vec![target])
        .about(summary, details))
}

pub async fn update_draft(ctx: Ctx, raw: Map<String, Value>) -> ToolResult<Plan> {
    #[derive(Deserialize)]
    struct Args {
        draft_id: String,
        to: Option<Vec<String>>,
        cc: Option<Vec<String>>,
        bcc: Option<Vec<String>>,
        subject: Option<String>,
        body_text: Option<String>,
        body_html: Option<String>,
    }
    let a: Args = args(raw)?;
    let mut draft = draft_of(&ctx, &a.draft_id).await?;
    for (new, old) in [
        (&a.to, &mut draft.to),
        (&a.cc, &mut draft.cc),
        (&a.bcc, &mut draft.bcc),
    ] {
        if let Some(new) = new {
            *old = addresses(new)?;
        }
    }
    if let Some(s) = a.subject {
        draft.subject = s;
    }
    if let Some(b) = body(a.body_text.as_deref(), a.body_html.as_deref())? {
        write_body(&mut draft, &b);
    }
    let (account, target) = (draft.account_id, Prefix::Draft.id(draft.id));
    Ok(Plan::new(move || async move {
        let row = draft.clone();
        let saved = ctx
            .store()?
            .write(move |tx| {
                let saved = drafts::update_draft(tx, &row)?;
                if saved {
                    queue_upload(tx, &row)?;
                }
                Ok(saved)
            })
            .await?;
        if !saved {
            return Err(ToolError::invalid("the message is being sent"));
        }
        crate::commands::compose::flush(&ctx.app);
        ctx.app.emit("drafts-changed", account);
        draft_reply(&ctx, "Draft changed.", &draft)
    })
    .need(account, Area::Mail, Level::Drafts)
    .touching(vec![target]))
}

pub async fn delete_draft(ctx: Ctx, raw: Map<String, Value>) -> ToolResult<Plan> {
    #[derive(Deserialize)]
    struct Args {
        draft_id: String,
    }
    let a: Args = args(raw)?;
    let draft = draft_of(&ctx, &a.draft_id).await?;
    let (id, account) = (draft.id, draft.account_id);
    Ok(Plan::new(move || async move {
        discard(&ctx.app, id).await?;
        ctx.app.emit("drafts-changed", account);
        plain(&json!({ "done": true }))
    })
    .need(account, Area::Mail, Level::Confirm)
    .touching(vec![Prefix::Draft.id(id)]))
}

/// "3 marzo 2026 alle ore 10:20", as the interface writes it.
fn when(ms: i64) -> String {
    let t = chrono::DateTime::from_timestamp_millis(ms)
        .unwrap_or_default()
        .with_timezone(&Local);
    format!(
        "{} {} {} alle ore {}",
        t.day(),
        MONTHS[t.month0() as usize],
        t.year(),
        t.format("%H:%M")
    )
}

#[derive(Deserialize)]
struct Answer {
    message_id: String,
    to: Option<Vec<String>>,
    body_text: Option<String>,
    body_html: Option<String>,
    #[serde(default)]
    reply_all: bool,
    include_attachments: Option<bool>,
    #[serde(default)]
    send: bool,
}

/// `reply` and `forward`.
pub async fn answer(ctx: Ctx, raw: Map<String, Value>) -> ToolResult<Plan> {
    let a: Answer = args(raw)?;
    let m = message(&ctx, &a.message_id).await?;
    // Before downloading what to quote.
    flymail_mcp_server::Need {
        account: m.account_id,
        area: Area::Mail,
        level: if a.send {
            Level::Confirm
        } else {
            Level::Drafts
        },
    }
    .check(&ctx.profile)?;
    let forward = ctx.tool.name == "forward";
    let mode = match (forward, a.reply_all) {
        (true, _) => DraftMode::Forward,
        (_, true) => DraftMode::ReplyAll,
        _ => DraftMode::Reply,
    };
    let to = addresses(a.to.as_deref().unwrap_or_default())?;
    if forward && to.is_empty() {
        return Err(ToolError::invalid("forward needs recipients"));
    }
    let date = when(m.received_at);
    let account = Some(m.account_id);
    let mut draft = prepare(&ctx.app, mode, Some(m.id), account, to, &date).await?;
    if let Some(b) = body(a.body_text.as_deref(), a.body_html.as_deref())? {
        write_body(&mut draft, &b);
    } else if !forward {
        return Err(ToolError::invalid("a reply needs body_text or body_html"));
    }
    if a.include_attachments == Some(false) {
        draft.attachments.clear();
    }
    finish(ctx, draft, Vec::new(), a.send).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_as_people_write_them() {
        let a = address("Mario Rossi <mario@polito.it>").unwrap();
        assert_eq!(a.name.as_deref(), Some("Mario Rossi"));
        assert_eq!(a.email, "mario@polito.it");
        assert_eq!(address(" a@b.it ").unwrap().name, None);
        for bad in ["mario", "Mario <mario>", "a@b.it\nBcc: c@d.it", ""] {
            assert!(address(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn templates_are_filled_in() {
        let to = address("Anna De Luca <anna@polito.it>").unwrap();
        let text = "Ciao {{nome}} {{ cognome }}, {{ x }} {{boh}} {{ {{email}}";
        assert_eq!(
            fill(text, Some(&to), "Io", false),
            "Ciao Anna De Luca, {{ x }} {{boh}} {{ anna@polito.it"
        );
        assert_eq!(variables(text), ["nome", "cognome", "x", "boh", "email"]);
        assert_eq!(fill("{{mio_nome}}", None, "A & B", true), "A &amp; B");
        assert_eq!(fill("{{nome}}", None, "", true), "{{nome}}");
    }

    #[test]
    fn the_signature_stays_below_the_new_text() {
        let signature = "<div data-signature=\"2\">Io</div>";
        let mut d = DraftRow {
            body_html: format!("<p>vecchio</p>{signature}"),
            signature_id: Some(2),
            ..DraftRow::default()
        };
        let new = body(Some("Ciao\n<b>\n\nA presto"), None).unwrap().unwrap();
        write_body(&mut d, &new);
        assert_eq!(
            d.body_html,
            format!("<p>Ciao<br>&lt;b&gt;</p><p>A presto</p>{signature}")
        );
        drop_signature(&mut d);
        assert!(!d.body_html.contains("signature") && d.signature_id.is_none());
        let html = body(
            None,
            Some("<p onclick=\"x()\">Sì<script>x()</script><img src=\"https://a.it/b.png\"></p>"),
        );
        let html = html.unwrap().unwrap();
        assert!(html.contains("Sì") && !html.contains("x()"), "{html}");
        assert!(html.contains("src=\"https://a.it/b.png\""), "{html}");
        assert!(body(Some("a"), Some("b")).is_err());
    }
}
