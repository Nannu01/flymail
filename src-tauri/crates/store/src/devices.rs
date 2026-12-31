//! What the user's devices share: settings, signatures, templates, reminders, rules and the
//! look of the accounts (`docs/ARCHITECTURE.md` §4.9). Never passwords, tokens or messages.
//!
//! Everything is a set of records `key → value` with the time and the device of the last
//! change; the latest one wins, key by key. Nothing in the app has to say what it changes:
//! [`collect`] compares what is here with what was here the last time.

use std::collections::{BTreeMap, BTreeSet};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use flymail_core::Settings;
use flymail_core::mail::{Category, Services};
use flymail_core::server::{Protocol, ServerConfig};
use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::compose::{self, File, SignatureRow, TemplateRow};
use crate::mail::{self, AccountRow, now_ms};
use crate::servers::{self, DavUrls};
use crate::{StoreError, found, lessons, settings, snooze};

type Result<T> = std::result::Result<T, StoreError>;

/// They depend on the screen or on the computer, or open it to its agents. The last two name
/// accounts and calendars by local numbers: they travel in records of their own.
const LOCAL_SETTINGS: [&str; 14] = [
    "agents.",
    "updates.",
    "appearance.uiScale",
    "appearance.sidebarCollapsed",
    "appearance.readingPane",
    "general.startHidden",
    "general.detailedLogs",
    "calendar.defaultCalendar",
    "notifications.muted",
    "ai.model",
    "ai.effort",
    "ai.reader",
    "ai.nano",
    "ai.relay",
];

const DAY: i64 = 24 * 3600 * 1000;
/// How long a deletion is remembered, for the devices that have been off.
const TOMBSTONES: i64 = 365 * DAY;
/// Reminders of the past are of no use.
const PAST_REMINDERS: i64 = 30 * DAY;

const ORDER: &str = "account-order";
const DEFAULT_CALENDAR: &str = "default-calendar";
/// Which computer reads the mail with the AI, so that two do not do it twice.
const READER: &str = "reader";
/// The id of this device.
pub const DEVICE: &str = "device";

/// A shared thing, as it travels.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Record {
    pub key: String,
    /// `None`: deleted.
    pub value: Option<Value>,
    pub stamp: i64,
    pub device: String,
}

/// What came from the other devices, to know what to refresh.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[allow(clippy::struct_excessive_bools, reason = "independent facts")]
pub struct Applied {
    pub settings: bool,
    pub accounts: bool,
    pub mail: bool,
    pub calendars: bool,
    /// Signatures and templates.
    pub texts: bool,
    /// What the AI found in the messages.
    pub found: bool,
}

impl Applied {
    #[must_use]
    pub fn any(self) -> bool {
        self != Self::default()
    }
}

/// An account of another device that is not here yet.
#[derive(Debug, Clone, PartialEq)]
pub struct Elsewhere {
    pub key: String,
    pub provider: String,
    pub email: String,
    pub look: AccountLook,
    pub servers: Option<Servers>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountLook {
    pub name: String,
    pub label: String,
    pub color: String,
    pub icon: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub photo: Option<String>,
    pub services: Services,
    #[serde(default)]
    pub signature_new: Option<String>,
    #[serde(default)]
    pub signature_reply: Option<String>,
}

/// Only to fill in the form of an account to connect: they never change a connected one.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Servers {
    pub imap: ServerConfig,
    pub smtp: ServerConfig,
    #[serde(default)]
    pub calendars: Option<String>,
    #[serde(default)]
    pub contacts: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SharedSignature {
    name: String,
    html: String,
    above_quote: bool,
}

#[derive(Debug, Serialize, Deserialize)]
struct SharedTemplate {
    name: String,
    subject: String,
    html: String,
    account: Option<String>,
    files: Vec<SharedFile>,
}

#[derive(Debug, Serialize, Deserialize)]
struct SharedFile {
    sha: String,
    name: String,
    mime: String,
    size: i64,
}

// ---------------------------------------------------------------------------------------------
// This device

pub fn state(conn: &Connection, key: &str) -> Result<Option<String>> {
    Ok(conn
        .query_row(
            "SELECT value FROM device_state WHERE key = ?1",
            [key],
            |r| r.get(0),
        )
        .optional()?)
}

pub fn set_state(tx: &Transaction<'_>, key: &str, value: Option<&str>) -> Result<()> {
    match value {
        Some(v) => tx.execute(
            "INSERT OR REPLACE INTO device_state (key, value) VALUES (?1, ?2)",
            [key, v],
        )?,
        None => tx.execute("DELETE FROM device_state WHERE key = ?1", [key])?,
    };
    Ok(())
}

/// Forgets what was shared. Everything stays on this device as it is.
pub fn forget(tx: &Transaction<'_>) -> Result<()> {
    tx.execute("DELETE FROM device_records", [])?;
    tx.execute("DELETE FROM device_state", [])?;
    found::forget_pages(tx)?;
    found::adopt(tx, None)
}

// ---------------------------------------------------------------------------------------------
// Keys

/// A piece of a key: `/` separates them.
fn piece(s: &str) -> String {
    s.replace('%', "%25").replace('/', "%2F")
}

fn unpiece(s: &str) -> String {
    s.replace("%2F", "/").replace("%25", "%")
}

fn account_name(provider: &str, email: &str) -> String {
    format!("{}/{}", piece(provider), piece(&email.to_lowercase()))
}

/// `(kind, the rest)`.
fn split(key: &str) -> (&str, &str) {
    key.split_once('/').unwrap_or((key, ""))
}

fn setting_travels(key: &str) -> bool {
    !LOCAL_SETTINGS
        .iter()
        .any(|l| key == *l || (l.ends_with('.') && key.starts_with(l)))
}

/// Who the account of a `provider/email[/id]` is here, and the id.
fn locate(conn: &Connection, rest: &str) -> Result<Option<(i64, String)>> {
    let mut parts = rest.splitn(3, '/').map(unpiece);
    let (Some(provider), Some(email)) = (parts.next(), parts.next()) else {
        return Ok(None);
    };
    let id = conn
        .query_row(
            "SELECT id FROM accounts WHERE provider = ?1 AND lower(email) = ?2",
            [provider, email],
            |r| r.get(0),
        )
        .optional()?;
    Ok(id.map(|id| (id, parts.next().unwrap_or_default())))
}

fn message_thread(
    conn: &Connection,
    account: i64,
    header: &str,
) -> Result<Option<(i64, i64, i64)>> {
    Ok(conn
        .prepare_cached(
            "SELECT id, thread_id, received_at FROM messages
             WHERE account_id = ?1 AND message_id_hdr = ?2 ORDER BY id LIMIT 1",
        )?
        .query_row(params![account, header], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })
        .optional()?)
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes.iter().fold(String::new(), |mut out, b| {
        let _ = write!(out, "{b:02x}");
        out
    })
}

