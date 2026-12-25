//! What the user does to contacts: applied here at once and queued for the server.

use flymail_calendar::edit::EditError;
use flymail_calendar::google::new_id;
use flymail_core::pim::ContactFields;
use flymail_store::contacts::{self, BookRow, ContactRecord, Photo};
use flymail_store::pim::{self, Change};
use flymail_store::rusqlite::{Connection, Transaction};

type Result<T> = std::result::Result<T, EditError>;

fn book(conn: &Connection, id: i64) -> Result<BookRow> {
    let book = contacts::books(conn)?
        .into_iter()
        .find(|b| b.id == id)
        .ok_or(EditError::Gone)?;
    if book.read_only {
        return Err(EditError::ReadOnly);
    }
    Ok(book)
}

/// Empty lines of the form are not values.
fn tidy(fields: &ContactFields) -> ContactFields {
    let mut f = fields.clone();
    for list in [&mut f.emails, &mut f.phones, &mut f.addresses] {
        list.retain(|l| !l.value.trim().is_empty());
    }
    f
}

pub fn create(tx: &Transaction<'_>, book_id: i64, fields: &ContactFields) -> Result<i64> {
    let book = book(tx, book_id)?;
    let fields = tidy(fields);
    let id = new_id();
    let remote_id = if book.remote_id.starts_with("http") {
        format!("{}/{id}.vcf", book.remote_id.trim_end_matches('/'))
    } else {
        id
    };
    let saved = contacts::put_contact(
        tx,
        book.id,
        &ContactRecord {
            remote_id: remote_id.clone(),
            etag: None,
            raw: None,
            fields: fields.clone(),
            photo: Photo::None,
        },
    )?;
    let change = Change::CreateContact {
        fields,
        tried: false,
    };
    pim::queue(tx, book.account_id, book.id, &remote_id, &change)?;
    Ok(saved)
}

pub fn update(tx: &Transaction<'_>, id: i64, fields: &ContactFields) -> Result<()> {
    let row = contacts::contact(tx, id)?.ok_or(EditError::Gone)?;
    let book = book(tx, row.book_id)?;
    let new = tidy(fields);
    if new == row.fields {
        return Ok(());
    }
    contacts::edit_contact(tx, id, &new)?;
    let change = Change::UpdateContact {
        old: row.fields,
        new,
    };
    Ok(pim::queue(
        tx,
        book.account_id,
        book.id,
        &row.remote_id,
        &change,
    )?)
}

pub fn delete(tx: &Transaction<'_>, id: i64) -> Result<()> {
    let row = contacts::contact(tx, id)?.ok_or(EditError::Gone)?;
    let book = book(tx, row.book_id)?;
    contacts::delete_contact(tx, book.id, &row.remote_id)?;
    Ok(pim::queue(
        tx,
        book.account_id,
        book.id,
        &row.remote_id,
        &Change::DeleteContact,
    )?)
}
