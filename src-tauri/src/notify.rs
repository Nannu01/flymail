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
use tauri::{AppHandle, Emitter};
#[cfg(desktop)]
use tauri_plugin_notification::NotificationExt;
use tokio::sync::Notify;

use crate::commands::calendar::Reminder;
#[cfg(desktop)]
use crate::commands::calendar::reminders_between;
use crate::tints::{self, Tint};

/// A sync tells about its changes many times in a row: they are looked at together.
const SETTLE: Duration = Duration::from_secs(2);
/// More messages than these, in one go, make a single notification.
const ONE_BY_ONE: usize = 3;
/// Messages do not always arrive in the order they were received.
const OUT_OF_ORDER: i64 = 10 * 60 * 1000;
const MINUTE: i64 = 60 * 1000;

#[cfg(target_os = "macos")]
const SOUND: &str = "NSUserNotificationDefaultSoundName";
#[cfg(all(desktop, not(target_os = "macos")))]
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

/// What a notification is about: on Android each of these is a channel of its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Topic {
    Mail,
    Reminders,
    Events,
    Accounts,
}

/// Something to tell, ready to be shown.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Notice {
    pub topic: Topic,
    pub title: String,
    pub body: String,
    pub sound: bool,
    pub target: Target,
    /// Where the mail arrived and who wrote it: Android shows them, the computers cannot.
    pub account: Option<AccountMark>,
    pub sender: Option<Sender>,
}

/// An account at a glance.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AccountMark {
    pub id: i64,
    /// Its name, when there are others to tell it from.
    pub label: Option<String>,
    pub color: Tint,
}

/// Who wrote a message, with what is needed to draw the picture of the message list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Sender {
    pub name: String,
    pub address: String,
    pub at: i64,
    pub initials: String,
    pub ink: Tint,
    pub paper: Tint,
    /// `WebP`, base64. Looked up only where it is shown ([`crate::phone::notify`]).
    pub picture: Option<String>,
}

impl Sender {
    fn of(m: &NewMessage) -> Self {
        let (ink, paper) = tints::of_initials(&m.address);
        Self {
            name: m.from.clone(),
            address: m.address.clone(),
            at: m.received_at,
            initials: tints::initials(&m.from),
            ink,
            paper,
            picture: None,
        }
    }
}

/// Shows a notification of the system.
#[cfg(desktop)]
pub fn present(app: &AppHandle, notice: &Notice) {
    let mut n = app
        .notification()
        .builder()
        .title(&notice.title)
        .body(&notice.body)
        .extra("open", &notice.target);
    if notice.sound {
        n = n.sound(SOUND);
    }
    if let Err(e) = n.show() {
        tracing::warn!(error = %e, "cannot show a notification");
    }
}

#[cfg(mobile)]
pub fn present(_app: &AppHandle, notice: &Notice) {
    crate::phone::notify(notice);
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
        #[cfg(desktop)]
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

    /// The user is looking at Flymail.
    fn in_front(&self) -> bool {
        crate::sync::window_active(&self.app)
    }

    fn show(&self, notices: &[Notice]) {
        for n in notices {
            present(&self.app, n);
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
                let everything = wishes(&self.store).await.everything;
                let found = self
                    .store
                    .read(move |c| notify::new_messages(c, account, floor, everything))
                    .await;
                match found {
                    Ok(found) => {
                        let fresh = mark.take(found, repo::now_ms());
                        #[cfg(desktop)]
                        if !fresh.is_empty() {
                            let (app, new) = (self.app.clone(), fresh.clone());
                            tauri::async_runtime::spawn(async move {
                                crate::ai::finder::arrived(&app, new).await;
                            });
                        }
                        if !self.in_front() {
                            let notices = about_mail(&self.store, account, fresh).await;
                            #[cfg(mobile)]
                            let notices = crate::phone::with_pictures(&self.store, notices).await;
                            self.show(&notices);
                        }
                    }
                    Err(e) => tracing::warn!(account, error = %e, "cannot look for new messages"),
                }
            }
        }
    }

    /// Conversations came back with "Ricorda dopo".
    pub async fn came_back(&self, threads: Vec<i64>) {
        if !self.in_front() {
            self.show(about_reminders(&self.store, threads).await.as_slice());
        }
    }

    /// Events of a message were written in the calendar by themselves.
    #[cfg(desktop)]
    pub async fn written(&self, titles: &[String], thread: i64) {
        let s = wishes(&self.store).await;
        if self.in_front() || !s.events || quiet(&s) {
            return;
        }
        self.show(&[Notice {
            topic: Topic::Events,
            title: "Aggiunto al calendario".into(),
            body: titles.join(", "),
            sound: false,
            target: Target::Thread { id: thread },
            account: None,
            sender: None,
        }]);
    }

    /// An account needs the user to sign in again.
    pub async fn needs_sign_in(&self, label: &str) {
        if !self.in_front() {
            self.show(&[about_sign_in(&self.store, label).await]);
        }
    }

    /// Shows how they look and sound.
    pub async fn try_out(&self) {
        self.show(&[Notice {
            topic: Topic::Reminders,
            title: "Le notifiche funzionano".into(),
            body: "Flymail ti avviserà così.".into(),
            sound: wishes(&self.store).await.sound,
            target: Target::Reminders,
            account: None,
            sender: None,
        }]);
    }

    async fn run_events(self: Arc<Self>) {
        // On a phone the alarms may have looked already: the last time is in the database.
        #[cfg(desktop)]
        let mut last = repo::now_ms();
        loop {
            // On the minute, like the reminders.
            let left = MINUTE - repo::now_ms().rem_euclid(MINUTE);
            tokio::time::sleep(Duration::from_millis(left.unsigned_abs() + 50)).await;
            #[cfg(desktop)]
            let due = {
                let now = repo::now_ms();
                let from = last;
                last = now;
                self.store
                    .read(move |c| reminders_between(c, from, now))
                    .await
            };
            #[cfg(mobile)]
            let due = crate::background::events_due(&self.store).await;
            match due {
                Ok(due) if !due.is_empty() => self.tell_events(&due).await,
                Ok(_) => {}
                Err(e) => tracing::warn!(error = %e, "cannot look for the reminders of events"),
            }
        }
    }

    async fn tell_events(&self, due: &[Reminder]) {
        let notices = about_events(&self.store, due).await;
        if !self.in_front() {
            self.show(&notices);
            return;
        }
        for n in notices {
            let _ = self.app.emit(
                "event-reminder",
                InApp {
                    title: n.title,
                    body: n.body,
                    target: n.target,
                },
            );
        }
    }
}

