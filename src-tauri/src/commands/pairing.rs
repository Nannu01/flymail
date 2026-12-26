//! A phone in one shot: the computer shows a QR code with what a new device has no way to know,
//! and the phone reads it. The mail password or the consent of Google are still the user's to
//! give, there (`docs/SECURITY.md` §2.4).

use flymail_auth::google::ClientCredentials;
use flymail_core::server::Protocol;
use flymail_core::{SecretError, SecretKey, SecretStore as _};
use flymail_store::{mail as repo, servers};
use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::State;
use zeroize::Zeroizing;

use super::accounts::keychain;
use super::devices::{AccountElsewhere, sync};
use crate::error::{CommandError, CommandResult, ErrorKind};
use crate::state::AppState;
use crate::sync::load_google_client;
use crate::updates::Token;

/// Before the data, so that other codes are not mistaken for these.
const PREFIX: &str = "flymail-pair:1:";

/// All of it is secret: never logged, never saved but in the keychain.
#[derive(Serialize, Deserialize)]
struct Pairing {
    /// Of the data shared between the devices.
    code: Zeroizing<String>,
    /// The account that holds them.
    account: AccountElsewhere,
    google: Option<ClientCredentials>,
    /// The token that downloads the new versions.
    updates: Option<Zeroizing<String>>,
}

/// A QR code to draw: `path` is that of an SVG as large as `size`.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct QrCode {
    pub size: u32,
    pub path: String,
}

/// What the phone read.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Scanned {
    /// The account to connect to find the other devices.
    pub account: AccountElsewhere,
    /// It is already here.
    pub here: bool,
}

fn draw(text: &str) -> CommandResult<QrCode> {
    use std::fmt::Write as _;

    let code = qrcode::QrCode::with_error_correction_level(text, qrcode::EcLevel::L)
        .map_err(|e| CommandError::new(ErrorKind::Invalid, e.to_string()))?;
    let size = code.width();
    let mut path = String::new();
    for (y, row) in code.to_colors().chunks(size).enumerate() {
        let mut x = 0;
        for run in row.chunk_by(|a, b| a == b) {
            if run[0] == qrcode::Color::Dark {
                let _ = write!(path, "M{x} {y}h{n}v1h-{n}z", n = run.len());
            }
            x += run.len();
        }
    }
    Ok(QrCode {
        size: u32::try_from(size).unwrap_or_default(),
        path,
    })
}

fn read(text: &str) -> Option<Pairing> {
    let mut pairing: Pairing = serde_json::from_str(text.strip_prefix(PREFIX)?).ok()?;
    // Whoever made the code, these must have the shape of what they are.
    flymail_mail::devices::Key::from_code(&pairing.code)?;
    if let Some(google) = &pairing.google {
        ClientCredentials::parse(&google.client_id, &google.client_secret).ok()?;
    }
    pairing.updates = pairing.updates.filter(|t| Token::parse(t).is_ok());
    Some(pairing)
}

/// The QR code that connects a phone: shown only when the user asks for it.
#[tauri::command]
#[specta::specta]
pub async fn pairing_code(state: State<'_, AppState>) -> CommandResult<QrCode> {
    let devices = sync(&state)?;
    let code = devices.key().await?.code();
    let holder = devices.overview().await?.account;
    let account = state
        .store()?
        .read(move |c| {
            let Some(a) = repo::list_accounts(c)?
                .into_iter()
                .find(|a| Some(a.id) == holder)
            else {
                return Ok(None);
            };
            let server = |p| servers::get(c, a.id, p);
            Ok(Some(AccountElsewhere {
                key: format!("pair/{}", a.email),
                imap: server(Protocol::Imap)?.map(|s| s.config),
                smtp: server(Protocol::Smtp)?.map(|s| s.config),
                provider: a.provider,
                email: a.email,
                display_name: a.display_name,
                label: a.label,
                color: a.color,
                services: a.services,
            }))
        })
        .await?
        .ok_or_else(|| CommandError::new(ErrorKind::NotFound, "no account holds the data"))?;
    let google = tokio::task::spawn_blocking(load_google_client)
        .await
        .map_err(|e| CommandError::new(ErrorKind::Keychain, e.to_string()))??;
    let updates = super::updates::saved_token()
        .await?
        .and_then(|t| String::from_utf8(t.as_bytes().to_vec()).ok())
        .map(Zeroizing::new);
    let json = Zeroizing::new(
        serde_json::to_string(&Pairing {
            code,
            account,
            google,
            updates,
        })
        .map_err(|e| CommandError::new(ErrorKind::Invalid, e.to_string()))?,
    );
    draw(&Zeroizing::new(format!("{PREFIX}{}", *json)))
}

