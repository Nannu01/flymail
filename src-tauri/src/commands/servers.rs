//! Accounts reached over IMAP and SMTP: finding the servers, checking them, connecting, and the
//! diagnostics of their connections (`docs/SECURITY.md` §3).

use flymail_core::mail::Services;
use flymail_core::server::{Protocol, ServerConfig, TlsReport};
use flymail_core::{SecretKey, SecretStore};
use flymail_mail::discover::{self, Discovered};
use flymail_mail::imap::{self, ImapError, Target};
use flymail_mail::smtp::{self, SmtpError};
use flymail_mail::sync::SyncError;
use flymail_net::dav::{CALDAV, CARDDAV, Dav, DavError};
use flymail_net::{ConnectError, ProbeResult};
use flymail_store::mail::{self as repo, NewAccount};
use flymail_store::{Store, servers};
use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::State;
use url::Url;
use zeroize::Zeroizing;

use super::accounts::{check_services, clean_color, clean_label, keychain};
use super::mail::{Account, Id};
use crate::error::{CommandError, CommandResult, ErrorKind, explain, explain_connection};
use crate::pim::icloud_urls;
use crate::state::AppState;
use crate::sync::{IMAP_PASSWORD, SMTP_PASSWORD, load_passwords};

/// Finds the servers of an address. Only its domain leaves the computer.
#[tauri::command]
#[specta::specta]
pub async fn discover_servers(address: String) -> CommandResult<Discovered> {
    discover::discover(&flymail_net::http_client(), &address)
        .await
        .ok_or_else(|| CommandError::new(ErrorKind::Invalid, "L'indirizzo non è completo"))
}

/// What the wizard, or the settings, ask to connect. No `Debug`: it holds passwords.
#[derive(Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct MailServerInput {
    /// The account to change; `None` for a new one.
    pub account: Option<Id>,
    pub email: String,
    pub display_name: String,
    pub label: String,
    pub color: String,
    pub imap: ServerConfig,
    pub smtp: ServerConfig,
    /// Empty to keep the saved one.
    pub password: String,
    /// Only if sending wants a different one.
    pub smtp_password: Option<String>,
    /// What to use of the account; `None` keeps it as it is, or everything.
    pub services: Option<Services>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum ProblemKind {
    /// User name or password refused.
    SignIn,
    /// No secure connection with today's settings: see `probe`.
    Tls,
    /// The key is not the one remembered: see `found`.
    KeyChanged,
    /// Wrong name, no network, no answer.
    Unreachable,
    /// The provider does not offer IMAP to this mailbox, or not from this network.
    NotAllowed,
    Other,
}

/// Why a server cannot be used as configured.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ServerProblem {
    pub protocol: Protocol,
    pub kind: ProblemKind,
    pub message: String,
    /// What the server does accept, when TLS is the problem.
    pub probe: Option<ProbeResult>,
    pub found: Option<TlsReport>,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ConnectOutcome {
    pub account: Option<Account>,
    pub problem: Option<ServerProblem>,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ServerInfo {
    pub config: ServerConfig,
    /// Of the last connection.
    pub report: Option<TlsReport>,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct AccountServers {
    pub imap: ServerInfo,
    pub smtp: ServerInfo,
}

fn clean(mut s: ServerConfig) -> CommandResult<ServerConfig> {
    let invalid = |what: &str| Err(CommandError::new(ErrorKind::Invalid, what));
    s.host = s.host.trim().trim_end_matches('.').to_ascii_lowercase();
    s.username = s.username.trim().to_owned();
    let host_ok = !s.host.is_empty()
        && s.host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':'));
    if !host_ok {
        return invalid("Il nome del server non è valido");
    }
    if s.port == 0 {
        return invalid("La porta non è valida");
    }
    if s.username.is_empty() || s.username.contains(['\r', '\n', '\0']) {
        return invalid("Il nome utente non è valido");
    }
    Ok(s)
}

