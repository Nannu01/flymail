//! Gemini Nano, the model inside the phone (`Ai.kt`).

use serde_json::json;

use super::{AiStatus, Job, PhoneModel, Question, failed};
use crate::error::{CommandError, CommandResult, ErrorKind};

/// Tokens the answer may take.
const SHORT: u32 = 400;
const LONG: u32 = 1000;

/// Kotlin answers when it has done: never on a thread others wait for.
async fn call<T: serde::de::DeserializeOwned + Send + 'static>(
    name: &'static str,
    input: serde_json::Value,
) -> CommandResult<T> {
    tauri::async_runtime::spawn_blocking(move || flymail_android::call(name, &input))
        .await
        .map_err(failed)?
        .map_err(|e| {
            let kind = if e.0.contains("ai:busy") {
                ErrorKind::AiBusy
            } else {
                ErrorKind::AiFailed
            };
            tracing::warn!(error = %e, "Gemini Nano gave no answer");
            CommandError::new(kind, e.0)
        })
}

pub async fn status() -> CommandResult<AiStatus> {
    call("ai.status", json!({ "model": super::choice().nano })).await
}

/// The ones this phone has, or can download.
pub async fn models() -> CommandResult<Vec<PhoneModel>> {
    call("ai.models", json!({})).await
}

/// Who answers now, as the system calls it.
pub async fn name() -> Option<String> {
    let id = super::choice().nano;
    let all = models().await.ok()?;
    all.into_iter().find(|m| m.id == id).and_then(|m| m.name)
}

pub async fn prepare() -> CommandResult<()> {
    call("ai.prepare", json!({ "model": super::choice().nano })).await
}

pub async fn ask(question: Question) -> CommandResult<String> {
    let most = if question.job == Job::Quick {
        SHORT
    } else {
        LONG
    };
    call(
        "ai.ask",
        json!({
            "rules": question.rules, "text": question.text, "most": most,
            "model": super::choice().nano,
        }),
    )
    .await
}

pub async fn ready() -> bool {
    status()
        .await
        .is_ok_and(|s| s.state == super::AiState::Ready)
}
