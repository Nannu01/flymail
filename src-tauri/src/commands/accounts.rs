//! Adding, reconnecting, editing and removing accounts (`docs/UI_SPEC.md` §13).

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use flymail_auth::google::{self, ClientCredentials, Endpoints};
use flymail_core::mail::Services;
use flymail_core::{SecretError, SecretKey, SecretStore};
use flymail_store::mail::{self as repo, NewAccount};
use flymail_store::{Store, ops, servers};
use serde::Serialize;
use specta::Type;
use tauri::{AppHandle, Emitter, State};
use tauri_plugin_opener::OpenerExt;
use zeroize::Zeroizing;

use super::mail::{Account, Id};
use crate::error::{CommandError, CommandResult, ErrorKind};
use crate::pim::Kind;
use crate::state::{self, AppState};
use crate::sync::{AccountEvent, IMAP_PASSWORD, SMTP_PASSWORD, load_google_client};

const REFRESH: &str = "oauth-refresh";
/// Base64 of a 10 MB picture.
const MAX_PHOTO: usize = 14 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct GoogleClientInfo {
    pub saved: bool,
    /// Shown so the user can tell which project is in use; the secret never leaves the backend.
    pub client_id: Option<String>,
}

pub(super) async fn keychain<T: Send + 'static>(
    f: impl FnOnce(&flymail_auth::SystemStore) -> Result<T, SecretError> + Send + 'static,
) -> CommandResult<T> {
    tokio::task::spawn_blocking(move || f(&state::keychain()))
        .await
        .map_err(|e| CommandError::new(ErrorKind::Keychain, e.to_string()))?
        .map_err(Into::into)
}

#[tauri::command]
#[specta::specta]
pub async fn google_client_info() -> CommandResult<GoogleClientInfo> {
    let client = tokio::task::spawn_blocking(load_google_client)
        .await
        .map_err(|e| CommandError::new(ErrorKind::Keychain, e.to_string()))??;
    Ok(GoogleClientInfo {
        saved: client.is_some(),
        client_id: client.as_ref().map(|c| c.client_id.clone()),
    })
}

/// Saves the OAuth client of the user's Google Cloud project (`docs/SETUP_GOOGLE.md`).
#[tauri::command]
#[specta::specta]
pub async fn save_google_client(
    state: State<'_, AppState>,
    client_id: String,
    client_secret: String,
) -> CommandResult<GoogleClientInfo> {
    let secret = Zeroizing::new(client_secret);
    let creds = ClientCredentials::parse(&client_id, &secret).map_err(|field| {
        let what = if field == "client_id" {
            "L'ID client deve finire con .apps.googleusercontent.com"
        } else {
            "Il client secret non sembra valido"
        };
        CommandError::new(ErrorKind::GoogleBadClient, what)
    })?;
    let json = Zeroizing::new(
        serde_json::to_vec(&creds)
            .map_err(|e| CommandError::new(ErrorKind::Invalid, e.to_string()))?,
    );
    keychain(move |k| k.set(&SecretKey::google_client(), &json)).await?;
    // Accounts waiting for a client (or using the old one) start again.
    if let Ok(mail) = state.mail() {
        mail.start_all().await;
    }
    Ok(GoogleClientInfo {
        saved: true,
        client_id: Some(creds.client_id.clone()),
    })
}

