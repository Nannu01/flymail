//! Google OAuth2 for installed apps: Authorization Code + PKCE (S256) with a loopback redirect,
//! refresh, and the access-token cache (`docs/ARCHITECTURE.md` §4.2, `docs/SETUP_GOOGLE.md`).
//!
//! The client ID and secret come from the user's own Google Cloud project. Google treats the
//! secret of a desktop client as non-confidential; the flow's security comes from PKCE, the
//! `state` check and the redirect to `127.0.0.1`. Tokens never reach logs or the frontend.

use std::fmt;
use std::time::{Duration, Instant};

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD as B64URL;
use flymail_core::mail::Services;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::Mutex;
use url::Url;
use zeroize::Zeroizing;

/// Full mail access, including permanent deletion (phase 3 and MCP).
pub const SCOPE_MAIL: &str = "https://mail.google.com/";
pub const SCOPE_CALENDAR: &str = "https://www.googleapis.com/auth/calendar";
pub const SCOPE_CONTACTS: &str = "https://www.googleapis.com/auth/contacts";
pub const SCOPE_OTHER_CONTACTS: &str = "https://www.googleapis.com/auth/contacts.other.readonly";
pub const SCOPE_EMAIL: &str = "https://www.googleapis.com/auth/userinfo.email";
pub const SCOPE_PROFILE: &str = "https://www.googleapis.com/auth/userinfo.profile";

/// What to ask for, given what the user wants of the account: `(everything, what is necessary)`.
#[must_use]
pub fn scopes_for(wanted: Services) -> (Vec<&'static str>, Vec<&'static str>) {
    let mut all = vec!["openid", SCOPE_EMAIL, SCOPE_PROFILE];
    let mut necessary = Vec::new();
    if wanted.mail {
        all.push(SCOPE_MAIL);
        necessary.push(SCOPE_MAIL);
    }
    if wanted.calendar {
        all.push(SCOPE_CALENDAR);
    }
    if wanted.contacts {
        all.extend([SCOPE_CONTACTS, SCOPE_OTHER_CONTACTS]);
    }
    // With the mail, a missing calendar is only a warning; on its own it is the account.
    if !wanted.mail {
        if wanted.calendar {
            necessary.push(SCOPE_CALENDAR);
        }
        if wanted.contacts {
            necessary.push(SCOPE_CONTACTS);
        }
    }
    (all, necessary)
}

/// How long the user has to finish the consent screen in the browser.
pub const CONSENT_TIMEOUT: Duration = Duration::from_secs(10 * 60);

/// An access token is renewed this long before it expires.
const REFRESH_MARGIN: Duration = Duration::from_secs(120);

#[derive(Debug, thiserror::Error)]
pub enum AuthError {
    /// The user closed the consent screen or refused (`error=access_denied`).
    #[error("access was not granted ({0})")]
    Denied(String),
    #[error("the browser did not come back in time")]
    Timeout,
    /// A callback with a different `state`: not the request we started.
    #[error("the answer from the browser does not match the request")]
    StateMismatch,
    /// Google no longer accepts the refresh token: the account must be connected again.
    #[error("Google revoked the access (invalid_grant)")]
    InvalidGrant,
    /// Wrong client ID or secret.
    #[error("Google rejected the client ID or secret")]
    InvalidClient,
    /// The consent screen allowed fewer scopes than Flymail needs.
    #[error("missing permissions: {}", .0.join(", "))]
    MissingScopes(Vec<String>),
    #[error("network error: {0}")]
    Network(String),
    #[error("unexpected answer from Google: {0}")]
    Protocol(String),
}

impl From<reqwest::Error> for AuthError {
    fn from(e: reqwest::Error) -> Self {
        // `without_url`: query strings may carry codes.
        Self::Network(e.without_url().to_string())
    }
}

/// The OAuth client of the user's Google Cloud project. Kept in the keychain.
#[derive(Clone, Serialize, Deserialize)]
pub struct ClientCredentials {
    pub client_id: String,
    pub client_secret: String,
}