// ---------------------------------------------------------------------------------------------
// What is here

/// Gives a name of its own to every signature and template. It comes from the content, so that
/// the same one on two devices that meet for the first time is one.
fn name_texts(tx: &Transaction<'_>) -> Result<()> {
    for (table, text) in [
        ("signatures", "name || char(0) || body_html"),
        (
            "templates",
            "name || char(0) || subject || char(0) || body_html",
        ),
    ] {
        let new: Vec<(i64, String)> = tx
            .prepare(&format!("SELECT id, {text} FROM {table} WHERE uid IS NULL"))?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        for (id, text) in new {
            let base = hex(&Sha256::digest(text.as_bytes())[..12]);
            for n in 0.. {
                let uid = if n == 0 {
                    base.clone()
                } else {
                    format!("{base}-{n}")
                };
                let taken: bool = tx.query_row(
                    &format!("SELECT EXISTS(SELECT 1 FROM {table} WHERE uid = ?1)"),
                    [&uid],
                    |r| r.get(0),
                )?;
                if !taken {
                    tx.execute(
                        &format!("UPDATE {table} SET uid = ?2 WHERE id = ?1"),
                        params![id, uid],
                    )?;
                    break;
                }
            }
        }
    }
    Ok(())
}

fn uids(conn: &Connection, table: &str) -> Result<BTreeMap<i64, String>> {
    Ok(conn
        .prepare(&format!(
            "SELECT id, uid FROM {table} WHERE uid IS NOT NULL"
        ))?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?)
}

fn by_uid(conn: &Connection, table: &str, uid: &str) -> Result<Option<i64>> {
    Ok(conn
        .query_row(
            &format!("SELECT id FROM {table} WHERE uid = ?1"),
            [uid],
            |r| r.get(0),
        )
        .optional()?)
}

/// The hash of a file of a template. `None` if its content is not here.
fn file_sha(tx: &Transaction<'_>, blob: &str) -> Result<Option<String>> {
    let known = tx
        .query_row(
            "SELECT sha FROM device_files WHERE blob_key = ?1",
            [blob],
            |r| r.get(0),
        )
        .optional()?;
    if known.is_some() {
        return Ok(known);
    }
    let Some(data) = compose::get_blob(tx, blob)? else {
        return Ok(None);
    };
    let sha = hex(&Sha256::digest(&data));
    tx.execute(
        "INSERT INTO device_files (blob_key, sha) VALUES (?1, ?2)",
        [blob, &sha],
    )?;
    Ok(Some(sha))
}

fn look_of(a: &AccountRow, signatures: &BTreeMap<i64, String>) -> AccountLook {
    let uid = |id: Option<i64>| id.and_then(|id| signatures.get(&id).cloned());
    AccountLook {
        name: a.display_name.clone(),
        label: a.label.clone(),
        color: a.color.clone(),
        icon: a.icon.clone(),
        photo: a.photo.as_ref().map(|p| BASE64.encode(p)),
        services: a.services,
        signature_new: uid(a.signature_new),
        signature_reply: uid(a.signature_reply),
    }
}

