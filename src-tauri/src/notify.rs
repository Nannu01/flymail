//! Native notifications (`docs/UI_SPEC.md` §18): new mail, events, reminders, accounts that
//! need the user. The approvals of the agents are in `agents`: they are never silenced.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use chrono::{DateTime, Datelike, Local, NaiveDate, TimeZone, Timelike, Utc};
use flymail_core::settings::NotificationSettings;
use flymail_store::notify::{self, NewMessage};
use flymail_store::{Store, mail as repo, settings};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_notification::NotificationExt;
use tokio::sync::Notify;

use crate::commands::calendar::{Reminder, reminders_between};

/// A sync tells about its changes many times in a row: they are looked at together.
const SETTLE: Duration = Duration::from_secs(2);
/// More messages than these, in one go, make a single notification.
const ONE_BY_ONE: usize = 3;
/// Messages do not always arrive in the order they were received.
const OUT_OF_ORDER: i64 = 10 * 60 * 1000;
const MINUTE: i64 = 60 * 1000;

#[cfg(target_os = "macos")]
const SOUND: &str = "NSUserNotificationDefaultSoundName";
#[cfg(not(target_os = "macos"))]
const SOUND: &str = "Default";

/// What a click on a notification opens.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Target {
    Thread {
        id: i64,
    },
    /// The inbox of an account.
    Inbox {
        account: i64,
    },
    /// The conversations that came back.
    Reminders,
    Day {
        at: i64,
    },
    Accounts,
}

/// The same reminder, inside the window when the user is looking at it.
#[derive(Debug, Clone, Serialize)]
struct InApp {
    title: String,
    body: String,
    target: Target,
}

/// What was already told about an account.
#[derive(Debug, Default)]
struct Mark {
    /// Messages received up to here are old.
    floor: i64,
    seen: HashSet<i64>,
}

impl Mark {
    /// The messages never seen before, and from now on they are.
    fn take(&mut self, found: Vec<NewMessage>, now: i64) -> Vec<NewMessage> {
        let fresh: Vec<_> = found
            .into_iter()
            .filter(|m| self.seen.insert(m.id))
            .collect();
        if let Some(last) = fresh.iter().map(|m| m.received_at).max() {
            self.floor = self.floor.max(last.min(now) - OUT_OF_ORDER);
        }
        fresh
    }
}

#[derive(Debug)]
pub struct Notifier {
    app: AppHandle,
    store: Store,
    changed: Mutex<BTreeSet<i64>>,
    wake: Notify,
}

impl Notifier {
    /// Starts looking for something to tell.
    pub fn start(app: &AppHandle, store: Store) -> Arc<Self> {
        let this = Arc::new(Self {
            app: app.clone(),
            store,
            changed: Mutex::default(),
            wake: Notify::new(),
        });
        app.notification().on_action(clicked(app)).ok();
        tauri::async_runtime::spawn(this.clone().run_mail());
        tauri::async_runtime::spawn(this.clone().run_events());
        this
    }

    /// The mail of an account changed: there may be new messages.
    pub fn mail_changed(&self, account: i64) {
        self.changed
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(account);
        self.wake.notify_one();
    }

    async fn settings(&self) -> NotificationSettings {
        self.store
            .read(settings::load)
            .await
            .map(|s| s.notifications)
            .unwrap_or_default()
    }

    /// The user is looking at Flymail.
    fn in_front(&self) -> bool {
        self.app
            .get_webview_window("main")
            .is_some_and(|w| w.is_focused().unwrap_or(false))
    }

    fn show(&self, title: &str, body: &str, sound: bool, target: &Target) {
        let mut n = self
            .app
            .notification()
            .builder()
            .title(title)
            .body(body)
            .extra("open", target);
        if sound {
            n = n.sound(SOUND);
        }
        if let Err(e) = n.show() {
            tracing::warn!(error = %e, "cannot show a notification");
        }
    }