/// Reads the code of a computer with the camera. `null` if the user gave up.
#[tauri::command]
#[specta::specta]
pub async fn scan_pairing(state: State<'_, AppState>) -> CommandResult<Option<Scanned>> {
    let Some(text) = super::phone::scan().await? else {
        return Ok(None);
    };
    let text = Zeroizing::new(text);
    let pairing = read(&text).ok_or_else(|| {
        CommandError::new(
            ErrorKind::Invalid,
            "Non è il codice di Flymail: sul computer aprilo da Impostazioni → Dispositivi",
        )
    })?;
    let Pairing {
        code,
        account,
        google,
        updates,
    } = pairing;
    let client = google
        .as_ref()
        .map(serde_json::to_vec)
        .transpose()
        .map_err(|e| CommandError::new(ErrorKind::Invalid, e.to_string()))?
        .map(Zeroizing::new);
    keychain(move |k| {
        let missing = |key: &SecretKey| match k.get(key) {
            Err(SecretError::NotFound) => Ok(true),
            Ok(_) => Ok(false),
            Err(e) => Err(e),
        };
        // What is already here is in use.
        if let Some(client) = client
            && missing(&SecretKey::google_client())?
        {
            k.set(&SecretKey::google_client(), &client)?;
        }
        if let Some(token) = updates
            && missing(&SecretKey::updater_token())?
        {
            k.set(&SecretKey::updater_token(), token.as_bytes())?;
        }
        // Signing in happens in another app, and Android may close this one meanwhile.
        k.set(&SecretKey::pairing(), code.as_bytes())
    })
    .await?;
    let email = account.email.clone();
    let here = state
        .store()?
        .read(repo::list_accounts)
        .await?
        .iter()
        .any(|a| a.email.eq_ignore_ascii_case(&email));
    Ok(Some(Scanned { account, here }))
}

/// Joins the devices of the code read before, now that the account is here. False if there is
/// nothing to finish.
#[tauri::command]
#[specta::specta]
pub async fn finish_pairing(state: State<'_, AppState>) -> CommandResult<bool> {
    // Asked both when an account is added and when the app starts: once is enough.
    static ONE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let _one = ONE.lock().await;
    let kept = keychain(|k| match k.get(&SecretKey::pairing()) {
        Ok(code) => Ok(Some(Zeroizing::new(code))),
        Err(SecretError::NotFound) => Ok(None),
        Err(e) => Err(e),
    })
    .await?;
    let Some(code) = kept else {
        return Ok(false);
    };
    let code = Zeroizing::new(String::from_utf8_lossy(&code).into_owned());
    // The account may still be connecting.
    let mut tries = 0;
    loop {
        match sync(&state)?.join(&code).await {
            Ok(()) => break,
            Err(e)
                if matches!(e.kind, ErrorKind::Network | ErrorKind::AccountUnavailable)
                    && tries < 5 =>
            {
                tries += 1;
                tokio::time::sleep(std::time::Duration::from_secs(2)).await;
            }
            // Another account than that one: later, maybe.
            Err(e) if e.kind == ErrorKind::NotFound => return Ok(false),
            Err(e) => return Err(e),
        }
    }
    keychain(|k| k.delete(&SecretKey::pairing())).await?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use flymail_core::mail::Services;

    fn pairing() -> Pairing {
        Pairing {
            code: flymail_mail::devices::Key::random(0).code(),
            account: AccountElsewhere {
                key: "pair/a@example.org".into(),
                provider: "gmail".into(),
                email: "a@example.org".into(),
                display_name: "Anna".into(),
                label: "Città".into(),
                color: "blue".into(),
                services: Services::default(),
                imap: None,
                smtp: None,
            },
            google: ClientCredentials::parse("1-x.apps.googleusercontent.com", "GOCSPX-0123456")
                .ok(),
            updates: Some(Zeroizing::new("github_pat_11ABC".into())),
        }
    }

    #[test]
    fn what_is_written_is_read_back() {
        let text = format!("{PREFIX}{}", serde_json::to_string(&pairing()).unwrap());
        let back = read(&text).unwrap();
        assert_eq!(back.account.label, "Città");
        assert!(back.google.is_some() && back.updates.is_some());
        let qr = draw(&text).unwrap();
        assert!(qr.size >= 21 && qr.path.starts_with("M0 0h7v1h-7z"));
    }

    #[test]
    fn other_codes_are_refused() {
        assert!(read("https://example.org").is_none());
        assert!(read(PREFIX).is_none());
        let mut p = pairing();
        p.code = Zeroizing::new("AAAA-BBBB".into());
        let text = format!("{PREFIX}{}", serde_json::to_string(&p).unwrap());
        assert!(read(&text).is_none());
    }
}