impl ClientCredentials {
    /// Checks the shape of what the user pasted; Google itself checks the rest.
    pub fn parse(client_id: &str, client_secret: &str) -> Result<Self, &'static str> {
        let client_id = client_id.trim();
        let client_secret = client_secret.trim();
        if !client_id.ends_with(".apps.googleusercontent.com")
            || client_id.chars().any(char::is_whitespace)
        {
            return Err("client_id");
        }
        if client_secret.len() < 10 || client_secret.chars().any(char::is_whitespace) {
            return Err("client_secret");
        }
        Ok(Self {
            client_id: client_id.to_owned(),
            client_secret: client_secret.to_owned(),
        })
    }
}

impl fmt::Debug for ClientCredentials {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ClientCredentials")
            .field("client_id", &self.client_id)
            .field("client_secret", &"<redacted>")
            .finish()
    }
}

impl Drop for ClientCredentials {
    fn drop(&mut self) {
        zeroize::Zeroize::zeroize(&mut self.client_secret);
    }
}

/// Google's endpoints; tests point them at a mock server.
#[derive(Debug, Clone)]
pub struct Endpoints {
    pub authorize: Url,
    pub token: Url,
    pub userinfo: Url,
}

impl Default for Endpoints {
    fn default() -> Self {
        let parse = |s: &str| Url::parse(s).expect("static URL");
        Self {
            authorize: parse("https://accounts.google.com/o/oauth2/v2/auth"),
            token: parse("https://oauth2.googleapis.com/token"),
            userinfo: parse("https://openidconnect.googleapis.com/v1/userinfo"),
        }
    }
}

/// A short-lived access token. Never printed.
#[derive(Clone)]
pub struct AccessToken {
    value: Zeroizing<String>,
    expires_at: Instant,
}

impl AccessToken {
    #[must_use]
    pub fn secret(&self) -> &str {
        &self.value
    }

    fn fresh(&self) -> bool {
        self.expires_at
            .checked_duration_since(Instant::now())
            .is_some_and(|left| left > REFRESH_MARGIN)
    }
}

impl fmt::Debug for AccessToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("AccessToken(<redacted>)")
    }
}

/// What a completed consent gives: who the account is and how to act for it.
pub struct Grant {
    pub email: String,
    pub name: Option<String>,
    pub refresh_token: Zeroizing<String>,
    pub access: AccessToken,
    pub scopes: Vec<String>,
}

impl fmt::Debug for Grant {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Grant")
            .field("email", &self.email)
            .field("scopes", &self.scopes)
            .finish_non_exhaustive()
    }
}

#[derive(Deserialize)]
struct TokenResponse {
    access_token: String,
    expires_in: u64,
    refresh_token: Option<String>,
    scope: Option<String>,
}

#[derive(Deserialize)]
struct ErrorResponse {
    error: String,
    error_description: Option<String>,
}

#[derive(Deserialize)]
struct UserInfo {
    email: String,
    email_verified: Option<bool>,
    name: Option<String>,
}

fn random_token(bytes: usize) -> String {
    let mut buf = Zeroizing::new(vec![0u8; bytes]);
    getrandom::fill(&mut buf).expect("the OS random number generator is available");
    B64URL.encode(buf.as_slice())
}

/// A consent started in the browser, waiting for Google to redirect back.
pub struct PendingAuthorization {
    /// Open this in the user's browser.
    pub url: Url,
    listener: TcpListener,
    redirect_uri: String,
    state: String,
    verifier: Zeroizing<String>,
    credentials: ClientCredentials,
    endpoints: Endpoints,
    http: reqwest::Client,
    /// Without these the account cannot work.
    necessary: Vec<&'static str>,
}

impl fmt::Debug for PendingAuthorization {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PendingAuthorization")
            .field("redirect_uri", &self.redirect_uri)
            .finish_non_exhaustive()
    }
}

