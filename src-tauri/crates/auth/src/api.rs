//! A small JSON client for Google's Calendar and People APIs: signs every request with a fresh
//! token, retries what is worth retrying, and tells the errors that matter apart.

use std::sync::Arc;
use std::time::Duration;

use reqwest::{Method, StatusCode};
use serde::de::DeserializeOwned;
use serde_json::Value;
use url::Url;

use crate::google::{AuthError, Endpoints, TokenManager};

const MAX_ATTEMPTS: u32 = 4;

#[derive(Debug, thiserror::Error)]
pub enum ApiError {
    #[error(transparent)]
    Auth(#[from] AuthError),
    #[error("not found")]
    NotFound,
    /// The sync token is too old: start again.
    #[error("the sync token expired")]
    Expired,
    /// Something with this id is already there.
    #[error("already exists")]
    Exists,
    /// The object changed on the server meanwhile.
    #[error("changed on the server")]
    Changed,
    #[error("Google asks to slow down")]
    RateLimited,
    /// The API is not turned on in the user's Google Cloud project.
    #[error("the API is not enabled in the Google Cloud project")]
    Disabled,
    /// The user did not give this permission.
    #[error("missing permission")]
    MissingScope,
    #[error("Google API {status}: {message}")]
    Refused { status: u16, message: String },
    #[error("network error: {0}")]
    Network(String),
    #[error("unexpected answer: {0}")]
    Decode(String),
}

impl ApiError {
    #[must_use]
    pub fn is_transient(&self) -> bool {
        match self {
            Self::Network(_) | Self::RateLimited | Self::Auth(AuthError::Network(_)) => true,
            Self::Refused { status, .. } => *status >= 500,
            _ => false,
        }
    }
}

#[derive(Debug, Clone)]
pub struct GoogleApi {
    http: reqwest::Client,
    tokens: Arc<TokenManager>,
}

impl GoogleApi {
    #[must_use]
    pub fn new(http: reqwest::Client, tokens: Arc<TokenManager>) -> Self {
        Self { http, tokens }
    }

    pub async fn get<T: DeserializeOwned>(&self, url: Url) -> Result<T, ApiError> {
        self.send(Method::GET, url, None).await
    }

    /// Sends a request with an optional JSON body. An empty answer reads as `null`.
    pub async fn send<T: DeserializeOwned>(
        &self,
        method: Method,
        url: Url,
        body: Option<&Value>,
    ) -> Result<T, ApiError> {
        self.attempt(method, url, body, MAX_ATTEMPTS).await
    }

    /// Like `send`, but if no answer comes the request is not repeated: it may have arrived.
    pub async fn send_once<T: DeserializeOwned>(
        &self,
        method: Method,
        url: Url,
        body: Option<&Value>,
    ) -> Result<T, ApiError> {
        self.attempt(method, url, body, 1).await
    }

    async fn attempt<T: DeserializeOwned>(
        &self,
        method: Method,
        url: Url,
        body: Option<&Value>,
        attempts: u32,
    ) -> Result<T, ApiError> {
        let mut renewed = false;
        let mut attempt = 0;
        loop {
            attempt += 1;
            let token = self.tokens.access_token().await?;
            let mut request = self
                .http
                .request(method.clone(), url.clone())
                .bearer_auth(token.secret());
            if let Some(json) = body {
                request = request.json(json);
            }
            let answer = async {
                let r = request.send().await?;
                let status = r.status();
                Ok::<_, reqwest::Error>((status, r.text().await?))
            }
            .await;
            let error = match answer {
                Ok((status, text)) if status.is_success() => {
                    let text = if text.trim().is_empty() {
                        "null"
                    } else {
                        &text
                    };
                    return serde_json::from_str(text).map_err(|e| ApiError::Decode(e.to_string()));
                }
                Ok((StatusCode::UNAUTHORIZED, _)) if !renewed => {
                    renewed = true;
                    self.tokens.invalidate().await;
                    continue;
                }
                Ok((status, text)) => classify(status.as_u16(), &text),
                // New events carry their own id, so sending one twice makes one event.
                Err(e) => ApiError::Network(e.without_url().to_string()),
            };
            if !error.is_transient() || attempt >= attempts {
                return Err(error);
            }
            tracing::debug!(error = %error, attempt, "Google request failed, retrying");
            tokio::time::sleep(Duration::from_millis(400 * 3u64.pow(attempt - 1))).await;
        }
    }

    /// The address of the picture of the account's own Google profile.
    pub async fn profile_picture(&self, endpoints: &Endpoints) -> Result<Option<String>, ApiError> {
        let info: Value = self.get(endpoints.userinfo.clone()).await?;
        Ok(info["picture"].as_str().map(str::to_owned))
    }
}

fn classify(status: u16, body: &str) -> ApiError {
    let json: Value = serde_json::from_str(body).unwrap_or_default();
    let error = &json["error"];
    let message = error["message"].as_str().unwrap_or_default().to_owned();
    let list = |key: &str| error[key].as_array().cloned().unwrap_or_default();
    let reasons: Vec<String> = list("errors")
        .iter()
        .chain(list("details").iter())
        .filter_map(|e| e["reason"].as_str().map(str::to_owned))
        .collect();
    let has = |names: &[&str]| reasons.iter().any(|r| names.contains(&r.as_str()));
    match status {
        404 => ApiError::NotFound,
        409 => ApiError::Exists,
        // Calendar says 410 both for old tokens and for events already deleted.
        410 if has(&["deleted"]) => ApiError::NotFound,
        410 => ApiError::Expired,
        400 if has(&["EXPIRED_SYNC_TOKEN"]) || message.contains("Sync token is expired") => {
            ApiError::Expired
        }
        412 => ApiError::Changed,
        // People reports a stale etag as a failed precondition with a 400.
        400 if error["status"] == "FAILED_PRECONDITION" => ApiError::Changed,
        429 => ApiError::RateLimited,
        403 if has(&[
            "rateLimitExceeded",
            "userRateLimitExceeded",
            "RATE_LIMIT_EXCEEDED",
        ]) =>
        {
            ApiError::RateLimited
        }
        403 if has(&["accessNotConfigured", "SERVICE_DISABLED"]) => ApiError::Disabled,
        403 if has(&["insufficientPermissions", "ACCESS_TOKEN_SCOPE_INSUFFICIENT"]) => {
            ApiError::MissingScope
        }
        _ => ApiError::Refused { status, message },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn errors_are_told_apart() {
        let of = |status, reason: &str| {
            classify(
                status,
                &format!(r#"{{"error":{{"message":"m","errors":[{{"reason":"{reason}"}}]}}}}"#),
            )
        };
        assert!(matches!(of(403, "accessNotConfigured"), ApiError::Disabled));
        assert!(matches!(
            of(403, "insufficientPermissions"),
            ApiError::MissingScope
        ));
        assert!(matches!(
            of(403, "rateLimitExceeded"),
            ApiError::RateLimited
        ));
        assert!(matches!(of(410, "fullSyncRequired"), ApiError::Expired));
        assert!(matches!(of(410, "deleted"), ApiError::NotFound));
        assert!(matches!(
            classify(
                403,
                r#"{"error":{"details":[{"reason":"SERVICE_DISABLED"}]}}"#
            ),
            ApiError::Disabled
        ));
        assert!(classify(503, "<html>").is_transient());
        assert!(!of(403, "forbidden").is_transient());
    }
}