async fn wishes(store: &Store) -> NotificationSettings {
    store
        .read(settings::load)
        .await
        .map(|s| s.notifications)
        .unwrap_or_default()
}

/// What to say of the messages just arrived in an account.
pub async fn about_mail(store: &Store, account: i64, mut messages: Vec<NewMessage>) -> Vec<Notice> {
    let s = wishes(store).await;
    messages.retain(|m| s.everything || s.categories.contains(&m.category));
    if messages.is_empty() || !s.mail || s.muted.contains(&account) || quiet(&s) {
        return Vec::new();
    }
    let accounts = store.read(repo::list_accounts).await.unwrap_or_default();
    let mark = accounts
        .iter()
        .find(|a| a.id == account)
        .map(|a| AccountMark {
            id: a.id,
            label: (accounts.len() > 1).then(|| a.label.clone()),
            color: tints::of_account(&a.color),
        });
    let label = mark.as_ref().and_then(|m| m.label.clone());
    let notice = |of: &[NewMessage], sound: bool| {
        let (title, body, target) = describe(of, label.as_deref(), s.preview);
        Notice {
            topic: Topic::Mail,
            title,
            body,
            sound,
            target,
            account: mark.clone(),
            sender: of.first().map(Sender::of),
        }
    };
    if messages.len() > ONE_BY_ONE {
        return vec![Notice {
            target: Target::Inbox { account },
            sender: None,
            ..notice(&messages, s.sound)
        }];
    }
    messages
        .iter()
        .enumerate()
        // One sound is enough.
        .map(|(n, m)| notice(std::slice::from_ref(m), s.sound && n == 0))
        .collect()
}

/// What to say of the conversations that came back with "Ricorda dopo".
pub async fn about_reminders(store: &Store, threads: Vec<i64>) -> Option<Notice> {
    let s = wishes(store).await;
    if !s.reminders || quiet(&s) {
        return None;
    }
    let rows = store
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
        [] => return None,
        [t] if s.preview => (subject(t), Target::Thread { id: t.id }),
        [t] => ("Una conversazione".to_owned(), Target::Thread { id: t.id }),
        many => (format!("{} conversazioni", many.len()), Target::Reminders),
    };
    let title = if rows.iter().all(|t| t.waiting_reply) {
        "Nessuno ha risposto"
    } else {
        "Te lo ricordo adesso"
    };
    Some(Notice {
        topic: Topic::Reminders,
        title: title.into(),
        body,
        sound: s.sound,
        target,
        account: None,
        sender: None,
    })
}

pub async fn about_sign_in(store: &Store, label: &str) -> Notice {
    let s = wishes(store).await;
    Notice {
        topic: Topic::Accounts,
        title: format!("{label} va ricollegato"),
        body: "L'accesso non è più valido: finché non lo rinnovi la posta non si aggiorna.".into(),
        sound: s.sound && !quiet(&s),
        target: Target::Accounts,
        account: None,
        sender: None,
    }
}

pub async fn about_events(store: &Store, due: &[Reminder]) -> Vec<Notice> {
    let s = wishes(store).await;
    if !s.events {
        return Vec::new();
    }
    let now = Local::now();
    due.iter()
        .map(|r| {
            let mut body = when(r, &now);
            if !r.location.is_empty() {
                body.push_str(" · ");
                body.push_str(&r.location);
            }
            Notice {
                topic: Topic::Events,
                title: if r.summary.is_empty() {
                    "(senza titolo)".into()
                } else {
                    r.summary.clone()
                },
                body,
                // An appointment matters at night too, but it does not wake anybody up.
                sound: s.sound && !quiet(&s),
                target: Target::Day { at: r.start },
                account: None,
                sender: None,
            }
        })
        .collect()
}

fn quiet(s: &NotificationSettings) -> bool {
    s.silent_at(u8::try_from(Local::now().hour()).unwrap_or(0))
}

/// Brings the window in front, on what the notification was about.
#[cfg(desktop)]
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
            address: format!("{from}@example.org"),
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