/// Opens Google's consent page in the browser and waits for it (up to 10 minutes).
///
/// Without `account` it adds a new account named `label` with `color`; with `account` it
/// reconnects that one, which must be the same Google account. Connecting an address that is
/// already there reconnects it. `services` is what to use of it (as it is now, or everything,
/// when missing): Google is asked for the permissions these need.
#[tauri::command]
#[specta::specta]
pub async fn connect_google(
    app: AppHandle,
    state: State<'_, AppState>,
    account: Option<Id>,
    label: String,
    color: String,
    services: Option<Services>,
) -> CommandResult<Account> {
    let store = state.store()?.clone();
    let existing = match account {
        Some(id) => Some(
            store
                .read(move |c| repo::get_account(c, id.0))
                .await?
                .ok_or_else(|| CommandError::new(ErrorKind::NotFound, "account not found"))?,
        ),
        None => None,
    };
    let creds = tokio::task::spawn_blocking(load_google_client)
        .await
        .map_err(|e| CommandError::new(ErrorKind::Keychain, e.to_string()))??
        .ok_or_else(|| CommandError::new(ErrorKind::GoogleNoClient, "no Google client"))?;

    let services = services
        .or(existing.as_ref().map(|a| a.services))
        .unwrap_or_default();
    check_services(services)?;
    let http = flymail_net::http_client();
    let pending = google::authorize(
        http,
        creds,
        Endpoints::default(),
        existing.as_ref().map(|a| a.email.as_str()),
        services,
    )
    .await?;
    app.opener()
        .open_url(pending.url.as_str(), None::<&str>)
        .map_err(|e| CommandError::new(ErrorKind::Invalid, e.to_string()))?;

    let (cancel_tx, cancel_rx) = tokio::sync::oneshot::channel();
    if let Ok(mut slot) = state.pending_auth.lock() {
        // A second "Connect" replaces the first consent.
        if let Some(old) = slot.replace(cancel_tx) {
            let _ = old.send(());
        }
    }
    let grant = tokio::select! {
        grant = pending.finish(google::CONSENT_TIMEOUT) => grant?,
        _ = cancel_rx => {
            return Err(CommandError::new(ErrorKind::GoogleCancelled, "cancelled"));
        }
    };
    if let Ok(mut slot) = state.pending_auth.lock() {
        slot.take();
    }

    let email = grant.email.to_lowercase();
    if let Some(a) = &existing
        && !a.email.eq_ignore_ascii_case(&email)
    {
        return Err(CommandError::new(
            ErrorKind::GoogleWrongAccount,
            format!("expected {}", a.email),
        ));
    }
    let lookup = email.clone();
    let id = if let Some(a) = &existing {
        a.id
    } else if let Some(id) = store
        .read(move |c| repo::find_account(c, "gmail", &lookup))
        .await?
    {
        id
    } else {
        let new = NewAccount {
            provider: "gmail".into(),
            email: email.clone(),
            display_name: grant.name.clone().unwrap_or_else(|| email.clone()),
            label: clean_label(&label)?,
            color: clean_color(&color)?,
        };
        store
            .write(move |tx| repo::insert_account(tx, &new))
            .await?
    };
    let refresh = grant.refresh_token.clone();
    let saved =
        keychain(move |k| k.set(&SecretKey::for_account(id, REFRESH), refresh.as_bytes())).await;
    if let Err(e) = saved {
        if existing.is_none() {
            let _ = store.write(move |tx| repo::delete_account(tx, id)).await;
        }
        return Err(e);
    }
    store
        .write(move |tx| {
            repo::set_services(tx, id, services)?;
            repo::set_account_status(tx, id, "syncing", None)
        })
        .await?;
    let row = store
        .read(move |c| repo::get_account(c, id))
        .await?
        .ok_or_else(|| CommandError::new(ErrorKind::NotFound, "account not found"))?;
    state.mail()?.start(&row).await?;
    tracing::info!(account = id, "Google account connected");
    Ok(row.into())
}

/// Stops the consent in progress (the browser tab stays open; Google's answer is ignored).
#[tauri::command]
#[specta::specta]
pub fn cancel_google_auth(state: State<'_, AppState>) {
    if let Some(tx) = state.pending_auth.lock().ok().and_then(|mut s| s.take()) {
        let _ = tx.send(());
    }
}

#[tauri::command]
#[specta::specta]
pub async fn update_account(
    state: State<'_, AppState>,
    id: Id,
    label: String,
    color: String,
    icon: String,
) -> CommandResult<Account> {
    let label = clean_label(&label)?;
    let color = clean_color(&color)?;
    let icon = clean_icon(&icon)?;
    let store = state.store()?;
    let found = store
        .write(move |tx| repo::update_account_appearance(tx, id.0, &label, &color, &icon))
        .await?;
    account_after(store, id, found).await
}

async fn account_after(store: &Store, id: Id, found: bool) -> CommandResult<Account> {
    let account = if found {
        store.read(move |c| repo::get_account(c, id.0)).await?
    } else {
        None
    };
    account
        .map(Into::into)
        .ok_or_else(|| CommandError::new(ErrorKind::NotFound, "account not found"))
}

/// Uses a picture of the user's for an account. `data` is the file in base64.
#[tauri::command]
#[specta::specta]
pub async fn set_account_photo(
    state: State<'_, AppState>,
    id: Id,
    data: String,
) -> CommandResult<Account> {
    let invalid = || CommandError::new(ErrorKind::Invalid, "L'immagine non è leggibile");
    if data.len() > MAX_PHOTO {
        return Err(CommandError::new(
            ErrorKind::TooLarge,
            "immagine troppo grande",
        ));
    }
    let bytes = BASE64.decode(data).map_err(|_| invalid())?;
    let webp = flymail_contacts::avatar::photo(bytes)
        .await
        .ok_or_else(invalid)?;
    let store = state.store()?;
    let found = store
        .write(move |tx| repo::set_account_photo(tx, id.0, &webp))
        .await?;
    account_after(store, id, found).await
}

pub(super) fn check_services(s: Services) -> CommandResult<()> {
    if s.any() {
        Ok(())
    } else {
        Err(CommandError::new(
            ErrorKind::Invalid,
            "Scegli almeno una cosa tra posta, calendari e contatti",
        ))
    }
}

