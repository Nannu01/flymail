//! Servers of the accounts: configuration, last TLS report, remembered keys. Never passwords.

use flymail_core::server::{AuthMethod, LegacyTls, Protocol, Security, ServerConfig, TlsReport};
use rusqlite::{Connection, OptionalExtension, Transaction, params};

use crate::StoreError;
use crate::mail::now_ms;

type Result<T> = std::result::Result<T, StoreError>;

#[derive(Debug, Clone)]
pub struct ServerRow {
    pub config: ServerConfig,
    pub report: Option<TlsReport>,
}

/// Saves a server. The TLS report and the remembered key stay only if they are about it.
pub fn save(
    tx: &Transaction<'_>,
    account: i64,
    protocol: Protocol,
    s: &ServerConfig,
) -> Result<()> {
    let moved = get(tx, account, protocol)?
        .is_none_or(|old| (&old.config.host, old.config.port) != (&s.host, s.port));
    tx.execute(
        "INSERT INTO account_servers (account_id, role, host, port, security, username, auth_mech,
                                      tls_mode, legacy_config)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
         ON CONFLICT (account_id, role) DO UPDATE SET host = ?3, port = ?4, security = ?5,
           username = ?6, auth_mech = ?7, tls_mode = ?8, legacy_config = ?9,
           last_tls_report = iif(?10, NULL, last_tls_report)",
        params![
            account,
            protocol.as_str(),
            s.host,
            s.port,
            s.security.as_str(),
            s.username,
            s.auth.as_str(),
            if s.legacy.is_some() {
                "legacy"
            } else {
                "modern"
            },
            s.legacy.as_ref().map(serde_json::to_string).transpose()?,
            moved
        ],
    )?;
    Ok(())
}

pub fn get(conn: &Connection, account: i64, protocol: Protocol) -> Result<Option<ServerRow>> {
    type Row = (
        String,
        u16,
        String,
        String,
        String,
        String,
        Option<String>,
        Option<String>,
    );
    let row: Option<Row> = conn
        .query_row(
            "SELECT host, port, security, username, auth_mech, tls_mode, legacy_config,
                    last_tls_report
             FROM account_servers WHERE account_id = ?1 AND role = ?2",
            params![account, protocol.as_str()],
            |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                    r.get(6)?,
                    r.get(7)?,
                ))
            },
        )
        .optional()?;
    let Some((host, port, security, username, auth, mode, legacy, report)) = row else {
        return Ok(None);
    };
    Ok(Some(ServerRow {
        config: ServerConfig {
            host,
            port,
            security: Security::parse(&security).unwrap_or(Security::Implicit),
            username,
            auth: AuthMethod::parse(&auth),
            legacy: (mode == "legacy").then(|| {
                legacy
                    .and_then(|l| serde_json::from_str::<LegacyTls>(&l).ok())
                    .unwrap_or_default()
            }),
        },
        // Diagnostics only: an unreadable one is as good as none.
        report: report.and_then(|r| serde_json::from_str(&r).ok()),
    }))
}

/// Where the calendars and the contacts of an IMAP account are, if the user said so.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DavUrls {
    pub calendars: Option<String>,
    pub contacts: Option<String>,
}

pub fn dav_urls(conn: &Connection, account: i64) -> Result<DavUrls> {
    let get = |role: &str| {
        conn.query_row(
            "SELECT url FROM account_servers WHERE account_id = ?1 AND role = ?2",
            params![account, role],
            |r| r.get::<_, Option<String>>(0),
        )
        .optional()
        .map(Option::flatten)
    };
    Ok(DavUrls {
        calendars: get("caldav")?,
        contacts: get("carddav")?,
    })
}

/// Saves the addresses. What was read from an address that changes is forgotten.
pub fn set_dav_urls(tx: &Transaction<'_>, account: i64, new: &DavUrls) -> Result<()> {
    let old = dav_urls(tx, account)?;
    for (role, table, kind, old, new) in [
        (
            "caldav",
            "calendars",
            "event",
            old.calendars,
            &new.calendars,
        ),
        (
            "carddav",
            "address_books",
            "contact",
            old.contacts,
            &new.contacts,
        ),
    ] {
        if old == *new {
            continue;
        }
        tx.execute(
            "DELETE FROM account_servers WHERE account_id = ?1 AND role = ?2",
            params![account, role],
        )?;
        tx.execute(
            "DELETE FROM pim_ops WHERE account_id = ?1 AND kind = ?2",
            params![account, kind],
        )?;
        tx.execute(
            &format!("DELETE FROM {table} WHERE account_id = ?1"),
            [account],
        )?;
        if let Some(url) = new {
            // Only the address counts: user name and password are those of the mail.
            tx.execute(
                "INSERT INTO account_servers (account_id, role, host, port, security, username, url)
                 VALUES (?1, ?2, '', 443, 'implicit', '', ?3)",
                params![account, role, url],
            )?;
        }
    }
    Ok(())
}

pub fn save_report(
    tx: &Transaction<'_>,
    account: i64,
    protocol: Protocol,
    report: &TlsReport,
) -> Result<()> {
    tx.execute(
        "UPDATE account_servers SET last_tls_report = ?3 WHERE account_id = ?1 AND role = ?2",
        params![account, protocol.as_str(), serde_json::to_string(report)?],
    )?;
    Ok(())
}

/// The key remembered for a server (trust on first use).
pub fn pin(conn: &Connection, account: i64, host: &str, port: u16) -> Result<Option<String>> {
    Ok(conn
        .query_row(
            "SELECT spki_sha256 FROM tls_pins WHERE account_id = ?1 AND host = ?2 AND port = ?3",
            params![account, host, port],
            |r| r.get(0),
        )
        .optional()?)
}

/// Remembers the key of a server, replacing the old one.
pub fn remember(
    tx: &Transaction<'_>,
    account: i64,
    host: &str,
    port: u16,
    report: &TlsReport,
) -> Result<()> {
    let (Some(spki), Some(cert)) = (&report.spki_sha256, report.certificates.first()) else {
        return Ok(());
    };
    tx.execute(
        "INSERT INTO tls_pins (account_id, host, port, spki_sha256, cert_sha256, subject, issuer,
                               not_after, first_seen, last_seen)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?9)
         ON CONFLICT (account_id, host, port) DO UPDATE SET
           first_seen = iif(spki_sha256 = ?4, first_seen, ?9), spki_sha256 = ?4, cert_sha256 = ?5,
           subject = ?6, issuer = ?7, not_after = ?8, last_seen = ?9",
        params![
            account,
            host,
            port,
            spki,
            cert.sha256,
            cert.subject,
            cert.issuer,
            cert.not_after,
            now_ms()
        ],
    )?;
    Ok(())
}