/// Everything this device has to share.
#[allow(clippy::too_many_lines, reason = "one short block per kind of record")]
fn present(tx: &Transaction<'_>) -> Result<BTreeMap<String, Value>> {
    name_texts(tx)?;
    let mut out = BTreeMap::new();
    let accounts = mail::list_accounts(tx)?;
    let names: BTreeMap<i64, String> = accounts
        .iter()
        .map(|a| (a.id, account_name(&a.provider, &a.email)))
        .collect();

    let current = settings::load(tx)?;
    for (key, value) in current.to_overrides()? {
        if setting_travels(&key) {
            out.insert(format!("settings/{key}"), value);
        }
    }
    for name in current
        .notifications
        .muted
        .iter()
        .filter_map(|id| names.get(id))
    {
        out.insert(format!("muted/{name}"), json!(true));
    }

    let signatures = uids(tx, "signatures")?;
    for s in compose::list_signatures(tx)? {
        if let Some(uid) = signatures.get(&s.id) {
            let shared = SharedSignature {
                name: s.name,
                html: s.body_html,
                above_quote: s.above_quote,
            };
            out.insert(format!("signature/{uid}"), serde_json::to_value(shared)?);
        }
    }
    let templates = uids(tx, "templates")?;
    for t in compose::list_templates(tx)? {
        let Some(uid) = templates.get(&t.id) else {
            continue;
        };
        let mut files = Vec::new();
        for f in &t.attachments {
            if let Some(sha) = file_sha(tx, &f.key)? {
                files.push(SharedFile {
                    sha,
                    name: f.filename.clone(),
                    mime: f.mime.clone(),
                    size: f.size,
                });
            }
        }
        let shared = SharedTemplate {
            name: t.name,
            subject: t.subject,
            html: t.body_html,
            account: t.account_id.and_then(|id| names.get(&id).cloned()),
            files,
        };
        out.insert(format!("template/{uid}"), serde_json::to_value(shared)?);
    }

    for a in &accounts {
        let name = &names[&a.id];
        out.insert(
            format!("account/{name}"),
            serde_json::to_value(look_of(a, &signatures))?,
        );
        if let (Some(imap), Some(smtp)) = (
            servers::get(tx, a.id, Protocol::Imap)?,
            servers::get(tx, a.id, Protocol::Smtp)?,
        ) {
            let DavUrls {
                calendars,
                contacts,
            } = servers::dav_urls(tx, a.id)?;
            let shared = Servers {
                imap: imap.config,
                smtp: smtp.config,
                calendars,
                contacts,
            };
            out.insert(format!("servers/{name}"), serde_json::to_value(shared)?);
        }
    }
    if !accounts.is_empty() {
        let order: Vec<&String> = accounts.iter().map(|a| &names[&a.id]).collect();
        out.insert(ORDER.into(), json!(order));
    }

    if let Some(reader) = parse(state(tx, READER)?) {
        out.insert(READER.into(), reader);
    }
    if let Some(me) = state(tx, DEVICE)?
        && current.ai.relay
        && cfg!(not(target_os = "android"))
    {
        out.insert(
            format!("helper/{me}"),
            json!({ "ready": current.ai.buttons && current.ai.claude }),
        );
    }

    for r in mail::list_category_rules(tx)? {
        out.insert(
            format!("rule/{}/{}", r.scope, piece(&r.value)),
            json!(r.category.as_str()),
        );
    }
    for l in lessons::list(tx)? {
        out.insert(
            format!("lesson/{}/{}", piece(&l.sender), piece(&l.subject)),
            json!({ "category": l.category.as_str(), "was": l.was.map(Category::as_str) }),
        );
    }
    for l in lessons::list_spam(tx)? {
        out.insert(format!("spam/{}", piece(&l.sender)), json!(l.spam));
    }
    for r in mail::list_remote_allowed(tx)? {
        out.insert(
            format!("images/{}/{}", r.scope, piece(&r.value)),
            json!(true),
        );
    }

    // A conversation is known by the message it had when it was put off.
    let mut stmt = tx.prepare_cached(
        "SELECT t.account_id, s.until, s.waiting_reply,
                (SELECT m.message_id_hdr FROM messages m
                 WHERE m.thread_id = s.thread_id AND m.message_id_hdr <> '' AND m.is_draft = 0
                   AND m.received_at <= s.last_message_at
                 ORDER BY m.received_at DESC, m.id DESC LIMIT 1)
         FROM snoozes s JOIN threads t ON t.id = s.thread_id",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, i64>(1)?,
            r.get::<_, bool>(2)?,
            r.get::<_, Option<String>>(3)?,
        ))
    })?;
    for row in rows {
        let (account, until, waiting, header) = row?;
        if let (Some(name), Some(header)) = (names.get(&account), header) {
            let kind = if waiting { "waiting" } else { "snooze" };
            out.insert(format!("{kind}/{name}/{}", piece(&header)), json!(until));
        }
    }
    let mut stmt = tx.prepare_cached(
        "SELECT account_id, message_id_hdr, category FROM messages
         WHERE category_source = 'user' AND message_id_hdr <> ''",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
        ))
    })?;
    for row in rows {
        let (account, header, category) = row?;
        if let Some(name) = names.get(&account) {
            out.insert(
                format!("category/{name}/{}", piece(&header)),
                json!(category),
            );
        }
    }

    let mut stmt =
        tx.prepare_cached("SELECT id, account_id, remote_id, visible, own_color FROM calendars")?;
    let rows = stmt.query_map([], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, i64>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, bool>(3)?,
            r.get::<_, Option<String>>(4)?,
        ))
    })?;
    for row in rows {
        let (id, account, remote, visible, color) = row?;
        let Some(name) = names.get(&account) else {
            continue;
        };
        let name = format!("{name}/{}", piece(&remote));
        if current.calendar.default_calendar == Some(id) {
            out.insert(DEFAULT_CALENDAR.into(), json!(name));
        }
        // As the server gives it: nothing to tell.
        if !visible || color.is_some() {
            out.insert(
                format!("calendar/{name}"),
                json!({ "visible": visible, "color": color }),
            );
        }
    }
    Ok(out)
}