async fn problem(protocol: Protocol, server: &ServerConfig, e: SyncError) -> ServerProblem {
    let message = explain(&e);
    let mut out = ServerProblem {
        protocol,
        kind: ProblemKind::Other,
        message,
        probe: None,
        found: None,
    };
    match e {
        SyncError::Imap(ImapError::Auth(_)) | SyncError::Smtp(SmtpError::Auth(_)) => {
            out.kind = ProblemKind::SignIn;
        }
        SyncError::Imap(ImapError::Connect(c)) | SyncError::Smtp(SmtpError::Connect(c)) => {
            match c {
                ConnectError::KeyChanged { found } => {
                    out.kind = ProblemKind::KeyChanged;
                    out.found = Some(*found);
                }
                ConnectError::Handshake(_) | ConnectError::Certificate(_) => {
                    out.kind = ProblemKind::Tls;
                    out.probe = flymail_net::probe(server, protocol).await.ok();
                }
                _ => out.kind = ProblemKind::Unreachable,
            }
        }
        SyncError::Imap(ImapError::NotAllowed(_)) => out.kind = ProblemKind::NotAllowed,
        SyncError::Imap(ImapError::Network(_)) | SyncError::Smtp(SmtpError::Network(_)) => {
            out.kind = ProblemKind::Unreachable;
        }
        _ => {}
    }
    out
}

async fn target(
    store: &Store,
    account: Option<i64>,
    server: &ServerConfig,
) -> CommandResult<Target> {
    let pin = match account {
        Some(id) => {
            let (host, port) = (server.host.clone(), server.port);
            store
                .read(move |c| servers::pin(c, id, &host, port))
                .await?
        }
        None => None,
    };
    Ok(Target {
        server: server.clone(),
        pin,
    })
}

async fn try_imap(target: &Target, password: &str) -> Result<Option<TlsReport>, SyncError> {
    let mut client = imap::Client::connect(target).await?;
    let report = client.report().cloned();
    let s = &target.server;
    client.login(&s.username, password, s.auth).await?;
    client.logout().await;
    Ok(report)
}

async fn try_smtp(target: &Target, password: &str) -> Result<Option<TlsReport>, SyncError> {
    let mut client = smtp::Client::connect(target).await?;
    let report = client.report().cloned();
    let s = &target.server;
    client.login(&s.username, password, s.auth).await?;
    client.quit().await;
    Ok(report)
}

struct Checked {
    imap: Option<TlsReport>,
    smtp: Option<TlsReport>,
}

/// Signs in to both servers, without changing anything.
async fn check(
    store: &Store,
    account: Option<i64>,
    imap: &ServerConfig,
    smtp: &ServerConfig,
    password: &str,
    smtp_password: &str,
) -> CommandResult<Result<Checked, ServerProblem>> {
    let to_imap = target(store, account, imap).await?;
    let to_smtp = target(store, account, smtp).await?;
    // The password goes to the second server only if the first one took it: a typo is one
    // failed sign-in, not two.
    let read = match try_imap(&to_imap, password).await {
        Ok(r) => r,
        Err(e) => return Ok(Err(problem(Protocol::Imap, imap, e).await)),
    };
    Ok(match try_smtp(&to_smtp, smtp_password).await {
        Ok(sent) => Ok(Checked {
            imap: read,
            smtp: sent,
        }),
        Err(e) => Err(problem(Protocol::Smtp, smtp, e).await),
    })
}

/// For an account without mail: signs in to its calendars, or to its contacts.
async fn check_dav(
    store: &Store,
    account: Option<i64>,
    provider: &str,
    (email, username): (&str, &str),
    services: Services,
    password: &Zeroizing<String>,
) -> CommandResult<Result<Checked, ServerProblem>> {
    let (user, urls) = if provider == "icloud" {
        (email, icloud_urls())
    } else {
        let urls = match account {
            Some(id) => store.read(move |c| servers::dav_urls(c, id)).await?,
            None => servers::DavUrls::default(),
        };
        (username, urls)
    };
    let (url, ns) = if services.calendar && urls.calendars.is_some() {
        (urls.calendars, CALDAV)
    } else {
        (urls.contacts.filter(|_| services.contacts), CARDDAV)
    };
    let url = url
        .and_then(|u| Url::parse(&u).ok())
        .ok_or_else(|| CommandError::new(ErrorKind::Invalid, "Di questo account resta la posta"))?;
    let failed = |kind, message: &str| ServerProblem {
        protocol: Protocol::Imap,
        kind,
        message: message.into(),
        probe: None,
        found: None,
    };
    Ok(
        match Dav::new(user, password.clone()).home(&url, ns).await {
            Ok(_) => Ok(Checked {
                imap: None,
                smtp: None,
            }),
            Err(DavError::Auth) => Err(failed(
                ProblemKind::SignIn,
                "Nome utente o password non accettati dal server",
            )),
            Err(DavError::Network(_)) => Err(failed(
                ProblemKind::Unreachable,
                "Il server non è raggiungibile",
            )),
            Err(e) => Err(failed(ProblemKind::Other, &e.to_string())),
        },
    )
}

