//! Address books and contacts (`docs/DATA_MODEL.md`). The queue of the changes is in `pim`.

use std::collections::HashMap;

use flymail_core::mail::Address;
use flymail_core::pim::{ContactFields, Labeled};
use rusqlite::{Connection, OptionalExtension, Row, Transaction, params};

use crate::StoreError;
use crate::mail::now_ms;

type Result<T> = std::result::Result<T, StoreError>;

#[derive(Debug, Clone)]
pub struct BookRow {
    pub id: i64,
    pub account_id: i64,
    pub remote_id: String,
    pub name: String,
    pub read_only: bool,
    pub sync_token: Option<String>,
    pub ctag: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ContactRecord {
    pub remote_id: String,
    pub etag: Option<String>,
    pub raw: Option<String>,
    pub fields: ContactFields,
    pub photo: Photo,
}

/// The picture of a contact, as its address book gives it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Photo {
    None,
    /// To download.
    Url(String),
    /// Ready, in WebP.
    Image(Vec<u8>),
}

#[derive(Debug, Clone)]
pub struct ContactRow {
    pub id: i64,
    pub book_id: i64,
    pub account_id: i64,
    pub remote_id: String,
    pub display_name: String,
    pub fields: ContactFields,
    pub has_photo: bool,
    pub etag: Option<String>,
    pub raw: Option<String>,
}

