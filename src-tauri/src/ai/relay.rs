//! Claude for a phone, through the user's computer: the phone leaves a sealed question in the
//! folder the devices share, the computer asks its own Claude Code and leaves the answer
//! (`flymail_mail::devices::relay`). No key, no server, no open port.

use flymail_core::settings::{AiSettings, ClaudeModel, Effort};
use serde::{Deserialize, Serialize};

use super::{Job, Question};
use crate::error::CommandError;

/// A question on its way.
#[derive(Debug, Serialize, Deserialize)]
struct Asked {
    rules: String,
    text: String,
    job: Job,
    /// The choices of who asks.
    model: ClaudeModel,
    effort: Effort,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Said {
    Answer(String),
    Problem(CommandError),
}

impl Asked {
    #[cfg_attr(desktop, allow(dead_code, reason = "a phone asks"))]
    fn new(question: &Question, ai: AiSettings) -> Self {
        Self {
            rules: question.rules.clone(),
            text: question.text.clone(),
            job: question.job,
            model: ai.model,
            effort: ai.effort,
        }
    }
}

/// Whom to ask, in order: who answered last, then who was seen most recently. A computer whose
/// data is no longer in the folder is gone, unless the folder has not been read yet.
#[cfg_attr(desktop, allow(dead_code, reason = "a phone asks"))]
fn in_order(ready: Vec<String>, seen: &[String], last: Option<&str>) -> Vec<String> {
    let place = |id: &String| seen.iter().position(|s| s == id);
    let mut all: Vec<String> = ready
        .into_iter()
        .filter(|id| seen.is_empty() || place(id).is_some())
        .collect();
    all.sort_by_key(|id| (last != Some(id.as_str()), place(id)));
    all
}

#[cfg(desktop)]
pub use computer::serve;
#[cfg(mobile)]
pub use phone::{ask, helper, start};

#[cfg(desktop)]
mod computer {
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use flymail_awake::Awake;
    use flymail_mail::Provider;
    use flymail_mail::devices::relay::{Line, Request};
    use tauri::{AppHandle, Manager as _};
    use tokio::sync::Semaphore;

    use super::{Asked, Question, Said};
    use crate::ai::claude;
    use crate::devices::Ends;
    use crate::error::{CommandError, ErrorKind};
    use crate::state::AppState;

    /// How often to look for a question, and while somebody is asking.
    const EVERY: Duration = Duration::from_secs(5);
    const OFTEN: Duration = Duration::from_secs(2);
    /// How long after a question another is likely.
    const HOT: Duration = Duration::from_secs(300);
    /// Without the option, or without a folder.
    const OFF: Duration = Duration::from_secs(10);
    const SLOWEST: Duration = Duration::from_secs(120);
    /// Answers at the same time.
    const TOGETHER: usize = 3;

    /// Answers the user's phones as long as the app is open, if the user wants it.
    pub async fn serve(app: AppHandle) {
        let room = Arc::new(Semaphore::new(TOGETHER));
        let mut ends: Option<(Ends, Line)> = None;
        let mut awake: Option<Awake> = None;
        let mut last: Option<Instant> = None;
        let mut failures: u32 = 0;
        loop {
            let hot = last.is_some_and(|at| at.elapsed() < HOT);
            let wait = if failures > 0 {
                (EVERY * 2u32.pow(failures.min(5))).min(SLOWEST)
            } else if ends.is_none() {
                OFF
            } else if hot {
                OFTEN
            } else {
                EVERY
            };
            tokio::time::sleep(wait).await;
            let ai = super::super::choice();
            let state = app.state::<AppState>();
            let now = match state.devices.get() {
                Some(devices) if ai.relay && ai.claude && ai.buttons => {
                    devices.ends().await.unwrap_or_default()
                }
                _ => None,
            };
            let Some(now) = now else {
                (ends, awake) = (None, None);
                continue;
            };
            awake.get_or_insert_with(Awake::new);
            // Another code, or another account: another line.
            if ends.as_ref().is_none_or(|(e, _)| !e.same(&now)) {
                let line = Line::new(now.key.clone(), now.email.clone());
                ends = Some((now, line));
            }
            let Some((end, line)) = ends.as_mut() else {
                continue;
            };
            match line.listen(&end.provider, &end.me).await {
                Ok(all) => {
                    failures = 0;
                    if !all.is_empty() {
                        last = Some(Instant::now());
                    }
                    for request in all {
                        let line = Line::new(end.key.clone(), end.email.clone());
                        let provider = end.provider.clone();
                        let room = room.clone();
                        tauri::async_runtime::spawn(async move {
                            let _one = room.acquire().await;
                            answer(&line, &provider, request).await;
                        });
                    }
                }
                Err(e) => {
                    failures += 1;
                    tracing::info!(error = %e, failures, "cannot listen to the phone");
                }
            }
        }
    }