async fn save_passwords(
    id: i64,
    password: Zeroizing<String>,
    smtp_password: Option<Zeroizing<String>>,
) -> CommandResult<()> {
    keychain(move |k| {
        k.set(
            &SecretKey::for_account(id, IMAP_PASSWORD),
            password.as_bytes(),
        )?;
        let own = SecretKey::for_account(id, SMTP_PASSWORD);
        match &smtp_password {
            Some(p) => k.set(&own, p.as_bytes()),
            None => match k.delete(&own) {
                Err(flymail_core::SecretError::NotFound) => Ok(()),
                other => other,
            },
        }
    })
    .await
}

async fn save_servers(
    store: &Store,
    id: i64,
    imap: ServerConfig,
    smtp: ServerConfig,
    reports: Checked,
) -> CommandResult<()> {
    store
        .write(move |tx| {
            for (protocol, server, report) in [
                (Protocol::Imap, &imap, &reports.imap),
                (Protocol::Smtp, &smtp, &reports.smtp),
            ] {
                servers::save(tx, id, protocol, server)?;
                if let Some(report) = report {
                    servers::save_report(tx, id, protocol, report)?;
                    if server.legacy.is_some() {
                        servers::remember(tx, id, &server.host, server.port, report)?;
                    }
                }
            }
            repo::set_account_status(tx, id, "syncing", None)
        })
        .await?;
    Ok(())
}

/// The account with this address, if it is here.
async fn known(store: &Store, email: String) -> CommandResult<Option<i64>> {
    Ok(store
        .read(move |c| {
            Ok(match repo::find_account(c, "icloud", &email)? {
                Some(id) => Some(id),
                None => repo::find_account(c, "imap", &email)?,
            })
        })
        .await?)
}

/// Checks both servers with the user's credentials and saves the account, new or changed.
/// What does not work comes back as a `problem`, with nothing saved.
#[tauri::command]
#[specta::specta]
pub async fn connect_mail_server(
    state: State<'_, AppState>,
    input: MailServerInput,
) -> CommandResult<ConnectOutcome> {
    let store = state.store()?.clone();
    let mut password = Zeroizing::new(input.password);
    let mut smtp_password = input
        .smtp_password
        .filter(|p| !p.is_empty())
        .map(Zeroizing::new);
    let (imap, smtp) = (clean(input.imap)?, clean(input.smtp)?);
    let email = input.email.trim().to_lowercase();
    let (_, domain) = discover::split_address(&email)
        .ok_or_else(|| CommandError::new(ErrorKind::Invalid, "L'indirizzo non è completo"))?;
    let provider = if imap.host.ends_with(".mail.me.com") {
        "icloud"
    } else {
        "imap"
    };

    // Connecting an address that is already here changes that account.
    let existing = match input.account {
        Some(id) => Some(id.0),
        None => known(&store, email.clone()).await?,
    };
    if let Some(id) = existing
        && password.is_empty()
    {
        let (saved, saved_smtp) = load_passwords(id).await?;
        password = saved.unwrap_or_default();
        smtp_password = smtp_password.or(saved_smtp);
    }
    if password.is_empty() {
        return Err(CommandError::new(
            ErrorKind::Invalid,
            "Serve la password dell'account",
        ));
    }

    let services = match (input.services, existing) {
        (Some(s), _) => s,
        (None, Some(id)) => store
            .read(move |c| repo::get_account(c, id))
            .await?
            .map(|a| a.services)
            .unwrap_or_default(),
        (None, None) => Services::default(),
    };
    check_services(services)?;
    let to_send = smtp_password.as_ref().unwrap_or(&password);
    let checked = if services.mail {
        check(&store, existing, &imap, &smtp, &password, to_send).await?
    } else {
        let user = (email.as_str(), imap.username.as_str());
        check_dav(&store, existing, provider, user, services, &password).await?
    };
    let reports = match checked {
        Ok(r) => r,
        Err(problem) => {
            tracing::info!(kind = ?problem.kind, protocol = ?problem.protocol, "server not usable");
            return Ok(ConnectOutcome {
                account: None,
                problem: Some(problem),
            });
        }
    };

    let id = if let Some(id) = existing {
        save_passwords(id, password, smtp_password).await?;
        id
    } else {
        let name = input.display_name.trim();
        let label = input.label.trim();
        let new = NewAccount {
            provider: provider.into(),
            display_name: if name.is_empty() { &email } else { name }.to_owned(),
            label: clean_label(if label.is_empty() { &domain } else { label })?,
            color: clean_color(&input.color)?,
            email: email.clone(),
        };
        let id = store
            .write(move |tx| repo::insert_account(tx, &new))
            .await?;
        if let Err(e) = save_passwords(id, password, smtp_password).await {
            let _ = store.write(move |tx| repo::delete_account(tx, id)).await;
            return Err(e);
        }
        id
    };
    save_servers(&store, id, imap, smtp, reports).await?;
    store
        .write(move |tx| repo::set_services(tx, id, services))
        .await?;
    let row = store
        .read(move |c| repo::get_account(c, id))
        .await?
        .ok_or_else(|| CommandError::new(ErrorKind::NotFound, "account not found"))?;
    state.mail()?.start(&row).await?;
    tracing::info!(account = id, provider, "mail account connected");
    Ok(ConnectOutcome {
        account: Some(row.into()),
        problem: None,
    })
}