// ---------------------------------------------------------------------------------------------
// Records

struct Row {
    value: Option<Value>,
    stamp: i64,
    local: Option<Value>,
    todo: bool,
}

fn parse(text: Option<String>) -> Option<Value> {
    text.and_then(|t| serde_json::from_str(&t).ok())
}

fn rows(conn: &Connection) -> Result<BTreeMap<String, Row>> {
    let mut stmt =
        conn.prepare_cached("SELECT key, value, stamp, local, todo FROM device_records")?;
    let rows = stmt.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            Row {
                value: parse(r.get(1)?),
                stamp: r.get(2)?,
                local: parse(r.get(3)?),
                todo: r.get(4)?,
            },
        ))
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Something that is gone here because what it was about is: it says nothing to the others.
fn lost(tx: &Transaction<'_>, key: &str) -> Result<bool> {
    let (kind, rest) = split(key);
    Ok(match kind {
        "account" | "servers" | "calendar" | "muted" => locate(tx, rest)?.is_none(),
        "snooze" | "waiting" | "category" => match locate(tx, rest)? {
            Some((account, header)) => message_thread(tx, account, &header)?.is_none(),
            None => true,
        },
        ORDER => true,
        _ => false,
    })
}

/// Notes what changed on this device since the last time. Returns whether there is anything to
/// tell the others. With `joining` what is already here gives way to what the others have.
pub fn collect(tx: &Transaction<'_>, device: &str, joining: bool) -> Result<bool> {
    let now = now_ms();
    let mut present = present(tx)?;
    let rows = rows(tx)?;
    let mut changed = false;
    let keys: BTreeSet<&String> = present
        .keys()
        .chain(
            rows.iter()
                .filter(|(_, r)| r.local.is_some())
                .map(|(k, _)| k),
        )
        .collect();
    let keys: Vec<String> = keys.into_iter().cloned().collect();
    for key in keys {
        let here = present.remove(&key);
        let row = rows.get(&key);
        if here.as_ref() == row.and_then(|r| r.local.as_ref()) {
            continue;
        }
        if here.is_none() && lost(tx, &key)? {
            let removed = matches!(split(&key).0, "account" | "servers");
            tx.execute(
                "UPDATE device_records SET local = NULL, todo = 1, hidden = ?2 WHERE key = ?1",
                params![key, removed],
            )?;
            continue;
        }
        // It has just appeared here, but the others already said how it should be.
        if let Some(r) = row
            && r.todo
            && r.local.is_none()
            && r.value.is_some()
            && !key.starts_with("servers/")
        {
            continue;
        }
        let mut value = here.clone();
        let mut todo = false;
        if let (true, Some(names), Some(r)) = (key == ORDER, here.as_ref().and_then(names_in), row)
        {
            let shared = r.value.as_ref().and_then(names_in).unwrap_or_default();
            let before = r.local.as_ref().and_then(names_in).unwrap_or_default();
            // An account that comes or goes does not say where it wants to be.
            todo = names.len() != before.len() || !names.iter().all(|n| before.contains(n));
            let order = if todo {
                joined(&shared, &names)
            } else {
                joined(&names, &shared)
            };
            if order == shared {
                tx.execute(
                    "UPDATE device_records SET local = ?2, todo = ?3 WHERE key = ?1",
                    params![key, here.as_ref().map(Value::to_string), todo],
                )?;
                continue;
            }
            value = Some(json!(order));
        }
        let stamp = if joining {
            0
        } else {
            // Never older than what it replaces, whatever the clocks say.
            now.max(row.map_or(0, |r| r.stamp + 1))
        };
        tx.execute(
            "INSERT INTO device_records (key, value, stamp, device, local, todo)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT (key) DO UPDATE SET value = ?2, stamp = ?3, device = ?4, local = ?5,
               todo = ?6, hidden = 0",
            params![
                key,
                value.as_ref().map(Value::to_string),
                stamp,
                device,
                here.as_ref().map(Value::to_string),
                todo
            ],
        )?;
        changed = true;
    }
    Ok(changed)
}

