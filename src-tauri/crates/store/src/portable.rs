//! Settings, signatures, templates and rules in one file, to take them to another computer
//! (`docs/UI_SPEC.md` §12, "Avanzate"). No accounts, passwords, tokens or messages.

use std::collections::BTreeMap;

use flymail_core::Settings;
use flymail_core::mail::Category;
use rusqlite::{Connection, Transaction, params};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::compose::{self, SignatureRow, TemplateRow};
use crate::mail::{self, now_ms};
use crate::{StoreError, settings};

type Result<T> = std::result::Result<T, StoreError>;

pub const FORMAT: u32 = 1;

/// They name accounts and calendars of this computer, open it to its agents, or choose the
/// model that answers on it.
const LOCAL: [&str; 7] = [
    "calendar.defaultCalendar",
    "notifications.muted",
    "agents.",
    "ai.model",
    "ai.effort",
    "ai.reader",
    "ai.nano",
];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Portable {
    /// Version of this format.
    pub flymail: u32,
    /// Only what differs from the defaults.
    pub settings: BTreeMap<String, Value>,
    #[serde(default)]
    pub signatures: Vec<Signature>,
    #[serde(default)]
    pub templates: Vec<Template>,
    #[serde(default)]
    pub rules: Vec<Rule>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Signature {
    pub name: String,
    pub html: String,
    #[serde(default)]
    pub above_quote: bool,
}

/// Its attachments stay behind.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Template {
    pub name: String,
    #[serde(default)]
    pub subject: String,
    pub html: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rule {
    pub scope: String,
    pub value: String,
    pub category: Category,
}

/// How many things came in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Imported {
    pub signatures: u32,
    pub templates: u32,
    pub rules: u32,
}

fn travels(key: &str) -> bool {
    !LOCAL
        .iter()
        .any(|l| key == *l || (l.ends_with('.') && key.starts_with(l)))
}

pub fn export(conn: &Connection) -> Result<Portable> {
    let mut values = settings::load(conn)?.to_overrides()?;
    values.retain(|k, _| travels(k));
    Ok(Portable {
        flymail: FORMAT,
        settings: values,
        signatures: compose::list_signatures(conn)?
            .into_iter()
            .map(|s| Signature {
                name: s.name,
                html: s.body_html,
                above_quote: s.above_quote,
            })
            .collect(),
        templates: compose::list_templates(conn)?
            .into_iter()
            .map(|t| Template {
                name: t.name,
                subject: t.subject,
                html: t.body_html,
            })
            .collect(),
        rules: mail::list_category_rules(conn)?
            .into_iter()
            .map(|r| Rule {
                scope: r.scope,
                value: r.value,
                category: r.category,
            })
            .collect(),
    })
}

/// Takes the settings of the file and adds what is missing here: nothing is deleted, and
/// importing twice changes nothing more. `clean` makes safe the HTML of the file.
pub fn import(
    tx: &Transaction<'_>,
    file: &Portable,
    clean: impl Fn(&str) -> String,
) -> Result<Imported> {
    let mut values: BTreeMap<String, Value> = settings::load(tx)?.to_overrides()?;
    values.retain(|k, _| !travels(k));
    values.extend(
        file.settings
            .iter()
            .filter(|(k, _)| travels(k))
            .map(|(k, v)| (k.clone(), v.clone())),
    );
    let merged = Settings::from_overrides(values.iter().map(|(k, v)| (k.as_str(), v.clone())));
    settings::save(tx, merged)?;

    let mut done = Imported::default();
    let have = compose::list_signatures(tx)?;
    for s in &file.signatures {
        let html = clean(&s.html);
        if s.name.trim().is_empty() || have.iter().any(|h| h.name == s.name && h.body_html == html)
        {
            continue;
        }
        compose::save_signature(
            tx,
            &SignatureRow {
                id: 0,
                name: s.name.clone(),
                body_html: html,
                above_quote: s.above_quote,
            },
        )?;
        done.signatures += 1;
    }
    let have = compose::list_templates(tx)?;
    for t in &file.templates {
        let html = clean(&t.html);
        if t.name.trim().is_empty() || have.iter().any(|h| h.name == t.name && h.body_html == html)
        {
            continue;
        }
        compose::save_template(
            tx,
            &TemplateRow {
                id: 0,
                name: t.name.clone(),
                subject: t.subject.clone(),
                body_html: html,
                attachments: Vec::new(),
                account_id: None,
            },
        )?;
        done.templates += 1;
    }
    for r in &file.rules {
        if !matches!(r.scope.as_str(), "sender" | "domain" | "list_id") || r.value.is_empty() {
            continue;
        }
        let added = tx.execute(
            "INSERT INTO category_rules (scope, value, category, created_at)
             VALUES (?1, ?2, ?3, ?4) ON CONFLICT (scope, value) DO NOTHING",
            params![
                r.scope,
                r.value.to_lowercase(),
                r.category.as_str(),
                now_ms()
            ],
        )?;
        done.rules += u32::try_from(added).unwrap_or(0);
    }
    Ok(done)
}