/// Starts a consent: binds the loopback listener and builds the URL to open.
/// `login_hint` pre-selects the account when reconnecting it.
pub async fn authorize(
    http: reqwest::Client,
    credentials: ClientCredentials,
    endpoints: Endpoints,
    login_hint: Option<&str>,
    wanted: Services,
) -> Result<PendingAuthorization, AuthError> {
    let listener = TcpListener::bind(("127.0.0.1", 0))
        .await
        .map_err(|e| AuthError::Network(format!("cannot listen on 127.0.0.1: {e}")))?;
    let port = listener
        .local_addr()
        .map_err(|e| AuthError::Network(e.to_string()))?
        .port();
    let redirect_uri = format!("http://127.0.0.1:{port}");
    let (scopes, necessary) = scopes_for(wanted);
    let state = random_token(32);
    let verifier = Zeroizing::new(random_token(64));
    let challenge = B64URL.encode(Sha256::digest(verifier.as_bytes()));

    let mut url = endpoints.authorize.clone();
    {
        let mut q = url.query_pairs_mut();
        q.append_pair("response_type", "code")
            .append_pair("client_id", &credentials.client_id)
            .append_pair("redirect_uri", &redirect_uri)
            .append_pair("scope", &scopes.join(" "))
            .append_pair("code_challenge", &challenge)
            .append_pair("code_challenge_method", "S256")
            .append_pair("state", &state)
            .append_pair("access_type", "offline")
            // Always show consent, so Google always returns a refresh token.
            .append_pair("prompt", "consent select_account");
        if let Some(hint) = login_hint {
            q.append_pair("login_hint", hint);
        }
    }
    Ok(PendingAuthorization {
        url,
        listener,
        redirect_uri,
        state,
        verifier,
        credentials,
        endpoints,
        http,
        necessary,
    })
}

impl PendingAuthorization {
    /// Waits for the browser, exchanges the code and identifies the account.
    pub async fn finish(self, timeout: Duration) -> Result<Grant, AuthError> {
        let code = tokio::time::timeout(timeout, self.wait_for_code())
            .await
            .map_err(|_| AuthError::Timeout)??;
        let response = self.exchange(&code).await?;
        let tokens = parse_token_response(response).await?;
        let refresh_token = tokens
            .refresh_token
            .clone()
            .ok_or_else(|| AuthError::Protocol("no refresh token in the answer".into()))?;
        let scopes: Vec<String> = tokens
            .scope
            .as_deref()
            .unwrap_or_default()
            .split_whitespace()
            .map(str::to_owned)
            .collect();
        let missing: Vec<String> = self
            .necessary
            .iter()
            .filter(|s| !scopes.iter().any(|g| g == *s))
            .map(|s| (*s).to_owned())
            .collect();
        if !missing.is_empty() {
            return Err(AuthError::MissingScopes(missing));
        }
        let access = AccessToken {
            value: Zeroizing::new(tokens.access_token.clone()),
            expires_at: Instant::now() + Duration::from_secs(tokens.expires_in),
        };
        let info: UserInfo = self
            .http
            .get(self.endpoints.userinfo.clone())
            .bearer_auth(access.secret())
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        if info.email_verified == Some(false) {
            return Err(AuthError::Protocol(
                "the account email is not verified".into(),
            ));
        }
        Ok(Grant {
            email: info.email.to_lowercase(),
            name: info.name.filter(|n| !n.trim().is_empty()),
            refresh_token: Zeroizing::new(refresh_token),
            access,
            scopes,
        })
    }

    /// Trades the code for the tokens.
    async fn exchange(&self, code: &str) -> Result<reqwest::Response, reqwest::Error> {
        let mut attempts = 0;
        loop {
            let answer = self
                .http
                .post(self.endpoints.token.clone())
                .form(&[
                    ("grant_type", "authorization_code"),
                    ("code", code),
                    ("client_id", self.credentials.client_id.as_str()),
                    ("client_secret", self.credentials.client_secret.as_str()),
                    ("redirect_uri", self.redirect_uri.as_str()),
                    ("code_verifier", self.verifier.as_str()),
                ])
                .send()
                .await;
            match answer {
                // Android leaves the app without network until the user is back from the
                // browser. The code was not sent: it is still good.
                Err(e) if cfg!(target_os = "android") && e.is_connect() && attempts < 60 => {
                    attempts += 1;
                    tokio::time::sleep(Duration::from_secs(1)).await;
                }
                other => return other,
            }
        }
    }