    async fn run_mail(self: Arc<Self>) {
        let started = repo::now_ms();
        let latest = match self.store.read(notify::latest_received).await {
            Ok(l) => l,
            Err(e) => {
                tracing::error!(error = %e, "no notifications of new mail");
                return;
            }
        };
        let mut marks: HashMap<i64, Mark> = latest
            .into_iter()
            .map(|(account, at)| {
                let floor = at.min(started);
                (
                    account,
                    Mark {
                        floor,
                        ..Mark::default()
                    },
                )
            })
            .collect();
        loop {
            self.wake.notified().await;
            tokio::time::sleep(SETTLE).await;
            let accounts =
                std::mem::take(&mut *self.changed.lock().unwrap_or_else(PoisonError::into_inner));
            for account in accounts {
                // An account just added brings years of messages: none of them is news.
                let mark = marks.entry(account).or_insert_with(|| Mark {
                    floor: repo::now_ms(),
                    ..Mark::default()
                });
                let floor = mark.floor;
                let everything = self.settings().await.everything;
                let found = self
                    .store
                    .read(move |c| notify::new_messages(c, account, floor, everything))
                    .await;
                match found {
                    Ok(found) => {
                        let fresh = mark.take(found, repo::now_ms());
                        self.tell_mail(account, fresh).await;
                    }
                    Err(e) => tracing::warn!(account, error = %e, "cannot look for new messages"),
                }
            }
        }
    }

    async fn tell_mail(&self, account: i64, mut messages: Vec<NewMessage>) {
        let s = self.settings().await;
        messages.retain(|m| s.everything || s.categories.contains(&m.category));
        if messages.is_empty() || !s.mail || s.muted.contains(&account) || quiet(&s) {
            return;
        }
        if self.in_front() {
            return;
        }
        let accounts = self
            .store
            .read(repo::list_accounts)
            .await
            .unwrap_or_default();
        let label = accounts
            .iter()
            .find(|a| a.id == account)
            .filter(|_| accounts.len() > 1)
            .map(|a| a.label.clone());
        let (title, body, target) = describe(&messages, label.as_deref(), s.preview);
        if messages.len() > ONE_BY_ONE {
            self.show(&title, &body, s.sound, &Target::Inbox { account });
            return;
        }
        self.show(&title, &body, s.sound, &target);
        for m in &messages[1..] {
            let (title, body, target) =
                describe(std::slice::from_ref(m), label.as_deref(), s.preview);
            // One sound is enough.
            self.show(&title, &body, false, &target);
        }
    }

    /// Conversations came back with "Ricorda dopo".
    pub async fn came_back(&self, threads: Vec<i64>) {
        let s = self.settings().await;
        if !s.reminders || quiet(&s) || self.in_front() {
            return;
        }
        let rows = self
            .store
            .read(move |c| repo::threads_by_id(c, &threads))
            .await
            .unwrap_or_default();
        let subject = |t: &repo::ThreadRow| {
            if t.subject.is_empty() {
                "(senza oggetto)".to_owned()
            } else {
                t.subject.clone()
            }
        };
        let (body, target) = match rows.as_slice() {
            [] => return,
            [t] if s.preview => (subject(t), Target::Thread { id: t.id }),
            [t] => ("Una conversazione".to_owned(), Target::Thread { id: t.id }),
            many => (format!("{} conversazioni", many.len()), Target::Reminders),
        };
        self.show("Te lo ricordo adesso", &body, s.sound, &target);
    }

    /// An account needs the user to sign in again.
    pub async fn needs_sign_in(&self, label: &str) {
        let s = self.settings().await;
        if self.in_front() {
            return;
        }
        self.show(
            &format!("{label} va ricollegato"),
            "L'accesso non è più valido: finché non lo rinnovi la posta non si aggiorna.",
            s.sound && !quiet(&s),
            &Target::Accounts,
        );
    }

    /// Shows how they look and sound.
    pub async fn try_out(&self) {
        let s = self.settings().await;
        self.show(
            "Le notifiche funzionano",
            "Flymail ti avviserà così.",
            s.sound,
            &Target::Reminders,
        );
    }

    async fn run_events(self: Arc<Self>) {
        let mut last = repo::now_ms();
        loop {
            // On the minute, like the reminders.
            let left = MINUTE - repo::now_ms().rem_euclid(MINUTE);
            tokio::time::sleep(Duration::from_millis(left.unsigned_abs() + 50)).await;
            let now = repo::now_ms();
            let from = last;
            last = now;
            let due = self
                .store
                .read(move |c| reminders_between(c, from, now))
                .await;
            match due {
                Ok(due) if !due.is_empty() => self.tell_events(&due).await,
                Ok(_) => {}
                Err(e) => tracing::warn!(error = %e, "cannot look for the reminders of events"),
            }
        }
    }