async fn saved(store: &Store, id: i64, protocol: Protocol) -> CommandResult<ServerInfo> {
    let row = store
        .read(move |c| servers::get(c, id, protocol))
        .await?
        .ok_or_else(|| CommandError::new(ErrorKind::NotFound, "server not found"))?;
    Ok(ServerInfo {
        config: row.config,
        report: row.report,
    })
}

/// The servers of an account, with what their last connections negotiated.
#[tauri::command]
#[specta::specta]
pub async fn account_servers(state: State<'_, AppState>, id: Id) -> CommandResult<AccountServers> {
    let store = state.store()?.clone();
    Ok(AccountServers {
        imap: saved(&store, id.0, Protocol::Imap).await?,
        smtp: saved(&store, id.0, Protocol::Smtp).await?,
    })
}

/// Tries what TLS a server is able to speak, from the safest settings down. No credentials are
/// sent, nothing is saved.
#[tauri::command]
#[specta::specta]
pub async fn probe_server(server: ServerConfig, protocol: Protocol) -> CommandResult<ProbeResult> {
    let mut server = server;
    if server.username.trim().is_empty() {
        server.username = "-".into();
    }
    flymail_net::probe(&clean(server)?, protocol)
        .await
        .map_err(|e| CommandError::new(ErrorKind::ServerConnection, explain_connection(&e)))
}

/// Accepts the new key of a server that changed it. `key` is the one the user was shown: if the
/// server now has yet another one, nothing is accepted.
#[tauri::command]
#[specta::specta]
pub async fn accept_server_key(
    state: State<'_, AppState>,
    id: Id,
    protocol: Protocol,
    key: String,
) -> CommandResult<()> {
    let store = state.store()?.clone();
    let server = saved(&store, id.0, protocol).await?.config;
    let connection = flymail_net::connect(&server, protocol, Some(&key))
        .await
        .map_err(|e| CommandError::new(ErrorKind::ServerConnection, explain_connection(&e)))?;
    if let Some(report) = connection.report {
        store
            .write(move |tx| {
                servers::save_report(tx, id.0, protocol, &report)?;
                servers::remember(tx, id.0, &server.host, server.port, &report)
            })
            .await?;
    }
    let row = store
        .read(move |c| repo::get_account(c, id.0))
        .await?
        .ok_or_else(|| CommandError::new(ErrorKind::NotFound, "account not found"))?;
    state.mail()?.start(&row).await
}

#[cfg(test)]
mod tests {
    use flymail_core::server::{AuthMethod, Security};

    use super::*;

    #[test]
    fn servers_are_checked() {
        let server = |host: &str, username: &str| ServerConfig {
            host: host.into(),
            port: 993,
            security: Security::Implicit,
            username: username.into(),
            auth: AuthMethod::Auto,
            legacy: None,
        };
        assert_eq!(
            clean(server(" IMAP.example.it. ", " a ")).unwrap().host,
            "imap.example.it"
        );
        assert!(clean(server("imap example", "a")).is_err());
        assert!(clean(server("imap.example.it", "a\r\nb")).is_err());
        assert!(clean(server("", "a")).is_err());
    }
}
