//! Address books.

use flymail_contacts::edit;
use flymail_core::agents::{Area, Details, Level};
use flymail_core::pim::{ContactFields, Labeled};
use flymail_mcp_server::{Plan, Prefix, ToolError, ToolResult};
use flymail_store::contacts::{self as repo, ContactRow};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::ctx::{Ctx, args, plain};
use crate::commands::calendar::plain as simple;
use crate::commands::contacts as commands;

fn contact_json(c: &ContactRow) -> Value {
    let f = &c.fields;
    let mut out = json!({
        "contact_id": Prefix::Contact.id(c.id),
        "account_id": Prefix::Account.id(c.account_id),
        "address_book_id": Prefix::Book.id(c.book_id),
        "name": c.display_name,
        "given_name": f.given_name, "family_name": f.family_name, "nickname": f.nickname,
        "organization": f.organization, "job_title": f.job_title,
        "emails": f.emails, "phones": f.phones, "addresses": f.addresses,
        "birthday": f.birthday, "notes": f.notes,
    });
    if let Some(o) = out.as_object_mut() {
        o.retain(|_, v| v != "" && v != &json!([]));
    }
    out
}

fn says(f: &ContactFields) -> String {
    let mut all = vec![
        &f.given_name,
        &f.family_name,
        &f.nickname,
        &f.organization,
        &f.job_title,
        &f.notes,
    ];
    for list in [&f.emails, &f.phones, &f.addresses] {
        all.extend(list.iter().map(|l| &l.value));
    }
    let all: Vec<&str> = all.into_iter().map(String::as_str).collect();
    simple(&all.join(" "))
}

pub async fn search(ctx: Ctx, raw: Map<String, Value>) -> ToolResult<Plan> {
    #[derive(Deserialize)]
    struct Args {
        #[serde(default)]
        query: String,
        limit: Option<usize>,
    }
    let a: Args = args(raw)?;
    let accounts = ctx.among(Area::Contacts, None).await?;
    let words: Vec<String> = a.query.split_whitespace().map(simple).collect();
    let limit = a.limit.unwrap_or(20).clamp(1, 200);
    Ok(Plan::new(move || async move {
        let all = ctx.store()?.read(repo::contacts).await?;
        let mut found: Vec<&ContactRow> = all
            .iter()
            .filter(|c| accounts.contains(&c.account_id))
            .filter(|c| {
                let says = says(&c.fields);
                words.iter().all(|w| says.contains(w.as_str()))
            })
            .collect();
        let total = found.len();
        found.truncate(limit);
        let note = if total > limit {
            format!("The first {limit} of {total} contacts.")
        } else {
            format!("{total} contacts.")
        };
        let found: Vec<Value> = found.into_iter().map(contact_json).collect();
        ctx.found(&note, &found)
    }))
}

/// A contact the profile can see.
async fn contact(ctx: &Ctx, id: &str) -> ToolResult<ContactRow> {
    let id = Prefix::Contact.parse(id)?;
    let found = ctx.store()?.read(move |c| repo::contact(c, id)).await?;
    let c = found.ok_or_else(|| ToolError::not_found("Contact"))?;
    ctx.visible(Area::Contacts, c.account_id, "Contact").await?;
    Ok(c)
}

#[derive(Deserialize)]
struct Id {
    contact_id: String,
}

pub async fn get(ctx: Ctx, raw: Map<String, Value>) -> ToolResult<Plan> {
    let a: Id = args(raw)?;
    let c = contact(&ctx, &a.contact_id).await?;
    let account = c.account_id;
    Ok(
        Plan::new(move || async move { ctx.found("One contact.", &contact_json(&c)) })
            .need(account, Area::Contacts, Level::Read)
            .touching(vec![a.contact_id]),
    )
}

#[derive(Deserialize)]
struct Fields {
    address_book_id: Option<String>,
    contact_id: Option<String>,
    given_name: Option<String>,
    family_name: Option<String>,
    nickname: Option<String>,
    organization: Option<String>,
    job_title: Option<String>,
    emails: Option<Vec<Labeled>>,
    phones: Option<Vec<Labeled>>,
    addresses: Option<Vec<Labeled>>,
    birthday: Option<String>,
    notes: Option<String>,
}