    async fn tell_events(&self, due: &[Reminder]) {
        let s = self.settings().await;
        if !s.events {
            return;
        }
        let now = Local::now();
        for r in due {
            let title = if r.summary.is_empty() {
                "(senza titolo)"
            } else {
                &r.summary
            };
            let mut body = when(r, &now);
            if !r.location.is_empty() {
                body.push_str(" · ");
                body.push_str(&r.location);
            }
            let target = Target::Day { at: r.start };
            if self.in_front() {
                let _ = self.app.emit(
                    "event-reminder",
                    InApp {
                        title: title.to_owned(),
                        body,
                        target,
                    },
                );
            } else {
                // An appointment matters at night too, but it does not wake anybody up.
                self.show(title, &body, s.sound && !quiet(&s), &target);
            }
        }
    }
}

fn quiet(s: &NotificationSettings) -> bool {
    s.silent_at(u8::try_from(Local::now().hour()).unwrap_or(0))
}

/// Brings the window in front, on what the notification was about.
fn clicked(
    app: &AppHandle,
) -> impl Fn(&tauri_plugin_notification::ActionPerformed) + Send + Sync + 'static {
    let app = app.clone();
    move |action| {
        let target = action
            .notification()
            .and_then(|n| n.extra().get("open"))
            .and_then(|v| serde_json::from_value::<Target>(v.clone()).ok());
        let handle = app.clone();
        let _ = app.run_on_main_thread(move || {
            crate::window::show(&handle);
            if let Some(target) = target {
                let _ = handle.emit("open-target", target);
            }
        });
    }
}

fn shorten(text: &str, max: usize) -> String {
    let mut words = String::with_capacity(max);
    for word in text.split_whitespace() {
        if words.chars().count() + word.chars().count() >= max {
            words.push('…');
            return words;
        }
        if !words.is_empty() {
            words.push(' ');
        }
        words.push_str(word);
    }
    words
}

/// Title and text for the first message, or for all of them when they are many.
fn describe(
    messages: &[NewMessage],
    label: Option<&str>,
    preview: bool,
) -> (String, String, Target) {
    let with_account = |text: &str| match label {
        Some(l) => format!("{text} · {l}"),
        None => text.to_owned(),
    };
    let first = &messages[0];
    if messages.len() > ONE_BY_ONE {
        let mut names: Vec<&str> = Vec::new();
        for m in messages.iter().rev() {
            if !names.contains(&m.from.as_str()) {
                names.push(&m.from);
            }
        }
        let more = names.len().saturating_sub(3);
        names.truncate(3);
        let mut body = names.join(", ");
        if more > 0 {
            body = format!("{body} e altri {more}");
        }
        return (
            with_account(&format!("{} nuovi messaggi", messages.len())),
            body,
            Target::Thread { id: first.thread },
        );
    }
    let subject = if first.subject.trim().is_empty() {
        "(senza oggetto)".to_owned()
    } else {
        shorten(&first.subject, 90)
    };
    let body = if preview {
        let start = shorten(&first.snippet, 120);
        if start.is_empty() {
            subject
        } else {
            format!("{subject}\n{start}")
        }
    } else {
        "Nuovo messaggio".to_owned()
    };
    (
        with_account(&first.from),
        body,
        Target::Thread { id: first.thread },
    )
}

