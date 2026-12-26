//! Gmail REST API client (`users/me`): profile, labels, messages, history, attachments.
//!
//! Every call carries a fresh access token from the account's [`TokenManager`]; a 401 renews it
//! once, rate limits and 5xx are retried with backoff (honouring `Retry-After`). Requests are
//! paced within Google's per-user quota (`quota.rs`).

use std::sync::Arc;
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::{URL_SAFE, URL_SAFE_NO_PAD};
use flymail_auth::google::{AuthError, TokenManager};
use reqwest::Method;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use url::Url;

use super::quota::{Quota, cost};
use crate::headers;

/// Parts of a message needed for lists, threads and attachment tiles, without any body data.
/// Nested five levels deep, which covers real-world multipart layouts.
const META_FIELDS: &str = "id,threadId,labelIds,snippet,historyId,internalDate,sizeEstimate,\
payload(partId,mimeType,filename,headers,body(size,attachmentId),\
parts(partId,mimeType,filename,headers,body(size,attachmentId),\
parts(partId,mimeType,filename,headers,body(size,attachmentId),\
parts(partId,mimeType,filename,headers,body(size,attachmentId),\
parts(partId,mimeType,filename,headers,body(size,attachmentId))))))";

const MAX_ATTEMPTS: u32 = 5;
/// Fields of a message without its body, for [`GmailClient::message_metadata`].
const LIGHT_FIELDS: &str =
    "id,threadId,labelIds,snippet,historyId,internalDate,sizeEstimate,payload(mimeType,headers)";