    async fn answer(line: &Line, provider: &Provider, request: Request) {
        let said = match serde_json::from_slice::<Asked>(&request.body) {
            Ok(asked) => {
                let ai = flymail_core::settings::AiSettings {
                    model: asked.model,
                    effort: asked.effort,
                    ..crate::ai::choice()
                };
                let question = Question {
                    // Through a batch file on Windows: one line, whoever wrote it.
                    rules: asked.rules.replace(['\r', '\n'], " "),
                    text: asked.text,
                    job: asked.job,
                };
                match claude::ask_with(question, ai).await {
                    Ok(text) => Said::Answer(text),
                    Err(e) => Said::Problem(e),
                }
            }
            Err(e) => Said::Problem(CommandError::new(ErrorKind::Invalid, e.to_string())),
        };
        let Ok(body) = serde_json::to_vec(&said) else {
            return;
        };
        for _ in 0..3 {
            match line.answer(provider, &request.id, &body).await {
                Ok(()) => return,
                Err(e) => tracing::warn!(error = %e, "the answer for the phone did not leave"),
            }
            tokio::time::sleep(Duration::from_secs(2)).await;
        }
    }
}

#[cfg(mobile)]
mod phone {
    use std::sync::{Mutex, OnceLock, PoisonError};
    use std::time::{Duration, Instant};

    use flymail_mail::devices::relay::{Line, Reply};
    use tauri::{AppHandle, Manager as _};

    use super::{Asked, Question, Said};
    use crate::devices::Ends;
    use crate::error::{CommandError, CommandResult, ErrorKind};
    use crate::state::AppState;

    /// How often to look for the answer.
    const EVERY: Duration = Duration::from_millis(1200);
    /// A computer that is awake takes a question in a few seconds.
    const TAKEN: Duration = Duration::from_secs(25);
    /// With another computer to ask, it is not worth waiting that long.
    const NEXT: Duration = Duration::from_secs(12);
    const ANSWERED: Duration = Duration::from_secs(150);
    /// After nobody answered, how long the phone does by itself, if it can.
    const AWAY: Duration = Duration::from_secs(60);

    static APP: OnceLock<AppHandle> = OnceLock::new();
    /// Kept between a question and the next: what is in the folder is known already.
    static LINE: tokio::sync::Mutex<Option<(Ends, Line)>> = tokio::sync::Mutex::const_new(None);
    static ALONE: Mutex<Option<Instant>> = Mutex::new(None);
    /// The computer that answered last.
    static LAST: Mutex<Option<String>> = Mutex::new(None);

    pub fn start(app: &AppHandle) {
        let _ = APP.set(app.clone());
    }

    fn nobody(message: &str) -> CommandError {
        CommandError::new(ErrorKind::AiNoComputer, message)
    }

    /// Whether the user has a computer that answers.
    pub async fn helper() -> bool {
        !helpers().await.is_empty()
    }

    /// The computers that say they are ready, the likeliest first.
    async fn helpers() -> Vec<String> {
        let Some(state) = APP.get().map(|app| app.state::<AppState>()) else {
            return Vec::new();
        };
        let Ok(store) = state.store().cloned() else {
            return Vec::new();
        };
        let all = store.read(flymail_store::devices::helpers).await;
        let ready = all.unwrap_or_default().into_iter().filter(|(_, r)| *r);
        let seen = match state.devices.get() {
            Some(devices) => devices.overview().await.map(|o| o.peers),
            None => return Vec::new(),
        };
        let seen: Vec<String> = seen.into_iter().flatten().map(|p| p.id).collect();
        let last = LAST.lock().unwrap_or_else(PoisonError::into_inner).clone();
        super::in_order(ready.map(|(id, _)| id).collect(), &seen, last.as_deref())
    }