    /// Serves the loopback until the redirect arrives. Other requests (a favicon, a stray
    /// tab) get a 404 and are otherwise ignored.
    async fn wait_for_code(&self) -> Result<Zeroizing<String>, AuthError> {
        loop {
            let (mut socket, _) = self
                .listener
                .accept()
                .await
                .map_err(|e| AuthError::Network(e.to_string()))?;
            let mut buf = vec![0u8; 8192];
            let mut len = 0;
            // Only the request line matters; it ends at the first CRLF.
            while len < buf.len() {
                let n = match socket.read(&mut buf[len..]).await {
                    Ok(0) | Err(_) => break,
                    Ok(n) => n,
                };
                len += n;
                if buf[..len].windows(2).any(|w| w == b"\r\n") {
                    break;
                }
            }
            let request = String::from_utf8_lossy(&buf[..len]);
            let target = request
                .lines()
                .next()
                .and_then(|line| line.strip_prefix("GET "))
                .and_then(|rest| rest.split(' ').next())
                .unwrap_or_default();
            let Ok(url) = Url::parse(&format!("http://127.0.0.1{target}")) else {
                respond(&mut socket, 400, PAGE_ERROR).await;
                continue;
            };
            if url.path() != "/" || url.query().is_none() {
                respond(&mut socket, 404, "").await;
                continue;
            }
            let get = |key: &str| {
                url.query_pairs()
                    .find(|(k, _)| k == key)
                    .map(|(_, v)| v.into_owned())
            };
            if get("state").as_deref().map(str::as_bytes) != Some(self.state.as_bytes()) {
                respond(&mut socket, 400, PAGE_ERROR).await;
                return Err(AuthError::StateMismatch);
            }
            if let Some(error) = get("error") {
                respond(&mut socket, 200, PAGE_DENIED).await;
                return Err(AuthError::Denied(error));
            }
            let Some(code) = get("code") else {
                respond(&mut socket, 400, PAGE_ERROR).await;
                return Err(AuthError::Protocol("no code in the redirect".into()));
            };
            respond(&mut socket, 200, PAGE_DONE).await;
            return Ok(Zeroizing::new(code));
        }
    }
}

async fn respond(socket: &mut tokio::net::TcpStream, status: u16, body: &str) {
    let reason = match status {
        200 => "OK",
        404 => "Not Found",
        _ => "Bad Request",
    };
    let page = if body.is_empty() {
        String::new()
    } else {
        format!(
            "<!doctype html><html lang=\"it\"><head><meta charset=\"utf-8\"><title>Flymail</title>\
             <style>body{{font:16px -apple-system,system-ui,sans-serif;display:grid;place-items:center;\
             height:90vh;margin:0;color:#222}}@media(prefers-color-scheme:dark){{body{{background:#111;\
             color:#eee}}}}</style></head><body><p>{body}{BACK}</p></body></html>"
        )
    };
    let head = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: text/html; charset=utf-8\r\n\
         Content-Length: {}\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\n\
         Connection: close\r\n\r\n",
        page.len()
    );
    let _ = socket.write_all(head.as_bytes()).await;
    let _ = socket.write_all(page.as_bytes()).await;
    let _ = socket.shutdown().await;
}

/// On a phone the browser covers the app: the page goes back to it by itself, or with a tap.
#[cfg(target_os = "android")]
const BACK: &str = "<br><br><a href=\"flymail://back\" style=\"display:inline-block;padding:14px 24px;\
    border-radius:12px;background:#0b57d0;color:#fff;text-decoration:none\">Torna a Flymail</a>\
    <script>location.href='flymail://back'</script>";
#[cfg(not(target_os = "android"))]
const BACK: &str = "";

const PAGE_DONE: &str = "Account collegato. Puoi chiudere questa scheda e tornare a Flymail.";
const PAGE_DENIED: &str =
    "Accesso non concesso. Puoi chiudere questa scheda e riprovare da Flymail.";