fn names_in(value: &Value) -> Option<Vec<String>> {
    from(value)
}

/// `first`, then what only `second` has.
fn joined(first: &[String], second: &[String]) -> Vec<String> {
    let mut out = first.to_vec();
    out.extend(second.iter().filter(|n| !first.contains(n)).cloned());
    out
}

fn expired(r: &Record, now: i64) -> bool {
    match &r.value {
        None => r.stamp > 0 && r.stamp < now - TOMBSTONES,
        Some(v) if matches!(split(&r.key).0, "snooze" | "waiting") => {
            v.as_i64().is_none_or(|until| until < now - PAST_REMINDERS)
        }
        Some(_) => false,
    }
}

/// Takes the records of another device that are newer than ours. Returns how many.
pub fn merge(tx: &Transaction<'_>, records: &[Record]) -> Result<usize> {
    let now = now_ms();
    let mut taken = 0;
    let mut upsert = tx.prepare_cached(
        "INSERT INTO device_records (key, value, stamp, device, todo) VALUES (?1, ?2, ?3, ?4, 1)
         ON CONFLICT (key) DO UPDATE SET
           todo = iif(value IS excluded.value, todo, 1),
           value = excluded.value, stamp = excluded.stamp, device = excluded.device
         WHERE (excluded.stamp, excluded.device) > (stamp, device)",
    )?;
    for r in records {
        let private = r
            .key
            .strip_prefix("settings/")
            .is_some_and(|k| !setting_travels(k));
        if private || expired(r, now) {
            continue;
        }
        taken += upsert.execute(params![
            r.key,
            r.value.as_ref().map(Value::to_string),
            r.stamp,
            r.device
        ])?;
    }
    Ok(taken)
}

/// Everything known, for the others. What is too old is forgotten.
pub fn export(tx: &Transaction<'_>) -> Result<Vec<Record>> {
    let now = now_ms();
    let all: Vec<(Record, bool)> = tx
        .prepare_cached(
            "SELECT key, value, stamp, device, local IS NOT NULL FROM device_records ORDER BY key",
        )?
        .query_map([], |r| {
            Ok((
                Record {
                    key: r.get(0)?,
                    value: parse(r.get(1)?),
                    stamp: r.get(2)?,
                    device: r.get(3)?,
                },
                r.get(4)?,
            ))
        })?
        .collect::<rusqlite::Result<_>>()?;
    let mut out = Vec::new();
    for (record, here) in all {
        if !expired(&record, now) {
            out.push(record);
        } else if !here {
            tx.execute("DELETE FROM device_records WHERE key = ?1", [&record.key])?;
        }
    }
    Ok(out)
}

// ---------------------------------------------------------------------------------------------
// Files of the templates

fn files_of(value: &Value) -> impl Iterator<Item = &str> {
    value["files"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|f| f["sha"].as_str())
}

/// Hashes of the files of every template, here or elsewhere, and which of them are here.
pub fn files(conn: &Connection) -> Result<BTreeMap<String, bool>> {
    let values: Vec<String> = conn
        .prepare(
            "SELECT value FROM device_records WHERE key LIKE 'template/%' AND value IS NOT NULL",
        )?
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    let mut out = BTreeMap::new();
    for value in values.into_iter().filter_map(|v| parse(Some(v))) {
        for sha in files_of(&value) {
            if !out.contains_key(sha) {
                out.insert(sha.to_owned(), blob_of(conn, sha)?.is_some());
            }
        }
    }
    Ok(out)
}

fn blob_of(conn: &Connection, sha: &str) -> Result<Option<String>> {
    Ok(conn
        .query_row(
            "SELECT f.blob_key FROM device_files f JOIN blobs b ON b.key = f.blob_key
             WHERE f.sha = ?1 LIMIT 1",
            [sha],
            |r| r.get(0),
        )
        .optional()?)
}

pub fn file(conn: &Connection, sha: &str) -> Result<Option<Vec<u8>>> {
    match blob_of(conn, sha)? {
        Some(key) => compose::get_blob(conn, &key),
        None => Ok(None),
    }
}

/// Keeps a file that came from another device, if it is what it says to be.
pub fn put_file(tx: &Transaction<'_>, sha: &str, data: &[u8]) -> Result<bool> {
    if hex(&Sha256::digest(data)) != sha {
        return Ok(false);
    }
    let key = format!("shared-{sha}");
    compose::put_blob(tx, &key, data)?;
    tx.execute(
        "INSERT OR REPLACE INTO device_files (blob_key, sha) VALUES (?1, ?2)",
        [&key, sha],
    )?;
    Ok(true)
}

// ---------------------------------------------------------------------------------------------
// Applying

/// The order matters: accounts name signatures, everything else names accounts.
const KINDS: [&str; 19] = [
    "settings",
    "signature",
    "account",
    "servers",
    ORDER,
    "template",
    "muted",
    "calendar",
    DEFAULT_CALENDAR,
    "rule",
    "lesson",
    "spam",
    "images",
    "category",
    "snooze",
    "waiting",
    READER,
    "helper",
    "",
];

