//! Errors returned to the frontend: a stable machine-readable kind plus a readable message.
//! Never include secrets or message content here.

use flymail_mail::gmail::GmailError;
use flymail_mail::imap::ImapError;
use flymail_mail::smtp::SmtpError;
use flymail_mail::sync::SyncError;
use flymail_net::ConnectError;
use serde::{Deserialize, Serialize};
use specta::Type;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum ErrorKind {
    /// The local database could not be opened (see `DatabaseInfo` for details).
    DatabaseUnavailable,
    Database,
    /// The system keychain refused or failed.
    Keychain,
    UpdateNoToken,
    UpdateBadToken,
    UpdateNoAccess,
    UpdateNoRelease,
    UpdateForbidden,
    UpdateNetwork,
    /// The package or its signature did not verify: nothing was installed.
    UpdateSignature,
    UpdateInvalid,
    /// Something the request names does not exist (any more).
    NotFound,
    /// The request is malformed (e.g. an empty account name).
    Invalid,
    /// More attachments than a message can carry.
    TooLarge,
    /// The network or the provider failed; retrying later may work.
    Network,
    /// The account cannot be reached until it is reconnected.
    AccountUnavailable,
    /// No Google OAuth client is saved yet (`docs/SETUP_GOOGLE.md`).
    GoogleNoClient,
    /// Google rejected the client ID or secret.
    GoogleBadClient,
    /// The user refused consent in the browser.
    GoogleDenied,
    /// The consent was not completed in time.
    GoogleTimeout,
    GoogleCancelled,
    /// Consent given without the Gmail permission.
    GoogleMissingScopes,
    /// Reconnect: the user signed in with a different Google account.
    GoogleWrongAccount,
    /// Google revoked the access (password change, removed from the account…).
    GoogleRevoked,
    GoogleProtocol,
    /// The mail server refused the user name or the password.
    SignInRefused,
    /// The mail server cannot be reached as configured (TLS, certificate, wrong name).
    ServerConnection,
    /// The program of the agent is not on this computer.
    ClientMissing,
    /// Its configuration file cannot be read: it was not touched.
    ClientConfigBroken,
    /// It did not close when asked.
    ClientStillOpen,
    /// Anything else that went wrong while connecting an agent.
    ClientFailed,
    /// The user has not agreed to send messages to the model yet.
    AiNotAllowed,
    /// Claude Code is not signed in.
    AiSignIn,
    /// Claude Code is too old to be kept without tools.
    AiOutdated,
    /// Too many requests: the limits of the plan, or of the phone.
    AiBusy,
    AiFailed,
    /// The phone asks the user's computer, and nobody answers there.
    AiNoComputer,
    /// Another of the user's devices made a new code.
    DevicesCodeChanged,
    /// The operating system refused (a file, the start with the computer).
    System,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type, thiserror::Error)]
#[serde(rename_all = "camelCase")]
#[error("{message}")]
pub struct CommandError {
    pub kind: ErrorKind,
    pub message: String,
}

impl CommandError {
    pub fn new(kind: ErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
        }
    }
}

impl From<flymail_store::StoreError> for CommandError {
    fn from(e: flymail_store::StoreError) -> Self {
        tracing::error!(error = %e, "database error");
        Self::new(ErrorKind::Database, e.to_string())
    }
}

impl From<flymail_core::SecretError> for CommandError {
    fn from(e: flymail_core::SecretError) -> Self {
        tracing::error!(error = %e, "keychain error");
        Self::new(ErrorKind::Keychain, e.to_string())
    }
}

impl From<flymail_auth::google::AuthError> for CommandError {
    fn from(e: flymail_auth::google::AuthError) -> Self {
        use flymail_auth::google::AuthError as A;
        let kind = match &e {
            A::Denied(_) => ErrorKind::GoogleDenied,
            A::Timeout => ErrorKind::GoogleTimeout,
            A::InvalidGrant => ErrorKind::GoogleRevoked,
            A::InvalidClient => ErrorKind::GoogleBadClient,
            A::MissingScopes(_) => ErrorKind::GoogleMissingScopes,
            A::Network(_) => ErrorKind::Network,
            A::StateMismatch | A::Protocol(_) => ErrorKind::GoogleProtocol,
        };
        tracing::warn!(error = %e, "Google authorization failed");
        Self::new(kind, e.to_string())
    }
}

