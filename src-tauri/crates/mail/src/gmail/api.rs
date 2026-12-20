//! Gmail REST API client (`users/me`): profile, labels, messages, history, attachments.
//!
//! Every call carries a fresh access token from the account's [`TokenManager`]; a 401 renews it
//! once, 429 and 5xx are retried with backoff (honouring `Retry-After`).

use std::sync::Arc;
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::{URL_SAFE, URL_SAFE_NO_PAD};
use flymail_auth::google::{AuthError, TokenManager};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use url::Url;

/// Parts of a message needed for lists, threads and attachment tiles, without any body data.
/// Nested five levels deep, which covers real-world multipart layouts.
const META_FIELDS: &str = "id,threadId,labelIds,snippet,historyId,internalDate,sizeEstimate,\
payload(partId,mimeType,filename,headers,body(size,attachmentId),\
parts(partId,mimeType,filename,headers,body(size,attachmentId),\
parts(partId,mimeType,filename,headers,body(size,attachmentId),\
parts(partId,mimeType,filename,headers,body(size,attachmentId),\
parts(partId,mimeType,filename,headers,body(size,attachmentId))))))";

const MAX_ATTEMPTS: u32 = 5;

#[derive(Debug, thiserror::Error)]
pub enum GmailError {
    #[error(transparent)]
    Auth(#[from] AuthError),
    /// `history.list` with a start id Google no longer keeps: a full resync is needed.
    #[error("the history id is too old")]
    HistoryExpired,
    #[error("not found")]
    NotFound,
    #[error("Gmail API {status}: {message}")]
    Api { status: u16, message: String },
    #[error("network error: {0}")]
    Network(String),
    #[error("unexpected answer: {0}")]
    Decode(String),
}

impl GmailError {
    /// Worth retrying later (network, quota, server errors) rather than a permanent failure.
    #[must_use]
    pub fn is_transient(&self) -> bool {
        match self {
            Self::Network(_) | Self::Auth(AuthError::Network(_)) => true,
            Self::Api { status, .. } => *status == 429 || *status >= 500,
            _ => false,
        }
    }
}

impl From<reqwest::Error> for GmailError {
    fn from(e: reqwest::Error) -> Self {
        Self::Network(e.without_url().to_string())
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Profile {
    pub email_address: String,
    pub messages_total: Option<i64>,
    pub threads_total: Option<i64>,
    pub history_id: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LabelColor {
    pub background_color: Option<String>,
    pub text_color: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Label {
    pub id: String,
    pub name: String,
    #[serde(rename = "type")]
    pub kind: Option<String>,
    pub label_list_visibility: Option<String>,
    pub threads_total: Option<i64>,
    pub threads_unread: Option<i64>,
    pub color: Option<LabelColor>,
}

#[derive(Debug, Deserialize)]
struct LabelList {
    labels: Option<Vec<Label>>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MessageRef {
    pub id: String,
    pub thread_id: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MessageList {
    pub messages: Option<Vec<MessageRef>>,
    pub next_page_token: Option<String>,
    pub result_size_estimate: Option<i64>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Header {
    pub name: String,
    pub value: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Body {
    pub attachment_id: Option<String>,
    pub size: Option<i64>,
    /// base64url; present only in `format=full` responses for small parts.
    pub data: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Part {
    pub part_id: Option<String>,
    pub mime_type: Option<String>,
    pub filename: Option<String>,
    pub headers: Option<Vec<Header>>,
    pub body: Option<Body>,
    pub parts: Option<Vec<Part>>,
}

impl Part {
    /// This part and all nested ones, depth first.
    pub fn walk(&self) -> Vec<&Part> {
        let mut out = vec![self];
        for p in self.parts.iter().flatten() {
            out.extend(p.walk());
        }
        out
    }

    #[must_use]
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .flatten()
            .find(|h| h.name.eq_ignore_ascii_case(name))
            .map(|h| h.value.as_str())
    }

    #[must_use]
    pub fn mime(&self) -> String {
        self.mime_type.as_deref().unwrap_or_default().to_lowercase()
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Message {
    pub id: String,
    pub thread_id: Option<String>,
    pub label_ids: Option<Vec<String>>,
    pub snippet: Option<String>,
    pub history_id: Option<String>,
    pub internal_date: Option<String>,
    pub size_estimate: Option<i64>,
    pub payload: Option<Part>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryMessage {
    pub message: Message,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryLabelChange {
    pub message: Message,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryRecord {
    pub messages_added: Option<Vec<HistoryMessage>>,
    pub messages_deleted: Option<Vec<HistoryMessage>>,
    pub labels_added: Option<Vec<HistoryLabelChange>>,
    pub labels_removed: Option<Vec<HistoryLabelChange>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryPage {
    pub history: Option<Vec<HistoryRecord>>,
    pub next_page_token: Option<String>,
    pub history_id: String,
}

#[derive(Debug, Deserialize)]
struct AttachmentData {
    data: String,
}

#[derive(Debug, Deserialize)]
struct ApiErrorBody {
    error: ApiErrorInner,
}

#[derive(Debug, Deserialize)]
struct ApiErrorInner {
    message: String,
}

/// Decodes Gmail's base64url (with or without padding).
pub fn decode_base64url(data: &str) -> Result<Vec<u8>, GmailError> {
    let trimmed = data.trim();
    URL_SAFE_NO_PAD
        .decode(trimmed.trim_end_matches('='))
        .or_else(|_| URL_SAFE.decode(trimmed))
        .map_err(|e| GmailError::Decode(format!("base64: {e}")))
}

#[derive(Debug, Clone)]
pub struct GmailClient {
    http: reqwest::Client,
    base: Url,
    tokens: Arc<TokenManager>,
}

impl GmailClient {
    /// `base` is `https://gmail.googleapis.com/gmail/v1/users/me/` (tests use a mock server).
    #[must_use]
    pub fn new(http: reqwest::Client, base: Url, tokens: Arc<TokenManager>) -> Self {
        Self { http, base, tokens }
    }

    #[must_use]
    pub fn default_base() -> Url {
        Url::parse("https://gmail.googleapis.com/gmail/v1/users/me/").expect("static URL")
    }

    fn url(&self, path: &str) -> Url {
        self.base
            .join(path)
            .expect("API paths are relative and valid")
    }

    async fn get<T: DeserializeOwned>(&self, url: Url) -> Result<T, GmailError> {
        let mut attempt = 0;
        let mut renewed = false;
        loop {
            attempt += 1;
            let token = self.tokens.access_token().await?;
            let response = self
                .http
                .get(url.clone())
                .bearer_auth(token.secret())
                .send()
                .await;
            let response = match response {
                Ok(r) => r,
                Err(e) if attempt < MAX_ATTEMPTS => {
                    tracing::debug!(error = %e.without_url(), attempt, "Gmail request failed, retrying");
                    tokio::time::sleep(backoff(attempt, None)).await;
                    continue;
                }
                Err(e) => return Err(e.into()),
            };
            let status = response.status().as_u16();
            if response.status().is_success() {
                return response
                    .json()
                    .await
                    .map_err(|e| GmailError::Decode(e.without_url().to_string()));
            }
            if status == 401 && !renewed {
                renewed = true;
                self.tokens.invalidate().await;
                continue;
            }
            let retry_after = response
                .headers()
                .get(reqwest::header::RETRY_AFTER)
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.parse::<u64>().ok())
                .map(Duration::from_secs);
            let message = response
                .json::<ApiErrorBody>()
                .await
                .map(|b| b.error.message)
                .unwrap_or_default();
            // Gmail reports per-user rate limits as 403 "rateLimitExceeded" too.
            let rate_limited =
                status == 429 || (status == 403 && message.to_lowercase().contains("rate limit"));
            if (rate_limited || status >= 500) && attempt < MAX_ATTEMPTS {
                tokio::time::sleep(backoff(attempt, retry_after)).await;
                continue;
            }
            return Err(match status {
                404 => GmailError::NotFound,
                _ => GmailError::Api { status, message },
            });
        }
    }

    pub async fn profile(&self) -> Result<Profile, GmailError> {
        self.get(self.url("profile")).await
    }

    pub async fn labels(&self) -> Result<Vec<Label>, GmailError> {
        let list: LabelList = self.get(self.url("labels")).await?;
        Ok(list.labels.unwrap_or_default())
    }

    /// One label with its counts (`labels.list` has no counts).
    pub async fn label(&self, id: &str) -> Result<Label, GmailError> {
        let mut url = self.url("labels/");
        url.path_segments_mut()
            .expect("base URL")
            .pop_if_empty()
            .push(id);
        self.get(url).await
    }

    /// One page of message ids matching a Gmail search query, newest first.
    pub async fn list_messages(
        &self,
        query: &str,
        page_token: Option<&str>,
        include_spam_trash: bool,
    ) -> Result<MessageList, GmailError> {
        let mut url = self.url("messages");
        {
            let mut q = url.query_pairs_mut();
            q.append_pair("q", query).append_pair("maxResults", "500");
            if include_spam_trash {
                q.append_pair("includeSpamTrash", "true");
            }
            if let Some(token) = page_token {
                q.append_pair("pageToken", token);
            }
        }
        self.get(url).await
    }

    fn message_url(&self, id: &str) -> Url {
        let mut url = self.url("messages/");
        url.path_segments_mut()
            .expect("base URL")
            .pop_if_empty()
            .push(id);
        url
    }

    /// Headers, labels and the part structure (filenames, sizes, attachment ids), no bodies.
    pub async fn message_metadata(&self, id: &str) -> Result<Message, GmailError> {
        let mut url = self.message_url(id);
        url.query_pairs_mut()
            .append_pair("format", "full")
            .append_pair("fields", META_FIELDS);
        self.get(url).await
    }

    /// The whole message with the data of its text parts (attachments stay by reference).
    pub async fn message_full(&self, id: &str) -> Result<Message, GmailError> {
        let mut url = self.message_url(id);
        url.query_pairs_mut().append_pair("format", "full");
        self.get(url).await
    }

    pub async fn attachment(&self, message: &str, attachment: &str) -> Result<Vec<u8>, GmailError> {
        let mut url = self.message_url(message);
        url.path_segments_mut()
            .expect("base URL")
            .push("attachments")
            .push(attachment);
        let data: AttachmentData = self.get(url).await?;
        decode_base64url(&data.data)
    }

    /// Changes since `start` (all types). A 404 means the id is too old.
    pub async fn history(
        &self,
        start: &str,
        page_token: Option<&str>,
    ) -> Result<HistoryPage, GmailError> {
        let mut url = self.url("history");
        {
            let mut q = url.query_pairs_mut();
            q.append_pair("startHistoryId", start)
                .append_pair("maxResults", "500");
            for t in [
                "messageAdded",
                "messageDeleted",
                "labelAdded",
                "labelRemoved",
            ] {
                q.append_pair("historyTypes", t);
            }
            if let Some(token) = page_token {
                q.append_pair("pageToken", token);
            }
        }
        match self.get(url).await {
            Err(GmailError::NotFound) => Err(GmailError::HistoryExpired),
            other => other,
        }
    }
}

/// Exponential backoff with a little jitter: 1 s, 2 s, 4 s, 8 s (or what the server asked).
fn backoff(attempt: u32, retry_after: Option<Duration>) -> Duration {
    if let Some(wait) = retry_after {
        return wait.min(Duration::from_secs(60));
    }
    let base = Duration::from_millis(500) * 2u32.pow(attempt.min(6));
    let jitter = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| u64::from(d.subsec_millis()) % 250);
    base + Duration::from_millis(jitter)
}
