//! What matters today, in a few lines, out of what is unread, planned and waiting.

use chrono::{Local, TimeZone};
use flymail_core::mail::Category;
use flymail_mcp_server::{Handle, Prefix};
use flymail_store::mail::{self as repo, ThreadQuery, ThreadRow, now_ms};
use flymail_store::rusqlite::Connection;
use flymail_store::{Store, StoreError, snooze};
use serde::{Deserialize, Serialize};
use specta::Type;

use super::{DATA, Question, json, wrapped};
use crate::commands::calendar::occurrences;
use crate::error::CommandResult;

const DAY: i64 = 86_400_000;
const MAIL: u32 = 24;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type, Default)]
#[serde(rename_all = "camelCase")]
pub enum PointKind {
    /// Somebody waits for an answer.
    Reply,
    Deadline,
    Event,
    #[default]
    #[serde(other)]
    Mail,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Point {
    #[serde(default)]
    #[specta(type = PointKind)]
    pub kind: PointKind,
    pub text: String,
    /// `thr_12` or `evt_5`, to open it.
    #[serde(default, rename = "ref")]
    #[specta(type = Option<String>)]
    pub target: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Brief {
    pub text: String,
    #[serde(default)]
    #[specta(type = Vec<Point>)]
    pub points: Vec<Point>,
}

fn clock(ms: i64, format: &str) -> String {
    Local
        .timestamp_millis_opt(ms)
        .single()
        .unwrap_or_default()
        .format(format)
        .to_string()
}

/// The beginning of the last message, on one line. The preview stops where it matters, and the
/// model would guess the rest.
fn said(c: &Connection, t: &ThreadRow) -> Result<String, StoreError> {
    let last = repo::get_thread(c, t.id)?
        .and_then(|(_, all)| all.into_iter().max_by_key(|m| m.received_at));
    let body = match last {
        Some(m) => repo::get_body(c, m.id)?.and_then(|b| b.text_plain),
        None => None,
    };
    let text = body
        .filter(|b| !b.trim().is_empty())
        .unwrap_or_else(|| t.snippet.clone());
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let most = if super::small() { 180 } else { 500 };
    Ok(line.chars().take(most).collect())
}

/// What there is to talk about, a line each.
pub async fn material(store: &Store) -> Result<String, StoreError> {
    let now = now_ms();
    let midnight = {
        let today = Local::now().date_naive().and_time(chrono::NaiveTime::MIN);
        Local
            .from_local_datetime(&today)
            .earliest()
            .map_or(now, |d| d.timestamp_millis())
    };
    let (mail, said, events, waiting) = store
        .read(move |c| {
            let folders = repo::list_folders(c)?
                .into_iter()
                .filter(|f| f.role.as_deref() == Some("inbox"))
                .map(|f| f.id)
                .collect::<Vec<_>>();
            let mut mail = Vec::new();
            for category in [
                Category::People,
                Category::Communications,
                Category::Notifications,
            ] {
                if folders.is_empty() {
                    break;
                }
                mail.extend(repo::list_threads(
                    c,
                    &ThreadQuery {
                        folders: folders.clone(),
                        category: Some(category),
                        unread_only: true,
                        read_only: false,
                        attachments_only: false,
                        before: None,
                        limit: MAIL,
                    },
                )?);
            }
            mail.retain(|t| t.last_message_at > now - 7 * DAY);
            mail.sort_by_key(|t| std::cmp::Reverse(t.last_message_at));
            mail.truncate(MAIL as usize);
            let said = mail
                .iter()
                .map(|t| said(c, t))
                .collect::<Result<Vec<_>, _>>()?;
            let events = occurrences(c, now, midnight + 2 * DAY)?;
            Ok((mail, said, events, snooze::list(c)?))
        })
        .await?;
    let mut lines = Vec::new();
    for (t, said) in mail.iter().zip(&said) {
        let who: Vec<&str> = t
            .participants
            .iter()
            .take(2)
            .map(|a| a.name.as_deref().unwrap_or(&a.email))
            .collect();
        lines.push(format!(
            "email non letta {} | {} | {} | {} | {}",
            Prefix::Thread.id(t.id),
            clock(t.last_message_at, "%a %H:%M"),
            who.join(", "),
            t.subject,
            said
        ));
    }
    for e in events.iter().take(20) {
        let handle = Handle {
            id: e.id.0,
            at: e.at.map(|a| a.0),
        };
        lines.push(format!(
            "evento {handle} | {} | {} | {}",
            if e.all_day {
                "tutto il giorno".into()
            } else {
                format!(
                    "{}–{}",
                    clock(e.start.0, "%a %H:%M"),
                    clock(e.end.0, "%H:%M")
                )
            },
            e.summary,
            e.location
        ));
    }
    for t in waiting.iter().take(8) {
        lines.push(format!(
            "promemoria {} | {}",
            Prefix::Thread.id(t.id),
            t.subject
        ));
    }
    Ok(lines.join("\n"))
}

pub fn question(material: &str) -> Question {
    Question {
        rules: format!(
            "Fai il punto della giornata all'utente di un'app di posta e calendario. {DATA} \
             Rispondi solo con JSON, senza altro testo: {{\"text\":\"una o due frasi, cordiali e \
             concrete, su com'è la giornata\",\"points\":[{{\"kind\":\"reply|deadline|event|mail\",\
             \"text\":\"che cosa conta e perché, al massimo quindici parole\",\"ref\":\"id\"}}]}}. \
             Al massimo cinque punti, dal più urgente: chi aspetta una risposta (reply), \
             scadenze (deadline), impegni di oggi (event), notizie importanti (mail). \"ref\" è \
             l'id della riga (thr_… o evt_…). Tralascia ciò che non conta. Se non c'è niente di \
             urgente dillo, con pochi punti o nessuno. Scrivi solo ciò che i messaggi dicono: non \
             dedurre colloqui, inviti o scadenze che non nominano, e non consigliare di leggere \
             la mail. Scrivi in italiano, senza grassetti."
        ),
        text: format!(
            "Adesso è {}.\n\n{}\n\nFai il punto della giornata.",
            Local::now().format("%A %Y-%m-%d %H:%M"),
            wrapped("elenco", material)
        ),
        job: super::Job::Quick,
    }
}

/// Reads what the model answered to [`question`]; an id that was not in the list is left out.
pub fn brief(answer: &str, material: &str) -> CommandResult<Brief> {
    let mut b: Brief = json(answer)?;
    b.points.retain(|p| !p.text.trim().is_empty());
    b.points.truncate(5);
    for p in &mut b.points {
        p.target = p.target.take().filter(|t| {
            t.contains('_') && material.split_whitespace().any(|word| word == t.as_str())
        });
    }
    Ok(b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_only_what_can_be_opened() {
        let b = brief(
            r#"{"text":"Giornata piena.","points":[
                {"kind":"reply","text":"Rispondi a Mario","ref":"thr_12"},
                {"kind":"boh","text":"Altro","ref":"thr_99"},{"text":" "}]}"#,
            "email non letta thr_12 | lun 10:00 | Mario",
        )
        .unwrap();
        assert_eq!(b.points.len(), 2);
        assert_eq!(b.points[0].target.as_deref(), Some("thr_12"));
        assert_eq!(
            (b.points[1].kind, &b.points[1].target),
            (PointKind::Mail, &None)
        );
        assert!(!question("a").rules.contains('\n'));
    }
}