impl From<SyncError> for CommandError {
    fn from(e: SyncError) -> Self {
        match e {
            SyncError::Store(e) => e.into(),
            SyncError::Gmail(GmailError::Auth(a)) => a.into(),
            SyncError::Gmail(GmailError::MissingScope) => {
                Self::new(ErrorKind::GoogleMissingScopes, explain(&e))
            }
            SyncError::Gmail(GmailError::NotFound) => {
                Self::new(ErrorKind::NotFound, "not found on the server")
            }
            other => {
                tracing::warn!(error = %other, "mail request failed");
                let kind = match connect_error(&other) {
                    Some(c) if !c.is_transient() => ErrorKind::ServerConnection,
                    _ if other.needs_reconnect() => ErrorKind::SignInRefused,
                    _ => ErrorKind::Network,
                };
                Self::new(kind, explain(&other))
            }
        }
    }
}

fn connect_error(e: &SyncError) -> Option<&ConnectError> {
    match e {
        SyncError::Imap(ImapError::Connect(c)) | SyncError::Smtp(SmtpError::Connect(c)) => Some(c),
        _ => None,
    }
}

/// A sync error in the user's words, when there are any.
pub fn explain(e: &SyncError) -> String {
    match e {
        SyncError::Gmail(GmailError::MissingScope) => {
            "Flymail non ha il permesso di leggere la posta: ricollega l'account e lascia \
             selezionata la voce di Gmail"
                .into()
        }
        SyncError::Imap(ImapError::Auth(d)) | SyncError::Smtp(SmtpError::Auth(d)) => {
            format!("Nome utente o password non accettati dal server ({d})")
        }
        SyncError::Imap(ImapError::NotAllowed(text)) => {
            if text
                .to_ascii_lowercase()
                .contains("imap4 access not allowed")
            {
                // What Alice, TIM and tin.it answer outside their own network.
                "TIM permette di leggere questa casella con un programma di posta solo da una rete \
                 TIM, fissa o mobile, oppure se è associata a una linea TIM attiva. Da altre reti \
                 resta solo la webmail. La password non c'entra: con una rete TIM Flymail si \
                 collega da solo."
                    .into()
            } else {
                format!(
                    "Il provider non permette di leggere questa casella con un programma di posta. \
                     Di solito l'accesso IMAP si attiva nelle impostazioni della sua webmail ({text})"
                )
            }
        }
        SyncError::Imap(ImapError::Network(_)) | SyncError::Smtp(SmtpError::Network(_)) => {
            "La connessione con il server si è interrotta".into()
        }
        SyncError::Imap(ImapError::Refused { text, .. })
        | SyncError::Smtp(SmtpError::Refused { text, .. }) => {
            format!("Il server ha risposto: {text}")
        }
        other => connect_error(other).map_or_else(|| other.to_string(), explain_connection),
    }
}

pub fn explain_connection(e: &ConnectError) -> String {
    match e {
        ConnectError::NotFound(host) => format!("Il server {host} non esiste"),
        ConnectError::Network(_) => "Il server non è raggiungibile".into(),
        ConnectError::Timeout => "Il server non risponde".into(),
        ConnectError::NoStartTls => {
            "Il server non offre STARTTLS: la connessione resterebbe in chiaro".into()
        }
        ConnectError::Handshake(d) => {
            format!("Il server non accetta una connessione sicura moderna ({d})")
        }
        ConnectError::Certificate(d) => format!("Il certificato del server non è valido ({d})"),
        ConnectError::KeyChanged { .. } => {
            "La chiave del server è cambiata rispetto a quella ricordata".into()
        }
        ConnectError::Unencrypted => "Le connessioni senza cifratura non sono permesse".into(),
    }
}

pub type CommandResult<T> = Result<T, CommandError>;