/// Brings here what came from the other devices. What is about accounts or messages that are
/// not here waits for them. `clean` makes safe the HTML. Call it right after [`collect`], in
/// the same transaction.
pub fn apply(tx: &Transaction<'_>, clean: &dyn Fn(&str) -> String) -> Result<Applied> {
    let waiting: Vec<(String, Option<Value>)> = tx
        .prepare_cached("SELECT key, value FROM device_records WHERE todo = 1 ORDER BY key")?
        .query_map([], |r| Ok((r.get(0)?, parse(r.get(1)?))))?
        .collect::<rusqlite::Result<_>>()?;
    let mut applied = Applied::default();
    if waiting.is_empty() {
        return Ok(applied);
    }
    let mut threads = BTreeSet::new();
    for kind in KINDS {
        let mine: Vec<&(String, Option<Value>)> =
            waiting.iter().filter(|(k, _)| split(k).0 == kind).collect();
        if kind == "settings" && !mine.is_empty() {
            apply_settings(tx, &mine)?;
            applied.settings = true;
        }
        for (key, value) in mine {
            if kind == "settings" || apply_one(tx, key, value.as_ref(), clean, &mut threads)? {
                tx.execute("UPDATE device_records SET todo = 0 WHERE key = ?1", [key])?;
                match kind {
                    "signature" | "template" => applied.texts = true,
                    "account" | ORDER => applied.accounts = true,
                    "muted" | DEFAULT_CALENDAR => applied.settings = true,
                    "calendar" => applied.calendars = true,
                    "rule" | "lesson" | "spam" | "category" | "snooze" | "waiting" => {
                        applied.mail = true;
                    }
                    _ => {}
                }
            }
        }
    }
    mail::refresh_threads(tx, &threads)?;

    // What is here now came from the others, not from the user.
    let present = present(tx)?;
    for (key, row) in rows(tx)? {
        let here = present.get(&key);
        if here != row.local.as_ref() {
            tx.execute(
                "UPDATE device_records SET local = ?2 WHERE key = ?1",
                params![key, here.map(Value::to_string)],
            )?;
        }
    }
    Ok(applied)
}

fn apply_settings(tx: &Transaction<'_>, changes: &[&(String, Option<Value>)]) -> Result<()> {
    let mut values = settings::load(tx)?.to_overrides()?;
    for (key, value) in changes {
        let key = split(key).1;
        match value {
            Some(v) => values.insert(key.to_owned(), v.clone()),
            None => values.remove(key),
        };
    }
    let merged = Settings::from_overrides(values.iter().map(|(k, v)| (k.as_str(), v.clone())));
    settings::save(tx, merged)?;
    Ok(())
}

fn from<T: serde::de::DeserializeOwned>(value: &Value) -> Option<T> {
    serde_json::from_value(value.clone()).ok()
}