pub fn books(conn: &Connection) -> Result<Vec<BookRow>> {
    let mut stmt = conn.prepare_cached(
        "SELECT b.id, b.account_id, b.remote_id, b.name, b.read_only, b.sync_token, b.ctag
         FROM address_books b JOIN accounts a ON a.id = b.account_id
         WHERE a.use_contacts ORDER BY a.sort_order, a.id, b.id",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(BookRow {
            id: r.get(0)?,
            account_id: r.get(1)?,
            remote_id: r.get(2)?,
            name: r.get(3)?,
            read_only: r.get(4)?,
            sync_token: r.get(5)?,
            ctag: r.get(6)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Saves the address books of an account, `(remote id, name, read only)`, and forgets the
/// others.
pub fn save_books(
    tx: &Transaction<'_>,
    account: i64,
    all: &[(String, String, bool)],
) -> Result<bool> {
    let before = books(tx)?;
    let mut changed = false;
    for (remote, name, read_only) in all {
        changed |= tx.execute(
            "INSERT INTO address_books (account_id, remote_id, name, read_only)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT (account_id, remote_id) DO UPDATE SET name = ?3, read_only = ?4
             WHERE name <> ?3 OR read_only <> ?4",
            params![account, remote, name, read_only],
        )? > 0;
    }
    for old in before.iter().filter(|b| b.account_id == account) {
        if !all.iter().any(|(r, ..)| *r == old.remote_id) {
            tx.execute(
                "DELETE FROM pim_ops WHERE kind = 'contact' AND container = ?1",
                [old.id],
            )?;
            tx.execute("DELETE FROM address_books WHERE id = ?1", [old.id])?;
            changed = true;
        }
    }
    Ok(changed)
}

pub fn set_book_sync(
    tx: &Transaction<'_>,
    id: i64,
    token: Option<&str>,
    ctag: Option<&str>,
) -> Result<()> {
    tx.execute(
        "UPDATE address_books SET sync_token = ?2, ctag = ?3 WHERE id = ?1",
        params![id, token, ctag],
    )?;
    Ok(())
}

const CONTACT_COLUMNS: &str = "k.id, k.address_book_id, b.account_id, k.remote_id, k.display_name,
    k.given_name, k.family_name, k.nickname, k.organization, k.job_title, k.phones, k.addresses,
    k.birthday, k.notes, COALESCE(length(k.photo), 0) > 0, k.etag, k.vcard_raw,
    (SELECT json_group_array(json_object('label', COALESCE(m.label, ''), 'value', m.email)
                             ORDER BY m.position) FROM contact_emails m WHERE m.contact_id = k.id)";

fn contact_row(r: &Row<'_>) -> rusqlite::Result<ContactRow> {
    let text = |i: usize| -> rusqlite::Result<String> {
        Ok(r.get::<_, Option<String>>(i)?.unwrap_or_default())
    };
    let list = |i: usize| -> rusqlite::Result<Vec<Labeled>> {
        Ok(serde_json::from_str(&text(i)?).unwrap_or_default())
    };
    Ok(ContactRow {
        id: r.get(0)?,
        book_id: r.get(1)?,
        account_id: r.get(2)?,
        remote_id: r.get(3)?,
        display_name: r.get(4)?,
        fields: ContactFields {
            given_name: text(5)?,
            family_name: text(6)?,
            nickname: text(7)?,
            organization: text(8)?,
            job_title: text(9)?,
            phones: list(10)?,
            addresses: list(11)?,
            birthday: text(12)?,
            notes: text(13)?,
            emails: list(17)?,
        },
        has_photo: r.get(14)?,
        etag: r.get(15)?,
        raw: r.get(16)?,
    })
}

pub fn contacts(conn: &Connection) -> Result<Vec<ContactRow>> {
    let mut stmt = conn.prepare_cached(&format!(
        "SELECT {CONTACT_COLUMNS} FROM contacts k JOIN address_books b ON b.id = k.address_book_id
         JOIN accounts a ON a.id = b.account_id WHERE a.use_contacts"
    ))?;
    let rows = stmt.query_map([], contact_row)?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub fn contact(conn: &Connection, id: i64) -> Result<Option<ContactRow>> {
    Ok(conn
        .prepare_cached(&format!(
            "SELECT {CONTACT_COLUMNS} FROM contacts k
             JOIN address_books b ON b.id = k.address_book_id WHERE k.id = ?1"
        ))?
        .query_row([id], contact_row)
        .optional()?)
}

pub fn put_contact(tx: &Transaction<'_>, book: i64, c: &ContactRecord) -> Result<i64> {
    let f = &c.fields;
    let (url, image) = match &c.photo {
        Photo::None => (None, None),
        Photo::Url(u) => (Some(u.as_str()), None),
        Photo::Image(i) => (None, Some(i.as_slice())),
    };
    let id: i64 = tx
        .prepare_cached(
            "INSERT INTO contacts (address_book_id, remote_id, etag, vcard_raw, display_name,
               given_name, family_name, nickname, organization, job_title, phones, addresses,
               birthday, notes, photo, photo_url, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17)
             ON CONFLICT (address_book_id, remote_id) DO UPDATE SET etag = ?3, vcard_raw = ?4,
               display_name = ?5, given_name = ?6, family_name = ?7, nickname = ?8,
               organization = ?9, job_title = ?10, phones = ?11, addresses = ?12, birthday = ?13,
               notes = ?14, updated_at = ?17,
               photo = iif(?16 IS NOT NULL AND photo_url IS ?16, photo, ?15), photo_url = ?16
             RETURNING id",
        )?
        .query_row(
            params![
                book,
                c.remote_id,
                c.etag,
                c.raw,
                f.display_name(),
                f.given_name,
                f.family_name,
                f.nickname,
                f.organization,
                f.job_title,
                serde_json::to_string(&f.phones)?,
                serde_json::to_string(&f.addresses)?,
                f.birthday,
                f.notes,
                image,
                url,
                now_ms()
            ],
            |r| r.get(0),
        )?;
    put_emails(tx, id, &f.emails)?;
    Ok(id)
}

fn put_emails(tx: &Transaction<'_>, id: i64, emails: &[Labeled]) -> Result<()> {
    tx.execute("DELETE FROM contact_emails WHERE contact_id = ?1", [id])?;
    for (at, e) in emails.iter().enumerate() {
        tx.prepare_cached(
            "INSERT OR IGNORE INTO contact_emails (contact_id, email, label, is_primary, position)
             VALUES (?1, ?2, ?3, ?4, ?5)",
        )?
        .execute(params![
            id,
            e.value.trim(),
            e.label,
            at == 0,
            i64::try_from(at).unwrap_or(0)
        ])?;
    }
    Ok(())
}

/// Changes the fields of a contact here, before the server knows.
pub fn edit_contact(tx: &Transaction<'_>, id: i64, f: &ContactFields) -> Result<()> {
    tx.execute(
        "UPDATE contacts SET display_name = ?2, given_name = ?3, family_name = ?4, nickname = ?5,
           organization = ?6, job_title = ?7, phones = ?8, addresses = ?9, birthday = ?10,
           notes = ?11, updated_at = ?12 WHERE id = ?1",
        params![
            id,
            f.display_name(),
            f.given_name,
            f.family_name,
            f.nickname,
            f.organization,
            f.job_title,
            serde_json::to_string(&f.phones)?,
            serde_json::to_string(&f.addresses)?,
            f.birthday,
            f.notes,
            now_ms()
        ],
    )?;
    put_emails(tx, id, &f.emails)
}

/// The server gave its own id to a contact made here.
pub fn rename_contact(tx: &Transaction<'_>, book: i64, from: &str, to: &str) -> Result<()> {
    // It may have come back from the server already.
    tx.execute(
        "DELETE FROM contacts WHERE address_book_id = ?1 AND remote_id = ?2
           AND EXISTS (SELECT 1 FROM contacts WHERE address_book_id = ?1 AND remote_id = ?3)",
        params![book, to, from],
    )?;
    tx.execute(
        "UPDATE contacts SET remote_id = ?3 WHERE address_book_id = ?1 AND remote_id = ?2",
        params![book, from, to],
    )?;
    tx.execute(
        "UPDATE pim_ops SET target = ?3 WHERE kind = 'contact' AND container = ?1 AND target = ?2",
        params![book, from, to],
    )?;
    Ok(())
}

pub fn delete_contact(tx: &Transaction<'_>, book: i64, remote: &str) -> Result<bool> {
    Ok(tx.execute(
        "DELETE FROM contacts WHERE address_book_id = ?1 AND remote_id = ?2",
        params![book, remote],
    )? > 0)
}

pub fn contact_etags(conn: &Connection, book: i64) -> Result<HashMap<String, String>> {
    let mut stmt = conn.prepare_cached(
        "SELECT remote_id, COALESCE(etag, '') FROM contacts WHERE address_book_id = ?1",
    )?;
    let rows = stmt.query_map([book], |r| Ok((r.get(0)?, r.get(1)?)))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Pictures still to download: `(contact, url)`.
pub fn photos_to_get(conn: &Connection, account: i64, limit: u32) -> Result<Vec<(i64, String)>> {
    let mut stmt = conn.prepare_cached(
        "SELECT k.id, k.photo_url FROM contacts k JOIN address_books b ON b.id = k.address_book_id
         WHERE b.account_id = ?1 AND k.photo_url IS NOT NULL AND k.photo IS NULL LIMIT ?2",
    )?;
    let rows = stmt.query_map(params![account, limit], |r| Ok((r.get(0)?, r.get(1)?)))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Saves a downloaded picture; an empty one says there is nothing to download.
pub fn set_photo(tx: &Transaction<'_>, id: i64, url: &str, webp: &[u8]) -> Result<()> {
    tx.execute(
        "UPDATE contacts SET photo = ?3 WHERE id = ?1 AND photo_url = ?2",
        params![id, url, webp],
    )?;
    Ok(())
}

pub fn photo(conn: &Connection, id: i64) -> Result<Option<Vec<u8>>> {
    Ok(conn
        .query_row(
            "SELECT photo FROM contacts WHERE id = ?1 AND length(photo) > 0",
            [id],
            |r| r.get(0),
        )
        .optional()?)
}

/// The picture the user's address books have for an email address.
pub fn photo_of(conn: &Connection, email: &str) -> Result<Option<Vec<u8>>> {
    Ok(conn
        .prepare_cached(
            "SELECT k.photo FROM contact_emails m JOIN contacts k ON k.id = m.contact_id
             JOIN address_books b ON b.id = k.address_book_id
             JOIN accounts a ON a.id = b.account_id
             WHERE m.email = ?1 AND length(k.photo) > 0 AND a.use_contacts ORDER BY k.id LIMIT 1",
        )?
        .query_row([email], |r| r.get(0))
        .optional()?)
}

/// Records addresses the provider remembers for the user, for the suggestions.
pub fn note_other_addresses(tx: &Transaction<'_>, all: &[Address]) -> Result<()> {
    for a in all {
        tx.prepare_cached(
            "INSERT INTO known_addresses (email, name, last_used_at) VALUES (?1, ?2, 0)
             ON CONFLICT (email) DO UPDATE SET name = COALESCE(name, ?2)",
        )?
        .execute(params![a.email.to_lowercase(), a.name])?;
    }
    Ok(())
}