const PAGE_ERROR: &str = "Questa richiesta non arriva da Flymail. Riprova dall'app.";

async fn parse_token_response(response: reqwest::Response) -> Result<TokenResponse, AuthError> {
    let status = response.status();
    if status.is_success() {
        return response
            .json()
            .await
            .map_err(|e| AuthError::Protocol(e.without_url().to_string()));
    }
    let body: Option<ErrorResponse> = response.json().await.ok();
    match body {
        Some(e) if e.error == "invalid_grant" => Err(AuthError::InvalidGrant),
        Some(e) if e.error == "invalid_client" || e.error == "unauthorized_client" => {
            Err(AuthError::InvalidClient)
        }
        Some(e) => Err(AuthError::Protocol(format!(
            "{status}: {}{}",
            e.error,
            e.error_description
                .map(|d| format!(" ({d})"))
                .unwrap_or_default()
        ))),
        None => Err(AuthError::Protocol(status.to_string())),
    }
}

/// Keeps an account's access token fresh: renews it [`REFRESH_MARGIN`] before expiry or after
/// a 401, one refresh at a time.
pub struct TokenManager {
    http: reqwest::Client,
    endpoints: Endpoints,
    credentials: ClientCredentials,
    refresh_token: Zeroizing<String>,
    current: Mutex<Option<AccessToken>>,
}

impl fmt::Debug for TokenManager {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TokenManager").finish_non_exhaustive()
    }
}

impl TokenManager {
    #[must_use]
    pub fn new(
        http: reqwest::Client,
        endpoints: Endpoints,
        credentials: ClientCredentials,
        refresh_token: Zeroizing<String>,
        current: Option<AccessToken>,
    ) -> Self {
        Self {
            http,
            endpoints,
            credentials,
            refresh_token,
            current: Mutex::new(current),
        }
    }

    /// A valid access token, refreshed if needed.
    pub async fn access_token(&self) -> Result<AccessToken, AuthError> {
        let mut current = self.current.lock().await;
        if let Some(token) = current.as_ref().filter(|t| t.fresh()) {
            return Ok(token.clone());
        }
        let response = self
            .http
            .post(self.endpoints.token.clone())
            .form(&[
                ("grant_type", "refresh_token"),
                ("refresh_token", self.refresh_token.as_str()),
                ("client_id", self.credentials.client_id.as_str()),
                ("client_secret", self.credentials.client_secret.as_str()),
            ])
            .send()
            .await?;
        let tokens = parse_token_response(response).await?;
        let token = AccessToken {
            value: Zeroizing::new(tokens.access_token.clone()),
            expires_at: Instant::now() + Duration::from_secs(tokens.expires_in),
        };
        *current = Some(token.clone());
        tracing::debug!("access token refreshed");
        Ok(token)
    }

    /// Forgets the cached token after the API answered 401 with it.
    pub async fn invalidate(&self) {
        *self.current.lock().await = None;
    }
}

#[cfg(test)]
mod tests {
    use wiremock::matchers::{body_string_contains, header, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    use super::*;

    fn credentials() -> ClientCredentials {
        ClientCredentials::parse("123-abc.apps.googleusercontent.com", "GOCSPX-secret-value")
            .unwrap()
    }

    fn endpoints(server: &MockServer) -> Endpoints {
        let base = Url::parse(&server.uri()).unwrap();
        Endpoints {
            authorize: base.join("/auth").unwrap(),
            token: base.join("/token").unwrap(),
            userinfo: base.join("/userinfo").unwrap(),
        }
    }

    fn query(url: &Url, key: &str) -> String {
        url.query_pairs()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.into_owned())
            .unwrap()
    }

    /// Plays the browser: follows Google's redirect to the loopback.
    async fn browser_redirect(pending: &PendingAuthorization, params: &str) -> reqwest::Response {
        let url = format!("{}/?{params}", query(&pending.url, "redirect_uri"));
        flymail_net::http_client().get(url).send().await.unwrap()
    }