/// Returns whether it is done: `false` means that something is missing here.
#[allow(clippy::too_many_lines, reason = "one arm per kind of record")]
fn apply_one(
    tx: &Transaction<'_>,
    key: &str,
    value: Option<&Value>,
    clean: &dyn Fn(&str) -> String,
    threads: &mut BTreeSet<i64>,
) -> Result<bool> {
    let (kind, rest) = split(key);
    match kind {
        "signature" => {
            let id = by_uid(tx, "signatures", rest)?;
            match value.map(from::<SharedSignature>) {
                None => {
                    if let Some(id) = id {
                        compose::delete_signature(tx, id)?;
                    }
                }
                Some(Some(s)) => {
                    let id = compose::save_signature(
                        tx,
                        &SignatureRow {
                            id: id.unwrap_or(0),
                            name: s.name,
                            body_html: clean(&s.html),
                            above_quote: s.above_quote,
                        },
                    )?;
                    tx.execute(
                        "UPDATE signatures SET uid = ?2 WHERE id = ?1",
                        params![id, rest],
                    )?;
                }
                Some(None) => return Ok(false),
            }
        }
        "template" => {
            let id = by_uid(tx, "templates", rest)?;
            match value.map(from::<SharedTemplate>) {
                None => {
                    if let Some(id) = id {
                        compose::delete_template(tx, id)?;
                    }
                }
                Some(Some(t)) => {
                    let mut attachments = Vec::new();
                    for f in t.files {
                        // Without its files it would lose them everywhere at the first change.
                        let Some(blob) = blob_of(tx, &f.sha)? else {
                            return Ok(false);
                        };
                        attachments.push(File {
                            key: blob,
                            attachment_id: None,
                            filename: f.name,
                            mime: f.mime,
                            size: f.size,
                        });
                    }
                    let account = match &t.account {
                        Some(name) => locate(tx, name)?.map(|(id, _)| id),
                        None => None,
                    };
                    let id = compose::save_template(
                        tx,
                        &TemplateRow {
                            id: id.unwrap_or(0),
                            name: t.name,
                            subject: t.subject,
                            body_html: clean(&t.html),
                            attachments,
                            account_id: account,
                        },
                    )?;
                    tx.execute(
                        "UPDATE templates SET uid = ?2 WHERE id = ?1",
                        params![id, rest],
                    )?;
                }
                Some(None) => return Ok(false),
            }
        }
        "account" => {
            let Some((id, _)) = locate(tx, rest)? else {
                return Ok(false);
            };
            // Removing an account concerns the device where it is done.
            if let Some(look) = value.and_then(from::<AccountLook>) {
                apply_look(tx, id, &look)?;
            }
        }
        READER => set_state(tx, READER, value.map(Value::to_string).as_deref())?,
        // Read where it is needed ([`helpers`]).
        "helper" => {}
        // They fill in the form of a new account and never touch a connected one.
        "servers" => return Ok(locate(tx, rest)?.is_some()),
        ORDER => {
            let mut ids = Vec::new();
            for name in value.and_then(from::<Vec<String>>).unwrap_or_default() {
                ids.extend(locate(tx, &name)?.map(|(id, _)| id));
            }
            mail::order_accounts(tx, &ids)?;
        }
        "muted" => {
            let Some((id, _)) = locate(tx, rest)? else {
                return Ok(false);
            };
            let mut current = settings::load(tx)?;
            current.notifications.muted.retain(|m| *m != id);
            if value.is_some() {
                current.notifications.muted.push(id);
            }
            settings::save(tx, current)?;
        }
        DEFAULT_CALENDAR => {
            let mut current = settings::load(tx)?;
            current.calendar.default_calendar = match value.and_then(Value::as_str) {
                None => None,
                Some(name) => match calendar_id(tx, name)? {
                    Some(id) => Some(id),
                    None => return Ok(false),
                },
            };
            settings::save(tx, current)?;
        }
        "calendar" => {
            let Some(id) = calendar_id(tx, rest)? else {
                return Ok(false);
            };
            let visible = value.is_none_or(|v| v["visible"].as_bool().unwrap_or(true));
            let color = value.and_then(|v| v["color"].as_str());
            tx.execute(
                "UPDATE calendars SET visible = ?2, own_color = ?3 WHERE id = ?1",
                params![id, visible, color],
            )?;
        }
        "rule" => {
            let (scope, name) = split(rest);
            let name = unpiece(name).to_lowercase();
            if !matches!(scope, "sender" | "domain" | "list_id") || name.is_empty() {
                return Ok(true);
            }
            match value.and_then(Value::as_str).map(Category::parse) {
                None => {
                    tx.execute(
                        "DELETE FROM category_rules WHERE scope = ?1 AND value = ?2",
                        [scope, &name],
                    )?;
                }
                Some(Some(category)) => {
                    tx.execute(
                        "INSERT INTO category_rules (scope, value, category, created_at)
                         VALUES (?1, ?2, ?3, ?4)
                         ON CONFLICT (scope, value) DO UPDATE SET category = ?3, created_at = ?4",
                        params![scope, name, category.as_str(), now_ms()],
                    )?;
                    if scope != "list_id" {
                        threads.extend(mail::apply_rule(tx, scope, &name, category)?);
                    }
                }
                Some(None) => {}
            }
        }
        "lesson" => {
            let (sender, words) = split(rest);
            let (sender, words) = (unpiece(sender).to_lowercase(), unpiece(words));
            if sender.is_empty() {
                return Ok(true);
            }
            let category = |k: &str| value.and_then(|v| v[k].as_str()).and_then(Category::parse);
            if let Some(learned) = category("category") {
                lessons::save(tx, &sender, &words, learned, category("was"))?;
            } else if value.is_none() {
                tx.execute(
                    "DELETE FROM lessons WHERE sender = ?1 AND subject = ?2",
                    [&sender, &words],
                )?;
            }
        }
        "spam" => {
            let sender = unpiece(rest).to_lowercase();
            match value.map(Value::as_bool) {
                None => {
                    lessons::forget_spam(tx, &sender)?;
                }
                Some(Some(spam)) if !sender.is_empty() => lessons::save_spam(tx, &sender, spam)?,
                Some(_) => {}
            }
        }
        "images" => {
            let (scope, name) = split(rest);
            let name = unpiece(name);
            if !matches!(scope, "sender" | "domain") || name.is_empty() {
                return Ok(true);
            }
            if value.is_some() {
                mail::allow_remote_content(tx, scope, &name)?;
            } else {
                tx.execute(
                    "DELETE FROM remote_content_allow WHERE scope = ?1 AND value = ?2",
                    [scope, &name],
                )?;
            }
        }
        "category" => {
            let Some(category) = value.and_then(Value::as_str).and_then(Category::parse) else {
                return Ok(true);
            };
            let Some((account, header)) = locate(tx, rest)? else {
                return Ok(false);
            };
            let Some((message, thread, _)) = message_thread(tx, account, &header)? else {
                return Ok(false);
            };
            tx.execute(
                "UPDATE messages SET category = ?2, category_source = 'user',
                   category_reason = 'user' WHERE id = ?1",
                params![message, category.as_str()],
            )?;
            threads.insert(thread);
        }
        "snooze" | "waiting" => {
            let waiting = kind == "waiting";
            let found = match locate(tx, rest)? {
                Some((account, header)) => message_thread(tx, account, &header)?,
                None => None,
            };
            let Some((_, thread, at)) = found else {
                return Ok(value.is_none());
            };
            match value.and_then(Value::as_i64) {
                None => {
                    // The other kind of reminder may have taken its place.
                    if snooze::get(tx, thread)?.is_some_and(|s| s.waiting_reply == waiting) {
                        snooze::unsnooze(tx, &[thread])?;
                    }
                }
                Some(until) if waiting => {
                    if until > now_ms() || snooze::get(tx, thread)?.is_some() {
                        snooze::wait_reply(tx, thread, until, at)?;
                    }
                }
                // It came back while this device was off: there is nothing to put off.
                Some(until) if until <= now_ms() && snooze::get(tx, thread)?.is_none() => {}
                Some(until) => {
                    snooze::snooze(tx, &[thread], until)?;
                    // An answer that is already here brings it back at once.
                    tx.execute(
                        "UPDATE snoozes SET last_message_at = ?2 WHERE thread_id = ?1",
                        [thread, at],
                    )?;
                }
            }
            threads.insert(thread);
        }
        // From a newer version of the app: it stays, for the devices that understand it.
        _ => return Ok(false),
    }
    Ok(true)
}