/// When an event starts, as one would say it.
fn when(r: &Reminder, now: &DateTime<Local>) -> String {
    let date = |ms: i64| -> Option<NaiveDate> {
        let utc = Utc.timestamp_millis_opt(ms).single()?;
        Some(if r.all_day {
            utc.date_naive()
        } else {
            utc.with_timezone(&Local).date_naive()
        })
    };
    let Some(day) = date(r.start) else {
        return String::new();
    };
    let name = match (day - now.date_naive()).num_days() {
        0 => "oggi".to_owned(),
        1 => "domani".to_owned(),
        _ => format!("il {}/{}", day.day(), day.month()),
    };
    if r.all_day {
        let mut c = name.chars();
        return c
            .next()
            .map(|f| f.to_uppercase().chain(c).collect())
            .unwrap_or_default();
    }
    let clock = Local
        .timestamp_millis_opt(r.start)
        .single()
        .map(|t| t.format("%H:%M").to_string())
        .unwrap_or_default();
    // The reminder comes a moment after its minute began.
    let minutes = (r.start - now.timestamp_millis() + MINUTE / 2).div_euclid(MINUTE);
    match minutes {
        ..=0 => format!("Adesso · {clock}"),
        1 => format!("Tra un minuto · {clock}"),
        2..=59 => format!("Tra {minutes} minuti · {clock}"),
        60 => format!("Tra un'ora · {clock}"),
        _ => {
            let at = format!("{name} alle {clock}");
            let mut c = at.chars();
            c.next()
                .map(|f| f.to_uppercase().chain(c).collect())
                .unwrap_or_default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use flymail_core::mail::Category;

    fn message(id: i64, from: &str, at: i64) -> NewMessage {
        NewMessage {
            id,
            thread: id * 10,
            received_at: at,
            from: from.into(),
            subject: "Esame di Reti".into(),
            snippet: "Ciao,  ti scrivo\nper   l'appello".into(),
            category: Category::People,
        }
    }

    #[test]
    fn each_message_is_told_once() {
        let mut mark = Mark {
            floor: 0,
            ..Mark::default()
        };
        let now = 100 * MINUTE;
        let two = vec![message(1, "a", 50 * MINUTE), message(2, "b", 60 * MINUTE)];
        assert_eq!(mark.take(two.clone(), now).len(), 2);
        assert_eq!(mark.take(two, now).len(), 0);
        // One received a little before arrives later.
        assert!(mark.floor < 55 * MINUTE);
        assert_eq!(mark.take(vec![message(3, "c", 55 * MINUTE)], now).len(), 1);
        // A wrong clock on the server does not silence what comes next.
        mark.take(vec![message(4, "d", 900 * MINUTE)], now);
        assert!(mark.floor <= now);
    }

    #[test]
    fn mail_in_words() {
        let one = [message(1, "Anna", 1)];
        assert_eq!(
            describe(&one, Some("PoliTo"), true),
            (
                "Anna · PoliTo".to_owned(),
                "Esame di Reti\nCiao, ti scrivo per l'appello".to_owned(),
                Target::Thread { id: 10 }
            )
        );
        let (title, body, _) = describe(&one, None, false);
        assert_eq!((title.as_str(), body.as_str()), ("Anna", "Nuovo messaggio"));
        let many: Vec<_> = ["Anna", "Bruno", "Anna", "Carla", "Dario", "Elio"]
            .iter()
            .zip(1..)
            .map(|(n, id)| message(id, n, id))
            .collect();
        let (title, body, _) = describe(&many, None, true);
        assert_eq!(title, "6 nuovi messaggi");
        assert_eq!(body, "Elio, Dario, Carla e altri 2");
    }

    #[test]
    fn events_in_words() {
        let now = Local.with_ymd_and_hms(2026, 12, 25, 10, 0, 1).unwrap();
        let of = |h: u32, m: u32, d: u32| Reminder {
            summary: String::new(),
            location: String::new(),
            start: Local
                .with_ymd_and_hms(2026, 12, d, h, m, 0)
                .unwrap()
                .timestamp_millis(),
            all_day: false,
        };
        assert_eq!(when(&of(10, 0, 25), &now), "Adesso · 10:00");
        assert_eq!(when(&of(10, 10, 25), &now), "Tra 10 minuti · 10:10");
        assert_eq!(when(&of(11, 0, 25), &now), "Tra un'ora · 11:00");
        assert_eq!(when(&of(15, 30, 25), &now), "Oggi alle 15:30");
        assert_eq!(when(&of(9, 0, 26), &now), "Domani alle 09:00");
        let day = Reminder {
            all_day: true,
            start: Utc
                .with_ymd_and_hms(2026, 12, 26, 0, 0, 0)
                .unwrap()
                .timestamp_millis(),
            ..of(0, 0, 26)
        };
        assert_eq!(when(&day, &now), "Domani");
    }

    #[test]
    fn long_texts_are_cut_between_words() {
        assert_eq!(shorten("uno due tre", 40), "uno due tre");
        assert_eq!(shorten("uno due tre", 8), "uno due…");
    }
}