impl Fields {
    /// Writes over `f` what was given.
    fn over(self, f: &mut ContactFields) -> ToolResult<()> {
        if let Some(b) = self
            .birthday
            .as_deref()
            .map(str::trim)
            .filter(|b| !b.is_empty())
        {
            // Without the year, one where 29 February exists.
            let whole = b
                .strip_prefix("--")
                .map_or(b.to_owned(), |d| format!("2000-{d}"));
            if whole.parse::<chrono::NaiveDate>().is_err() {
                return Err(ToolError::invalid("birthday: YYYY-MM-DD or --MM-DD"));
            }
        }
        for (new, old) in [
            (self.given_name, &mut f.given_name),
            (self.family_name, &mut f.family_name),
            (self.nickname, &mut f.nickname),
            (self.organization, &mut f.organization),
            (self.job_title, &mut f.job_title),
            (self.birthday, &mut f.birthday),
            (self.notes, &mut f.notes),
        ] {
            if let Some(new) = new {
                new.trim().clone_into(old);
            }
        }
        for (new, old) in [
            (self.emails, &mut f.emails),
            (self.phones, &mut f.phones),
            (self.addresses, &mut f.addresses),
        ] {
            if let Some(mut new) = new {
                new.retain(|l| !l.value.trim().is_empty());
                *old = new;
            }
        }
        if let Some(wrong) = f
            .emails
            .iter()
            .find(|e| !flymail_mail::compose::valid_address(e.value.trim()))
        {
            return Err(ToolError::invalid(format!(
                "\"{}\" is not an address",
                wrong.value
            )));
        }
        Ok(())
    }
}

fn details(f: &ContactFields) -> Details {
    let list = |l: &[Labeled]| {
        l.iter()
            .map(|l| l.value.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    };
    Details::default()
        .fact("Email", list(&f.emails))
        .fact("Telefono", list(&f.phones))
        .fact("Azienda", f.organization.clone())
}

fn changed(ctx: &Ctx, account: i64) {
    commands::told(&ctx.app);
    ctx.app.emit("contacts-changed", account);
}

pub async fn create(ctx: Ctx, raw: Map<String, Value>) -> ToolResult<Plan> {
    let a: Fields = args(raw)?;
    let accounts = ctx.among(Area::Contacts, None).await?;
    let books = ctx.store()?.read(repo::books).await?;
    let mut seen = books.iter().filter(|b| accounts.contains(&b.account_id));
    let book = match &a.address_book_id {
        Some(id) => {
            let id = Prefix::Book.parse(id)?;
            seen.find(|b| b.id == id)
        }
        None => seen.find(|b| !b.read_only),
    };
    let book = book.ok_or_else(|| ToolError::not_found("Address book"))?;
    let (id, account) = (book.id, book.account_id);
    let mut f = ContactFields::default();
    a.over(&mut f)?;
    if f == ContactFields::default() {
        return Err(ToolError::invalid("the contact is empty"));
    }
    let summary = format!("Aggiungere il contatto «{}»", f.display_name());
    let about = details(&f);
    Ok(Plan::new(move || async move {
        let new = ctx.edit(move |tx| edit::create(tx, id, &f)).await?;
        changed(&ctx, account);
        let id = Prefix::Contact.id(new);
        let mut reply = plain(&json!({ "done": true, "contact_id": id }))?;
        reply.targets.push(id);
        Ok(reply)
    })
    .need(account, Area::Contacts, Level::Confirm)
    .about(summary, about))
}

pub async fn update(ctx: Ctx, raw: Map<String, Value>) -> ToolResult<Plan> {
    let a: Fields = args(raw)?;
    let c = contact(&ctx, a.contact_id.as_deref().unwrap_or_default()).await?;
    let (id, account) = (c.id, c.account_id);
    let mut f = c.fields.clone();
    a.over(&mut f)?;
    if f == c.fields {
        return Err(ToolError::invalid("nothing to change"));
    }
    let summary = format!("Modificare il contatto «{}»", c.display_name);
    let about = details(&f);
    Ok(Plan::new(move || async move {
        ctx.edit(move |tx| edit::update(tx, id, &f)).await?;
        changed(&ctx, account);
        plain(&json!({ "done": true, "contact_id": Prefix::Contact.id(id) }))
    })
    .need(account, Area::Contacts, Level::Confirm)
    .touching(vec![Prefix::Contact.id(id)])
    .about(summary, about))
}

pub async fn delete(ctx: Ctx, raw: Map<String, Value>) -> ToolResult<Plan> {
    let a: Id = args(raw)?;
    let c = contact(&ctx, &a.contact_id).await?;
    let (id, account) = (c.id, c.account_id);
    let summary = format!("Eliminare il contatto «{}»", c.display_name);
    Ok(Plan::new(move || async move {
        ctx.edit(move |tx| edit::delete(tx, id)).await?;
        changed(&ctx, account);
        plain(&json!({ "done": true }))
    })
    .need(account, Area::Contacts, Level::Confirm)
    .touching(vec![a.contact_id])
    .about(summary, details(&c.fields))
    // It does not come back, on any device.
    .sensitive(flymail_mcp_server::Limit::Changes))
}