    async fn token_endpoint(server: &MockServer, scope: &str) {
        Mock::given(method("POST"))
            .and(path("/token"))
            .and(body_string_contains("grant_type=authorization_code"))
            .and(body_string_contains("code=the-code"))
            .and(body_string_contains("code_verifier="))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "access_token": "ya29.access",
                "expires_in": 3599,
                "refresh_token": "1//refresh",
                "scope": scope,
                "token_type": "Bearer",
            })))
            .expect(1)
            .mount(server)
            .await;
    }

    #[test]
    fn credentials_are_checked_and_never_printed() {
        assert!(ClientCredentials::parse("nope", "GOCSPX-secret-value").is_err());
        assert!(ClientCredentials::parse("1.apps.googleusercontent.com", "short").is_err());
        let printed = format!("{:?}", credentials());
        assert!(!printed.contains("GOCSPX"));
    }

    #[tokio::test]
    async fn the_url_carries_pkce_state_and_every_scope() {
        let server = MockServer::start().await;
        let pending = authorize(
            flymail_net::http_client(),
            credentials(),
            endpoints(&server),
            Some("a@b.it"),
            Services::default(),
        )
        .await
        .unwrap();
        let url = &pending.url;
        assert_eq!(query(url, "code_challenge_method"), "S256");
        assert_eq!(
            query(url, "code_challenge"),
            B64URL.encode(Sha256::digest(pending.verifier.as_bytes()))
        );
        assert_eq!(query(url, "access_type"), "offline");
        assert_eq!(query(url, "login_hint"), "a@b.it");
        assert!(query(url, "redirect_uri").starts_with("http://127.0.0.1:"));
        assert_eq!(query(url, "scope").split(' ').count(), 7);
        let only_calendar = Services {
            mail: false,
            contacts: false,
            ..Services::default()
        };
        let (all, necessary) = scopes_for(only_calendar);
        assert!(!all.contains(&SCOPE_MAIL) && !all.contains(&SCOPE_CONTACTS));
        assert_eq!(necessary, [SCOPE_CALENDAR]);
        assert!(pending.verifier.len() >= 43);
    }

    #[tokio::test]
    async fn completes_the_consent() {
        let server = MockServer::start().await;
        token_endpoint(&server, &scopes_for(Services::default()).0.join(" ")).await;
        Mock::given(method("GET"))
            .and(path("/userinfo"))
            .and(header("authorization", "Bearer ya29.access"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "email": "Mario.Rossi@gmail.com", "email_verified": true, "name": "Mario Rossi"
            })))
            .mount(&server)
            .await;
        let pending = authorize(
            flymail_net::http_client(),
            credentials(),
            endpoints(&server),
            None,
            Services::default(),
        )
        .await
        .unwrap();
        let state = query(&pending.url, "state");
        let redirect = query(&pending.url, "redirect_uri");
        let browser = tokio::spawn(async move {
            let http = flymail_net::http_client();
            // A stray request first: ignored.
            let favicon = http
                .get(format!("{redirect}/favicon.ico"))
                .send()
                .await
                .unwrap();
            assert_eq!(favicon.status(), 404);
            let page = http
                .get(format!("{redirect}/?state={state}&code=the-code&scope=x"))
                .send()
                .await
                .unwrap();
            assert_eq!(page.status(), 200);
            assert!(page.text().await.unwrap().contains("Puoi chiudere"));
        });
        let grant = pending.finish(Duration::from_secs(10)).await.unwrap();
        browser.await.unwrap();
        assert_eq!(grant.email, "mario.rossi@gmail.com");
        assert_eq!(grant.name.as_deref(), Some("Mario Rossi"));
        assert_eq!(grant.refresh_token.as_str(), "1//refresh");
        assert_eq!(grant.access.secret(), "ya29.access");
    }

    #[tokio::test]
    async fn rejects_a_foreign_state() {
        let server = MockServer::start().await;
        let pending = authorize(
            flymail_net::http_client(),
            credentials(),
            endpoints(&server),
            None,
            Services::default(),
        )
        .await
        .unwrap();
        let redirect = query(&pending.url, "redirect_uri");
        let browser = tokio::spawn(async move {
            flymail_net::http_client()
                .get(format!("{redirect}/?state=forged&code=evil"))
                .send()
                .await
                .unwrap()
                .status()
        });
        let result = pending.finish(Duration::from_secs(10)).await;
        assert!(matches!(result, Err(AuthError::StateMismatch)));
        assert_eq!(browser.await.unwrap(), 400);
    }

    #[tokio::test]
    async fn reports_a_refusal_and_missing_scopes() {
        let server = MockServer::start().await;
        let pending = authorize(
            flymail_net::http_client(),
            credentials(),
            endpoints(&server),
            None,
            Services::default(),
        )
        .await
        .unwrap();
        let state = query(&pending.url, "state");
        let params = format!("state={state}&error=access_denied");
        let (code, resp) =
            tokio::join!(pending.wait_for_code(), browser_redirect(&pending, &params));
        assert!(matches!(code, Err(AuthError::Denied(e)) if e == "access_denied"));
        assert!(resp.text().await.unwrap().contains("non concesso"));

        token_endpoint(
            &server,
            "openid https://www.googleapis.com/auth/userinfo.email",
        )
        .await;
        let pending = authorize(
            flymail_net::http_client(),
            credentials(),
            endpoints(&server),
            None,
            Services::default(),
        )
        .await
        .unwrap();
        let state = query(&pending.url, "state");
        let redirect = query(&pending.url, "redirect_uri");
        let browser = tokio::spawn(async move {
            flymail_net::http_client()
                .get(format!("{redirect}/?state={state}&code=the-code"))
                .send()
                .await
                .unwrap();
        });
        let result = pending.finish(Duration::from_secs(10)).await;
        browser.await.unwrap();
        assert!(matches!(result, Err(AuthError::MissingScopes(m)) if m == [SCOPE_MAIL]));
    }

    #[tokio::test]
    async fn times_out() {
        let server = MockServer::start().await;
        let pending = authorize(
            flymail_net::http_client(),
            credentials(),
            endpoints(&server),
            None,
            Services::default(),
        )
        .await
        .unwrap();
        let result = pending.finish(Duration::from_millis(50)).await;
        assert!(matches!(result, Err(AuthError::Timeout)));
    }

    #[tokio::test]
    async fn refreshes_only_when_needed() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/token"))
            .and(body_string_contains("grant_type=refresh_token"))
            .and(body_string_contains("refresh_token=1%2F%2Frefresh"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "access_token": "ya29.new", "expires_in": 3599, "token_type": "Bearer"
            })))
            .expect(2)
            .mount(&server)
            .await;
        let manager = TokenManager::new(
            flymail_net::http_client(),
            endpoints(&server),
            credentials(),
            Zeroizing::new("1//refresh".into()),
            None,
        );
        assert_eq!(manager.access_token().await.unwrap().secret(), "ya29.new");
        // Cached: no second request.
        assert_eq!(manager.access_token().await.unwrap().secret(), "ya29.new");
        // After a 401 the next call refreshes again.
        manager.invalidate().await;
        assert_eq!(manager.access_token().await.unwrap().secret(), "ya29.new");
    }

    #[tokio::test]
    async fn maps_invalid_grant_and_invalid_client() {
        for (error, check) in [
            (
                "invalid_grant",
                (|e| matches!(e, AuthError::InvalidGrant)) as fn(&AuthError) -> bool,
            ),
            ("invalid_client", |e| matches!(e, AuthError::InvalidClient)),
        ] {
            let server = MockServer::start().await;
            Mock::given(method("POST"))
                .and(path("/token"))
                .respond_with(
                    ResponseTemplate::new(400).set_body_json(serde_json::json!({ "error": error })),
                )
                .mount(&server)
                .await;
            let manager = TokenManager::new(
                flymail_net::http_client(),
                endpoints(&server),
                credentials(),
                Zeroizing::new("1//refresh".into()),
                None,
            );
            let err = manager.access_token().await.unwrap_err();
            assert!(check(&err), "{error}: {err:?}");
        }
    }
}
