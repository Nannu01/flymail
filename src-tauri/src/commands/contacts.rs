//! The address books (`docs/UI_SPEC.md` §11).

use flymail_calendar::EditError;
use flymail_contacts::edit as contact_edit;
use flymail_core::pim::ContactFields;
use flymail_store::contacts::{self, ContactRow};
use serde::Serialize;
use specta::Type;
use tauri::State;

use super::calendar::edit;
use super::mail::Id;
use crate::error::CommandResult;
use crate::pim::Kind;
use crate::state::AppState;

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct AddressBook {
    pub id: Id,
    pub account_id: Id,
    pub name: String,
    pub read_only: bool,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Contact {
    pub id: Id,
    pub book_id: Id,
    pub account_id: Id,
    pub display_name: String,
    pub fields: ContactFields,
    /// Served by `flymail-avatar`, as `contact:<id>`.
    pub has_photo: bool,
}

impl From<ContactRow> for Contact {
    fn from(c: ContactRow) -> Self {
        Self {
            id: Id(c.id),
            book_id: Id(c.book_id),
            account_id: Id(c.account_id),
            display_name: c.display_name,
            fields: c.fields,
            has_photo: c.has_photo,
        }
    }
}

pub(crate) fn told(state: &AppState) {
    if let Some(mail) = state.mail.get() {
        mail.pim().wake(None, Some(Kind::Contacts));
    }
}

#[tauri::command]
#[specta::specta]
pub async fn list_address_books(state: State<'_, AppState>) -> CommandResult<Vec<AddressBook>> {
    let rows = state.store()?.read(contacts::books).await?;
    Ok(rows
        .into_iter()
        .map(|b| AddressBook {
            id: Id(b.id),
            account_id: Id(b.account_id),
            name: b.name,
            read_only: b.read_only,
        })
        .collect())
}

/// Every contact: the interface sorts and searches them in memory.
#[tauri::command]
#[specta::specta]
pub async fn list_contacts(state: State<'_, AppState>) -> CommandResult<Vec<Contact>> {
    let rows = state.store()?.read(contacts::contacts).await?;
    Ok(rows.into_iter().map(Into::into).collect())
}

/// Saves a contact, new in `book` if `id` is missing. Returns its id.
#[tauri::command]
#[specta::specta]
pub async fn save_contact(
    state: State<'_, AppState>,
    id: Option<Id>,
    book: Id,
    fields: ContactFields,
) -> CommandResult<Id> {
    let saved = edit(state.store()?, move |tx| match id {
        Some(id) => {
            let current = contacts::contact(tx, id.0)?.ok_or(EditError::Gone)?;
            if current.book_id == book.0 {
                contact_edit::update(tx, id.0, &fields)?;
                return Ok(id.0);
            }
            // To another address book: a new contact there, and this one goes away.
            let new = contact_edit::create(tx, book.0, &fields)?;
            contact_edit::delete(tx, id.0)?;
            Ok(new)
        }
        None => contact_edit::create(tx, book.0, &fields),
    })
    .await?;
    told(&state);
    Ok(Id(saved))
}

#[tauri::command]
#[specta::specta]
pub async fn delete_contact(state: State<'_, AppState>, id: Id) -> CommandResult<()> {
    edit(state.store()?, move |tx| contact_edit::delete(tx, id.0)).await?;
    told(&state);
    Ok(())
}