    /// Makes sure the line is there, and does something with it.
    async fn with<T>(
        f: impl AsyncFnOnce(&Ends, &mut Line) -> Result<T, flymail_mail::sync::SyncError>,
    ) -> CommandResult<T> {
        let app = APP.get().ok_or_else(|| nobody("not started"))?;
        let state = app.state::<AppState>();
        let devices = state.devices.get().ok_or_else(|| nobody("not started"))?;
        let now = devices
            .ends()
            .await?
            .ok_or_else(|| nobody("i dispositivi non sono collegati"))?;
        let mut held = LINE.lock().await;
        if held.as_ref().is_none_or(|(e, _)| !e.same(&now)) {
            let line = Line::new(now.key.clone(), now.email.clone());
            *held = Some((now, line));
        }
        let Some((ends, line)) = held.as_mut() else {
            return Err(nobody("no line"));
        };
        Ok(f(ends, line).await?)
    }

    pub async fn ask(question: &Question) -> CommandResult<String> {
        let recent = |at: Instant| at.elapsed() < AWAY;
        let alone = || ALONE.lock().unwrap_or_else(PoisonError::into_inner);
        if alone().is_some_and(recent) && super::super::nano::ready().await {
            return Err(nobody("il computer non ha risposto poco fa"));
        }
        let body = serde_json::to_vec(&Asked::new(question, super::super::choice()))
            .map_err(super::super::failed)?;
        let all = helpers().await;
        for (i, to) in all.iter().enumerate() {
            let patience = if i + 1 < all.len() { NEXT } else { TAKEN };
            if let Some(answer) = ask_one(to, &body, patience).await? {
                *alone() = None;
                *LAST.lock().unwrap_or_else(PoisonError::into_inner) = Some(to.clone());
                return match serde_json::from_slice(&answer).map_err(super::super::failed)? {
                    Said::Answer(text) => Ok(text),
                    Said::Problem(e) => Err(e),
                };
            }
        }
        if all.is_empty() {
            return Err(nobody("nessun computer è pronto a rispondere"));
        }
        *alone() = Some(Instant::now());
        Err(nobody("il computer non risponde"))
    }

    /// The answer of one computer; `None` if it does not take the question in time.
    async fn ask_one(to: &str, body: &[u8], patience: Duration) -> CommandResult<Option<Vec<u8>>> {
        let id = with(async |e, line| line.ask(&e.provider, to, body).await).await?;
        let started = Instant::now();
        let mut trouble = 0;
        loop {
            tokio::time::sleep(EVERY).await;
            let reply = match with(async |e, line| line.check(&e.provider, &id).await).await {
                Ok(reply) => reply,
                // The network of a phone comes and goes.
                Err(e) if trouble < 5 => {
                    trouble += 1;
                    tracing::info!(error = %e, "cannot look for the answer");
                    continue;
                }
                Err(e) => return Err(e),
            };
            match reply {
                Reply::Answer(body) => return Ok(Some(body)),
                Reply::Waiting if started.elapsed() > patience => {
                    let _ = with(async |e, line| line.withdraw(&e.provider, &id).await).await;
                    return Ok(None);
                }
                _ if started.elapsed() > ANSWERED => {
                    return Err(nobody("il computer non ha finito in tempo"));
                }
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::ErrorKind;

    #[test]
    fn asks_who_is_likely_to_be_there() {
        let ids = |all: &[&str]| all.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        let ready = ids(&["gone", "office", "home"]);
        let seen = ids(&["home", "tablet", "office"]);
        assert_eq!(
            in_order(ready.clone(), &seen, None),
            ids(&["home", "office"])
        );
        assert_eq!(
            in_order(ready.clone(), &seen, Some("office")),
            ids(&["office", "home"])
        );
        // The folder has not been read since the app started.
        assert_eq!(in_order(ready, &[], None).len(), 3);
    }

    #[test]
    fn a_question_arrives_as_it_left() {
        let ai = AiSettings {
            model: ClaudeModel::Opus,
            ..AiSettings::default()
        };
        let q = Question {
            rules: "Regole".into(),
            text: "Testo".into(),
            job: Job::Write,
        };
        let sent = serde_json::to_vec(&Asked::new(&q, ai)).unwrap();
        let back: Asked = serde_json::from_slice(&sent).unwrap();
        assert_eq!((back.rules, back.text, back.job), (q.rules, q.text, q.job));
        assert_eq!(back.model, ClaudeModel::Opus);
        let said = Said::Problem(CommandError::new(ErrorKind::AiBusy, "limite"));
        let sent = serde_json::to_vec(&said).unwrap();
        assert!(matches!(
            serde_json::from_slice(&sent).unwrap(),
            Said::Problem(e) if e.kind == ErrorKind::AiBusy
        ));
    }
}