/// Chooses what to use of an account: mail, calendars, contacts. What is turned off is no
/// longer synchronized nor shown; what was downloaded stays, ready to come back.
#[tauri::command]
#[specta::specta]
pub async fn set_account_services(
    app: AppHandle,
    state: State<'_, AppState>,
    id: Id,
    services: Services,
) -> CommandResult<Account> {
    check_services(services)?;
    let store = state.store()?.clone();
    let (sending, dav, provider) = store
        .read(move |c| {
            Ok((
                ops::sends_waiting(c, id.0)?,
                servers::dav_urls(c, id.0)?,
                repo::get_account(c, id.0)?.map(|a| a.provider),
            ))
        })
        .await?;
    if !services.mail {
        let refuse = |why: &str| Err(CommandError::new(ErrorKind::Invalid, why));
        if sending {
            return refuse("Ci sono ancora messaggi da inviare da questo account");
        }
        let useful = (services.calendar && dav.calendars.is_some())
            || (services.contacts && dav.contacts.is_some());
        if provider.as_deref() == Some("imap") && !useful {
            return refuse(
                "Senza posta non resterebbe niente: prima aggiungi i calendari o i contatti dalla connessione dell'account",
            );
        }
    }
    let found = store
        .write(move |tx| repo::set_services(tx, id.0, services))
        .await?;
    let row = store.read(move |c| repo::get_account(c, id.0)).await?;
    if let Some(row) = row {
        let mail = state.mail()?;
        mail.start(&row).await?;
        let _ = app.emit("mail-changed", AccountEvent { account_id: id.0 });
        mail.pim().changed(id.0, Kind::Calendar);
        mail.pim().changed(id.0, Kind::Contacts);
    }
    account_after(&store, id, found).await
}

/// The order of the accounts everywhere: sidebar, settings, ⌘1…9.
#[tauri::command]
#[specta::specta]
pub async fn order_accounts(state: State<'_, AppState>, ids: Vec<Id>) -> CommandResult<()> {
    let ids: Vec<i64> = ids.into_iter().map(|i| i.0).collect();
    state
        .store()?
        .write(move |tx| repo::order_accounts(tx, &ids))
        .await?;
    Ok(())
}

/// Removes the account, its cached mail and its keychain entries. Nothing changes on the server.
#[tauri::command]
#[specta::specta]
pub async fn remove_account(state: State<'_, AppState>, id: Id) -> CommandResult<()> {
    let store = state.store()?.clone();
    if let Ok(mail) = state.mail() {
        mail.stop(id.0);
    }
    keychain(move |k| {
        for name in [REFRESH, IMAP_PASSWORD, SMTP_PASSWORD] {
            match k.delete(&SecretKey::for_account(id.0, name)) {
                Ok(()) | Err(SecretError::NotFound) => {}
                Err(e) => return Err(e),
            }
        }
        Ok(())
    })
    .await?;
    store
        .write(move |tx| repo::delete_account(tx, id.0))
        .await?;
    tracing::info!(account = id.0, "account removed");
    Ok(())
}

pub(super) fn clean_label(label: &str) -> CommandResult<String> {
    let label = label.trim();
    if label.is_empty() || label.chars().count() > 40 {
        return Err(CommandError::new(
            ErrorKind::Invalid,
            "Il nome dell'account deve avere da 1 a 40 caratteri",
        ));
    }
    Ok(label.to_owned())
}

fn clean_icon(icon: &str) -> CommandResult<String> {
    let named = icon.strip_prefix("icon:").is_some_and(|n| {
        !n.is_empty() && n.len() <= 24 && n.chars().all(|c| c.is_ascii_lowercase() || c == '-')
    });
    if named || ["auto", "letter", "photo"].contains(&icon) {
        Ok(icon.to_owned())
    } else {
        Err(CommandError::new(ErrorKind::Invalid, "icona non valida"))
    }
}

/// `palette:<id>` or `oklch(L C H)`, as the frontend's color picker produces.
pub(super) fn clean_color(color: &str) -> CommandResult<String> {
    let color = color.trim();
    let palette = color.strip_prefix("palette:").is_some_and(|id| {
        !id.is_empty() && id.len() <= 16 && id.chars().all(|c| c.is_ascii_lowercase())
    });
    let oklch = color
        .strip_prefix("oklch(")
        .and_then(|rest| rest.strip_suffix(')'))
        .is_some_and(|inner| {
            let parts: Vec<&str> = inner.split_whitespace().collect();
            parts.len() == 3
                && parts
                    .iter()
                    .all(|p| p.parse::<f64>().is_ok_and(f64::is_finite))
        });
    if palette || oklch {
        Ok(color.to_owned())
    } else {
        Err(CommandError::new(ErrorKind::Invalid, "colore non valido"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_and_labels_are_checked() {
        assert!(clean_color("palette:blue").is_ok());
        assert!(clean_color("oklch(0.6 0.15 250)").is_ok());
        assert!(clean_color("red; background:url(x)").is_err());
        assert!(clean_color("oklch(0.6 0.15 x)").is_err());
        assert_eq!(clean_label("  PoliTo  ").unwrap(), "PoliTo");
        assert!(clean_label("   ").is_err());
        assert!(clean_icon("icon:graduation-cap").is_ok());
        assert!(clean_icon("icon:<b>").is_err());
    }
}