fn calendar_id(conn: &Connection, name: &str) -> Result<Option<i64>> {
    let Some((account, remote)) = locate(conn, name)? else {
        return Ok(None);
    };
    Ok(conn
        .query_row(
            "SELECT id FROM calendars WHERE account_id = ?1 AND remote_id = ?2",
            params![account, remote],
            |r| r.get(0),
        )
        .optional()?)
}

fn apply_look(tx: &Transaction<'_>, id: i64, look: &AccountLook) -> Result<()> {
    mail::update_account_appearance(tx, id, &look.label, &look.color, &look.icon)?;
    let photo = look.photo.as_ref().and_then(|p| BASE64.decode(p).ok());
    tx.execute(
        "UPDATE accounts SET display_name = ?2, photo = ?3 WHERE id = ?1",
        params![id, look.name, photo],
    )?;
    if look.services.any() {
        mail::set_services(tx, id, look.services)?;
    }
    let signature = |uid: &Option<String>| match uid {
        Some(uid) => by_uid(tx, "signatures", uid),
        None => Ok(None),
    };
    compose::set_account_signatures(
        tx,
        id,
        signature(&look.signature_new)?,
        signature(&look.signature_reply)?,
    )
}

// ---------------------------------------------------------------------------------------------
// Accounts to connect

/// The accounts of the other devices that are not here and were not removed from here.
pub fn elsewhere(conn: &Connection) -> Result<Vec<Elsewhere>> {
    let rows: Vec<(String, String, Option<String>)> = conn
        .prepare(
            "SELECT a.key, a.value,
                    (SELECT s.value FROM device_records s
                     WHERE s.key = 'servers/' || substr(a.key, length('account/') + 1))
             FROM device_records a
             WHERE a.key LIKE 'account/%' AND a.value IS NOT NULL AND a.local IS NULL
               AND a.hidden = 0 ORDER BY a.key",
        )?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let mut out = Vec::new();
    for (key, look, servers) in rows {
        let rest = split(&key).1;
        let (provider, email) = split(rest);
        let Ok(look) = serde_json::from_str(&look) else {
            continue;
        };
        if locate(conn, rest)?.is_none() {
            out.push(Elsewhere {
                provider: unpiece(provider),
                email: unpiece(email),
                look,
                servers: servers.and_then(|s| serde_json::from_str(&s).ok()),
                key,
            });
        }
    }
    Ok(out)
}

/// Stops proposing an account on this device.
pub fn hide(tx: &Transaction<'_>, key: &str) -> Result<()> {
    tx.execute(
        "UPDATE device_records SET hidden = 1 WHERE key = ?1 AND local IS NULL",
        [key],
    )?;
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// The AI

/// The computers that answer for a phone, and whether they are ready to.
pub fn helpers(conn: &Connection) -> Result<BTreeMap<String, bool>> {
    let rows: Vec<(String, String)> = conn
        .prepare(
            "SELECT key, value FROM device_records WHERE key LIKE 'helper/%' AND value IS NOT NULL",
        )?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(rows
        .into_iter()
        .map(|(key, value)| {
            let ready = parse(Some(value)).is_some_and(|v| v["ready"] == true);
            (split(&key).1.to_owned(), ready)
        })
        .collect())
}

/// The device that reads the mail with the AI, and when it last said so.
pub fn reader(conn: &Connection) -> Result<Option<(String, i64)>> {
    Ok(parse(state(conn, READER)?)
        .and_then(|v| Some((v["device"].as_str()?.to_owned(), v["at"].as_i64()?))))
}

pub fn set_reader(tx: &Transaction<'_>, device: &str) -> Result<()> {
    let value = json!({ "device": device, "at": now_ms() }).to_string();
    set_state(tx, READER, Some(&value))
}