#[derive(Debug, thiserror::Error)]
pub enum GmailError {
    #[error(transparent)]
    Auth(#[from] AuthError),
    /// `history.list` with a start id Google no longer keeps: a full resync is needed.
    #[error("the history id is too old")]
    HistoryExpired,
    #[error("not found")]
    NotFound,
    /// Too many requests: the per-minute quota, or too many at the same time.
    #[error("Gmail asks to slow down: {0}")]
    RateLimited(String),
    /// The user did not let Flymail read this mailbox.
    #[error("missing permission")]
    MissingScope,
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
            Self::Network(_) | Self::RateLimited(_) | Self::Auth(AuthError::Network(_)) => true,
            Self::Api { status, .. } => *status >= 500,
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

/// A draft: its own id and the message that holds its current text.
#[derive(Debug, Clone, Deserialize)]
pub struct Draft {
    pub id: String,
    pub message: MessageRef,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct DraftList {
    drafts: Option<Vec<Draft>>,
    next_page_token: Option<String>,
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
    #[serde(default)]
    message: String,
    #[serde(default)]
    status: String,
    #[serde(default)]
    errors: Vec<ApiErrorDetail>,
}

#[derive(Debug, Deserialize)]
struct ApiErrorDetail {
    #[serde(default)]
    reason: String,
}

impl ApiErrorInner {
    fn is_missing_scope(&self) -> bool {
        self.errors
            .iter()
            .any(|e| e.reason == "insufficientPermissions")
            || self.message.contains("insufficient authentication scopes")
    }

    /// Gmail reports exceeded quotas as 429 or 403, with several reasons and wordings.
    fn is_rate_limit(&self, status: u16) -> bool {
        let message = self.message.to_lowercase();
        status == 429
            || (status == 403
                && (self.status == "RESOURCE_EXHAUSTED"
                    || self.errors.iter().any(|e| {
                        matches!(
                            e.reason.as_str(),
                            "rateLimitExceeded"
                                | "userRateLimitExceeded"
                                | "quotaExceeded"
                                | "dailyLimitExceeded"
                        )
                    })
                    || ["rate limit", "quota exceeded", "too many concurrent"]
                        .iter()
                        .any(|w| message.contains(w))))
    }
}

/// Decodes Gmail's base64url (with or without padding).
pub fn decode_base64url(data: &str) -> Result<Vec<u8>, GmailError> {
    let trimmed = data.trim();
    URL_SAFE_NO_PAD
        .decode(trimmed.trim_end_matches('='))
        .or_else(|_| URL_SAFE.decode(trimmed))
        .map_err(|e| GmailError::Decode(format!("base64: {e}")))
}

/// Body of a request.
#[derive(Clone)]
enum Payload {
    None,
    Json(serde_json::Value),
    /// `multipart/related` upload: content type and body.
    Upload(String, bytes::Bytes),
}

#[derive(Debug, Clone)]
pub struct GmailClient {
    http: reqwest::Client,
    base: Url,
    tokens: Arc<TokenManager>,
    quota: Quota,
    interactive: bool,
}

impl GmailClient {
    /// `base` is `https://gmail.googleapis.com/gmail/v1/users/me/` (tests use a mock server).
    #[must_use]
    pub fn new(http: reqwest::Client, base: Url, tokens: Arc<TokenManager>) -> Self {
        Self {
            http,
            base,
            tokens,
            quota: Quota::default(),
            interactive: false,
        }
    }

    #[must_use]
    pub fn default_base() -> Url {
        Url::parse("https://gmail.googleapis.com/gmail/v1/users/me/").expect("static URL")
    }

    /// The same client for something the user is waiting for: it goes ahead of background work.
    #[must_use]
    pub fn interactive(&self) -> Self {
        Self {
            interactive: true,
            ..self.clone()
        }
    }

    /// The account's tokens, shared with the IMAP connection.
    #[must_use]
    pub fn tokens(&self) -> &TokenManager {
        &self.tokens
    }

    fn url(&self, path: &str) -> Url {
        self.base
            .join(path)
            .expect("API paths are relative and valid")
    }

    async fn get<T: DeserializeOwned>(&self, url: Url, units: u32) -> Result<T, GmailError> {
        let body = self
            .request(Method::GET, url, Payload::None, units, true)
            .await?;
        decode(&body)
    }

    /// Runs a request, retrying what is worth retrying. With `repeatable = false`, a request
    /// that may have reached Google is never sent again.
    async fn request(
        &self,
        method: Method,
        url: Url,
        payload: Payload,
        units: u32,
        repeatable: bool,
    ) -> Result<bytes::Bytes, GmailError> {
        let mut attempt = 0;
        let mut renewed = false;
        loop {
            attempt += 1;
            let token = self.tokens.access_token().await?;
            self.quota.acquire(units, self.interactive).await;
            let mut request = self
                .http
                .request(method.clone(), url.clone())
                .bearer_auth(token.secret());
            request = match payload.clone() {
                Payload::None if method == Method::POST => request.header("Content-Length", "0"),
                Payload::None => request,
                Payload::Json(json) => request.json(&json),
                Payload::Upload(kind, body) => request
                    .header(reqwest::header::CONTENT_TYPE, kind)
                    .body(body),
            };
            // The connection may also drop while the answer is being read.
            let (status, retry_after, body) = match exchange(request).await {
                Ok(answer) => answer,
                Err(e) if attempt < MAX_ATTEMPTS && (repeatable || e.is_connect()) => {
                    tracing::debug!(error = %e.without_url(), attempt, "Gmail request failed, retrying");
                    tokio::time::sleep(backoff(attempt, None)).await;
                    continue;
                }
                Err(e) => return Err(e.into()),
            };
            if (200..300).contains(&status) {
                return Ok(body);
            }
            if status == 401 && !renewed {
                renewed = true;
                self.tokens.invalidate().await;
                continue;
            }
            let error = serde_json::from_slice::<ApiErrorBody>(&body)
                .ok()
                .map_or_else(
                    || ApiErrorInner {
                        message: String::new(),
                        status: String::new(),
                        errors: Vec::new(),
                    },
                    |b| b.error,
                );
            let limited = error.is_rate_limit(status);
            if limited {
                let wait = backoff(attempt + 1, retry_after);
                tracing::debug!(status, ?wait, "Gmail rate limit");
                self.quota.pause(wait).await;
            }
            if attempt < MAX_ATTEMPTS && (limited || (status >= 500 && repeatable)) {
                if !limited {
                    tokio::time::sleep(backoff(attempt, retry_after)).await;
                }
                continue;
            }
            return Err(match status {
                _ if limited => GmailError::RateLimited(error.message),
                404 => GmailError::NotFound,
                403 if error.is_missing_scope() => GmailError::MissingScope,
                _ => GmailError::Api {
                    status,
                    message: error.message,
                },
            });
        }
    }

    pub async fn profile(&self) -> Result<Profile, GmailError> {
        self.get(self.url("profile"), cost::PROFILE).await
    }

    pub async fn labels(&self) -> Result<Vec<Label>, GmailError> {
        let list: LabelList = self.get(self.url("labels"), cost::LABEL).await?;
        Ok(list.labels.unwrap_or_default())
    }

    /// One label with its counts (`labels.list` has no counts).
    pub async fn label(&self, id: &str) -> Result<Label, GmailError> {
        let mut url = self.url("labels/");
        url.path_segments_mut()
            .expect("base URL")
            .pop_if_empty()
            .push(id);
        self.get(url, cost::LABEL).await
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
            q.append_pair("maxResults", "500");
            if !query.is_empty() {
                q.append_pair("q", query);
            }
            if include_spam_trash {
                q.append_pair("includeSpamTrash", "true");
            }
            if let Some(token) = page_token {
                q.append_pair("pageToken", token);
            }
        }
        self.get(url, cost::LIST).await
    }

    fn message_url(&self, id: &str) -> Url {
        let mut url = self.url("messages/");
        url.path_segments_mut()
            .expect("base URL")
            .pop_if_empty()
            .push(id);
        url
    }

    /// Ids of all the messages with a label.
    pub async fn labeled(&self, label: &str) -> Result<Vec<String>, GmailError> {
        let mut ids = Vec::new();
        let mut page: Option<String> = None;
        loop {
            let mut url = self.url("messages");
            {
                let mut q = url.query_pairs_mut();
                q.append_pair("maxResults", "500")
                    .append_pair("labelIds", label);
                if let Some(token) = &page {
                    q.append_pair("pageToken", token);
                }
            }
            let list: MessageList = self.get(url, cost::LIST).await?;
            ids.extend(list.messages.unwrap_or_default().into_iter().map(|m| m.id));
            page = list.next_page_token;
            if page.is_none() {
                return Ok(ids);
            }
        }
    }

    /// One header of a message.
    pub async fn message_header(&self, id: &str, name: &str) -> Result<Option<String>, GmailError> {
        let mut url = self.message_url(id);
        url.query_pairs_mut()
            .append_pair("format", "metadata")
            .append_pair("fields", "id,payload/headers")
            .append_pair("metadataHeaders", name);
        let message: Message = self.get(url, cost::GET).await?;
        Ok(message
            .payload
            .and_then(|p| p.header(name).map(str::to_owned)))
    }

    /// The message as it is, headers included.
    pub async fn message_raw(&self, id: &str) -> Result<Vec<u8>, GmailError> {
        #[derive(Deserialize)]
        struct Raw {
            raw: String,
        }
        let mut url = self.message_url(id);
        url.query_pairs_mut()
            .append_pair("format", "raw")
            .append_pair("fields", "raw");
        let message: Raw = self.get(url, cost::GET_FULL).await?;
        decode_base64url(&message.raw)
    }

    /// Puts a message in the mailbox, already read, with one label only. Nobody receives it.
    pub async fn insert(&self, mime: &[u8], label: &str) -> Result<(), GmailError> {
        self.request(
            Method::POST,
            self.upload_url("messages"),
            multipart(&serde_json::json!({ "labelIds": [label] }), mime),
            cost::INSERT,
            false,
        )
        .await?;
        Ok(())
    }

    /// Creates a label that Gmail does not show. Returns its id.
    pub async fn create_hidden_label(&self, name: &str) -> Result<String, GmailError> {
        let json = serde_json::json!({
            "name": name, "labelListVisibility": "labelHide", "messageListVisibility": "hide"
        });
        let body = self
            .request(
                Method::POST,
                self.url("labels"),
                Payload::Json(json),
                cost::LABEL_WRITE,
                false,
            )
            .await?;
        Ok(decode::<Label>(&body)?.id)
    }

    /// Headers and labels, plus the part structure (filenames, sizes, attachment ids) of the
    /// messages that can have attachments: asking for it costs three times as much.
    pub async fn message_metadata(&self, id: &str) -> Result<Message, GmailError> {
        let mut url = self.message_url(id);
        {
            let mut q = url.query_pairs_mut();
            q.append_pair("format", "metadata")
                .append_pair("fields", LIGHT_FIELDS);
            for name in headers::WANTED {
                q.append_pair("metadataHeaders", name);
            }
        }
        let light: Message = self.get(url, cost::GET).await?;
        let mime = light.payload.as_ref().map(Part::mime).unwrap_or_default();
        // Without a type, look: better a request too many than a lost attachment.
        if mime.starts_with("text/") || mime == "multipart/alternative" {
            return Ok(light);
        }
        let mut url = self.message_url(id);
        url.query_pairs_mut()
            .append_pair("format", "full")
            .append_pair("fields", META_FIELDS);
        self.get(url, cost::GET_FULL).await
    }

    /// Only the labels.
    pub async fn message_labels(&self, id: &str) -> Result<Message, GmailError> {
        let mut url = self.message_url(id);
        url.query_pairs_mut()
            .append_pair("format", "minimal")
            .append_pair("fields", "id,threadId,labelIds");
        self.get(url, cost::GET).await
    }

    /// The whole message with the data of its text parts (attachments stay by reference).
    pub async fn message_full(&self, id: &str) -> Result<Message, GmailError> {
        let mut url = self.message_url(id);
        url.query_pairs_mut().append_pair("format", "full");
        self.get(url, cost::GET_FULL).await
    }

    pub async fn attachment(&self, message: &str, attachment: &str) -> Result<Vec<u8>, GmailError> {
        let mut url = self.message_url(message);
        url.path_segments_mut()
            .expect("base URL")
            .push("attachments")
            .push(attachment);
        let data: AttachmentData = self.get(url, cost::ATTACHMENT).await?;
        decode_base64url(&data.data)
    }

    /// Adds and removes labels on up to 1000 messages.
    pub async fn batch_modify(
        &self,
        ids: &[&str],
        add: &[String],
        remove: &[String],
    ) -> Result<(), GmailError> {
        let json = serde_json::json!({
            "ids": ids, "addLabelIds": add, "removeLabelIds": remove
        });
        self.request(
            Method::POST,
            self.url("messages/batchModify"),
            Payload::Json(json),
            cost::BATCH_MODIFY,
            true,
        )
        .await?;
        Ok(())
    }

    /// Adds and removes labels on one message.
    pub async fn modify(
        &self,
        id: &str,
        add: &[String],
        remove: &[String],
    ) -> Result<(), GmailError> {
        let mut url = self.message_url(id);
        url.path_segments_mut().expect("base URL").push("modify");
        let json = serde_json::json!({ "addLabelIds": add, "removeLabelIds": remove });
        self.request(
            Method::POST,
            url,
            Payload::Json(json),
            cost::LABEL_WRITE,
            true,
        )
        .await?;
        Ok(())
    }

    fn upload_url(&self, path: &str) -> Url {
        let mut url = self.url(path);
        let full = format!("/upload{}", url.path());
        url.set_path(&full);
        url.query_pairs_mut().append_pair("uploadType", "multipart");
        url
    }

    /// Sends a message, in the given conversation. The answer may be lost after the message
    /// has left: network errors here do not mean it was not sent.
    pub async fn send(&self, mime: &[u8], thread: Option<&str>) -> Result<(), GmailError> {
        let meta = thread.map_or_else(
            || serde_json::json!({}),
            |t| serde_json::json!({ "threadId": t }),
        );
        self.request(
            Method::POST,
            self.upload_url("messages/send"),
            multipart(&meta, mime),
            cost::SEND,
            false,
        )
        .await?;
        Ok(())
    }

    /// Creates a draft, or replaces the content of `existing`.
    pub async fn save_draft(
        &self,
        existing: Option<&str>,
        mime: &[u8],
        thread: Option<&str>,
    ) -> Result<Draft, GmailError> {
        let message = thread.map_or_else(
            || serde_json::json!({}),
            |t| serde_json::json!({ "threadId": t }),
        );
        let meta = serde_json::json!({ "message": message });
        let (method, path, repeatable) = match existing {
            Some(id) => (Method::PUT, format!("drafts/{id}"), true),
            None => (Method::POST, "drafts".to_owned(), false),
        };
        let body = self
            .request(
                method,
                self.upload_url(&path),
                multipart(&meta, mime),
                cost::DRAFT,
                repeatable,
            )
            .await?;
        decode(&body)
    }

    pub async fn delete_draft(&self, id: &str) -> Result<(), GmailError> {
        self.request(
            Method::DELETE,
            self.url(&format!("drafts/{id}")),
            Payload::None,
            cost::DRAFT,
            true,
        )
        .await?;
        Ok(())
    }

    /// Deletes a message for good.
    pub async fn delete_message(&self, id: &str) -> Result<(), GmailError> {
        self.request(
            Method::DELETE,
            self.url(&format!("messages/{id}")),
            Payload::None,
            cost::DRAFT,
            true,
        )
        .await?;
        Ok(())
    }

    /// The current message of a draft.
    pub async fn draft(&self, id: &str) -> Result<Draft, GmailError> {
        let mut url = self.url(&format!("drafts/{id}"));
        url.query_pairs_mut().append_pair("format", "minimal");
        self.get(url, cost::GET).await
    }

    /// The draft whose current message is `message`.
    pub async fn find_draft(&self, message: &str) -> Result<Option<Draft>, GmailError> {
        let mut page: Option<String> = None;
        loop {
            let mut url = self.url("drafts");
            {
                let mut q = url.query_pairs_mut();
                q.append_pair("maxResults", "500");
                if let Some(token) = &page {
                    q.append_pair("pageToken", token);
                }
            }
            let list: DraftList = self.get(url, cost::LIST).await?;
            let found = list
                .drafts
                .into_iter()
                .flatten()
                .find(|d| d.message.id == message);
            if found.is_some() || list.next_page_token.is_none() {
                return Ok(found);
            }
            page = list.next_page_token;
        }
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
        match self.get(url, cost::HISTORY).await {
            Err(GmailError::NotFound) => Err(GmailError::HistoryExpired),
            other => other,
        }
    }
}

/// A `multipart/related` upload: the JSON resource, then the message.
fn multipart(meta: &serde_json::Value, mime: &[u8]) -> Payload {
    let boundary = format!("flymail-{}", crate::compose::random_id());
    let mut body = format!(
        "--{boundary}\r\nContent-Type: application/json; charset=UTF-8\r\n\r\n{meta}\r\n\
         --{boundary}\r\nContent-Type: message/rfc822\r\n\r\n"
    )
    .into_bytes();
    body.extend_from_slice(mime);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    Payload::Upload(
        format!("multipart/related; boundary={boundary}"),
        body.into(),
    )
}

type Answer = (u16, Option<Duration>, bytes::Bytes);

async fn exchange(request: reqwest::RequestBuilder) -> Result<Answer, reqwest::Error> {
    let response = request.send().await?;
    let status = response.status().as_u16();
    let retry_after = response
        .headers()
        .get(reqwest::header::RETRY_AFTER)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<u64>().ok())
        .map(Duration::from_secs);
    Ok((status, retry_after, response.bytes().await?))
}

fn decode<T: DeserializeOwned>(body: &[u8]) -> Result<T, GmailError> {
    serde_json::from_slice(body).map_err(|e| GmailError::Decode(e.to_string()))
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
