//! Updates from the releases of the private GitHub repository (`docs/SECURITY.md` §7, D20).
//!
//! `tauri-plugin-updater` downloads, verifies (minisign) and installs; this module only tells
//! it *where*: a private repository needs the REST API and a token for every file, so the
//! release is looked up here and the plugin gets API URLs instead of public download links.
//!
//! The token goes only to `api.github.com`. Files are served through a redirect to GitHub's
//! storage host, and reqwest drops `Authorization` on cross-host redirects (tested below).

use std::time::Duration;

use reqwest::StatusCode;
use reqwest::header::{ACCEPT, AUTHORIZATION, HeaderMap, HeaderValue, USER_AGENT};
use serde::Deserialize;
use tauri::{AppHandle, Runtime};
use tauri_plugin_updater::{Update, UpdaterExt};
use url::Url;
use zeroize::Zeroizing;

/// Repository whose releases are the app's updates; `FLYMAIL_UPDATE_REPO` overrides it at
/// build time (for a fork).
pub const REPOSITORY: &str = match option_env!("FLYMAIL_UPDATE_REPO") {
    Some(repo) => repo,
    None => "Nannu01/flymail",
};

pub const GITHUB_API: &str = "https://api.github.com";

/// Name of the update manifest attached to every release by `release.yml`.
pub const MANIFEST_ASSET: &str = "latest.json";

const API_VERSION: &str = "2022-11-28";
const TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum UpdateError {
    #[error("no GitHub token is saved")]
    NoToken,
    #[error("GitHub rejected the token (expired or revoked)")]
    BadToken,
    #[error("the token cannot read the repository {REPOSITORY}")]
    NoAccess,
    #[error("the repository has no published release yet")]
    NoRelease,
    #[error("GitHub refused the request (rate limit or missing permission)")]
    Forbidden,
    #[error("the release has no {0} file")]
    MissingAsset(String),
    /// The package does not match its minisign signature: nothing is installed.
    #[error("invalid update signature: {0}")]
    Signature(String),
    #[error("network error: {0}")]
    Network(String),
    #[error("unexpected answer from GitHub: {0}")]
    Invalid(String),
}

/// A GitHub token. Zeroed on drop and never printed.
#[derive(Clone)]
pub struct Token(Zeroizing<String>);

impl Token {
    /// Accepts classic (`ghp_`) and fine-grained (`github_pat_`) personal access tokens.
    pub fn parse(raw: &str) -> Result<Self, UpdateError> {
        let raw = raw.trim();
        let plausible = (raw.starts_with("github_pat_") || raw.starts_with("ghp_"))
            && raw.len() <= 255
            && raw.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
        if plausible {
            Ok(Self(Zeroizing::new(raw.to_owned())))
        } else {
            Err(UpdateError::BadToken)
        }
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self, UpdateError> {
        let text = std::str::from_utf8(bytes).map_err(|_| UpdateError::BadToken)?;
        Self::parse(text)
    }

    pub fn as_bytes(&self) -> &[u8] {
        self.0.as_bytes()
    }

    fn bearer(&self) -> Result<HeaderValue, UpdateError> {
        let mut value = HeaderValue::from_str(&format!("Bearer {}", self.0.as_str()))
            .map_err(|_| UpdateError::BadToken)?;
        value.set_sensitive(true);
        Ok(value)
    }
}

impl std::fmt::Debug for Token {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Token(<redacted>)")
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct Release {
    pub tag_name: String,
    #[serde(default)]
    pub body: Option<String>,
    #[serde(default)]
    pub published_at: Option<String>,
    #[serde(default)]
    pub assets: Vec<Asset>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Asset {
    pub name: String,
    /// API URL of the asset: with `Accept: application/octet-stream` it serves the file.
    pub url: Url,
}

impl Release {
    pub fn asset_url(&self, name: &str) -> Result<&Url, UpdateError> {
        self.assets
            .iter()
            .find(|a| a.name == name)
            .map(|a| &a.url)
            .ok_or_else(|| UpdateError::MissingAsset(name.to_owned()))
    }
}

/// Result of [`GitHub::latest_release`], with the token expiry GitHub reports, if any.
#[derive(Debug, Clone)]
pub struct LatestRelease {
    pub release: Release,
    /// e.g. `2027-06-01 12:00:00 UTC`, from `github-authentication-token-expiration`.
    pub token_expires: Option<String>,
}

/// Minimal client for the two REST calls the updater needs.
#[derive(Debug, Clone)]
pub struct GitHub {
    api: Url,
    repository: String,
    client: reqwest::Client,
}

impl GitHub {
    pub fn new(api: &str, repository: &str) -> Result<Self, UpdateError> {
        ensure_crypto_provider();
        let api = Url::parse(api).map_err(|e| UpdateError::Invalid(e.to_string()))?;
        let client = reqwest::Client::builder()
            .timeout(TIMEOUT)
            .build()
            .map_err(|e| UpdateError::Network(e.to_string()))?;
        Ok(Self {
            api,
            repository: repository.to_owned(),
            client,
        })
    }

    pub fn for_app() -> Result<Self, UpdateError> {
        Self::new(GITHUB_API, REPOSITORY)
    }

    /// Headers for API calls; [`Self::file_headers`] for downloads.
    pub fn headers(token: &Token) -> Result<HeaderMap, UpdateError> {
        let mut headers = HeaderMap::new();
        headers.insert(AUTHORIZATION, token.bearer()?);
        headers.insert(
            ACCEPT,
            HeaderValue::from_static("application/vnd.github+json"),
        );
        headers.insert(
            "X-GitHub-Api-Version",
            HeaderValue::from_static(API_VERSION),
        );
        headers.insert(USER_AGENT, HeaderValue::from_static("Flymail-updater"));
        Ok(headers)
    }

    /// Headers that make an asset API URL return the file itself.
    pub fn file_headers(token: &Token) -> Result<HeaderMap, UpdateError> {
        let mut headers = Self::headers(token)?;
        headers.insert(ACCEPT, HeaderValue::from_static("application/octet-stream"));
        Ok(headers)
    }

    fn url(&self, path: &str) -> Result<Url, UpdateError> {
        self.api
            .join(&format!("repos/{}/{path}", self.repository))
            .map_err(|e| UpdateError::Invalid(e.to_string()))
    }

    /// The newest published (non-draft, non-prerelease) release.
    pub async fn latest_release(&self, token: &Token) -> Result<LatestRelease, UpdateError> {
        let response = self
            .client
            .get(self.url("releases/latest")?)
            .headers(Self::headers(token)?)
            .send()
            .await
            .map_err(|e| UpdateError::Network(without_url(&e)))?;
        let token_expires = response
            .headers()
            .get("github-authentication-token-expiration")
            .and_then(|v| v.to_str().ok())
            .map(str::to_owned);
        match response.status() {
            StatusCode::OK => {
                let release = response
                    .json::<Release>()
                    .await
                    .map_err(|e| UpdateError::Invalid(without_url(&e)))?;
                Ok(LatestRelease {
                    release,
                    token_expires,
                })
            }
            // GitHub answers 404 both for "no release" and for "no access to a private repo".
            StatusCode::NOT_FOUND => Err(self.why_not_found(token).await),
            status => Err(status_error(status)),
        }
    }

    async fn why_not_found(&self, token: &Token) -> UpdateError {
        let Ok(url) = self.url("") else {
            return UpdateError::NoAccess;
        };
        let headers = match Self::headers(token) {
            Ok(h) => h,
            Err(e) => return e,
        };
        match self.client.get(url).headers(headers).send().await {
            Ok(r) if r.status() == StatusCode::OK => UpdateError::NoRelease,
            Ok(r) if r.status() == StatusCode::NOT_FOUND => UpdateError::NoAccess,
            Ok(r) => status_error(r.status()),
            Err(e) => UpdateError::Network(without_url(&e)),
        }
    }
}

fn status_error(status: StatusCode) -> UpdateError {
    match status {
        StatusCode::UNAUTHORIZED => UpdateError::BadToken,
        StatusCode::FORBIDDEN | StatusCode::TOO_MANY_REQUESTS => UpdateError::Forbidden,
        other => UpdateError::Invalid(format!("HTTP {other}")),
    }
}

/// reqwest errors print the URL; ours never carry secrets, but keep messages short anyway.
fn without_url(e: &reqwest::Error) -> String {
    let mut text = e.to_string();
    if let Some(url) = e.url() {
        text = text.replace(url.as_str(), "<url>");
    }
    text
}

/// The updater plugin installs `ring` the same way; whichever runs first wins.
/// `ring` lacks post-quantum key exchange (hence the deprecation): the TLS provider for the
/// whole app is decided with the `net` crate in phase 2 (D7).
#[allow(
    deprecated,
    reason = "same provider as tauri-plugin-updater; revisited in phase 2"
)]
fn ensure_crypto_provider() {
    if rustls::crypto::CryptoProvider::get_default().is_none() {
        let _ = rustls::crypto::ring::default_provider().install_default();
    }
}

impl From<tauri_plugin_updater::Error> for UpdateError {
    fn from(e: tauri_plugin_updater::Error) -> Self {
        use tauri_plugin_updater::Error as E;
        match e {
            E::Reqwest(_) | E::Network(_) => Self::Network(e.to_string()),
            E::Minisign(_) | E::Base64(_) | E::SignatureUtf8(_) => Self::Signature(e.to_string()),
            _ => Self::Invalid(e.to_string()),
        }
    }
}

/// Finds the latest release and asks the updater plugin whether it is newer than this app.
///
/// `latest.json` lists public download links, which a private repository does not serve: the
/// returned update downloads the same file through the API (with the token) instead.
pub async fn find_update<R: Runtime>(
    app: &AppHandle<R>,
    github: &GitHub,
    token: &Token,
) -> Result<(Option<Update>, LatestRelease), UpdateError> {
    let latest = github.latest_release(token).await?;
    tracing::info!(tag = %latest.release.tag_name, "latest release on GitHub");
    let manifest = latest.release.asset_url(MANIFEST_ASSET)?.clone();
    let found = app
        .updater_builder()
        .endpoints(vec![manifest])?
        .headers(GitHub::file_headers(token)?)
        .build()?
        .check()
        .await?;
    let Some(mut update) = found else {
        return Ok((None, latest));
    };
    let name = file_name(&update.download_url)?;
    update.download_url = latest.release.asset_url(&name)?.clone();
    tracing::info!(version = %update.version, "update available");
    Ok((Some(update), latest))
}

/// Last path segment of a download URL from `latest.json` (the asset's file name).
pub fn file_name(url: &Url) -> Result<String, UpdateError> {
    let name = url
        .path_segments()
        .and_then(Iterator::last)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| UpdateError::Invalid(format!("download URL without a file name: {url}")))?;
    percent_encoding::percent_decode_str(name)
        .decode_utf8()
        .map(std::borrow::Cow::into_owned)
        .map_err(|e| UpdateError::Invalid(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use wiremock::matchers::{header, method, path};
    use wiremock::{Mock, MockServer, Request, Respond, ResponseTemplate};

    const TOKEN: &str = "github_pat_11ABCDEFG0123456789_abcdefghijklmnopqrstuvwxyz";

    fn token() -> Token {
        Token::parse(TOKEN).unwrap()
    }

    #[test]
    fn token_format_is_checked_and_never_printed() {
        assert!(Token::parse(TOKEN).is_ok());
        assert!(Token::parse(&format!("  {TOKEN}\n")).is_ok());
        assert!(Token::parse("ghp_abcDEF123").is_ok());
        assert_eq!(Token::parse("").unwrap_err(), UpdateError::BadToken);
        assert_eq!(
            Token::parse("password123").unwrap_err(),
            UpdateError::BadToken
        );
        assert_eq!(
            Token::parse("ghp_abc def").unwrap_err(),
            UpdateError::BadToken
        );
        assert_eq!(format!("{:?}", token()), "Token(<redacted>)");
        let headers = GitHub::headers(&token()).unwrap();
        assert!(headers[AUTHORIZATION].is_sensitive());
    }

    #[test]
    fn file_names_come_from_download_urls() {
        let url = Url::parse(
            "https://github.com/Nannu01/flymail/releases/download/v0.2.0/Flymail_universal.app.tar.gz",
        )
        .unwrap();
        assert_eq!(file_name(&url).unwrap(), "Flymail_universal.app.tar.gz");
        let spaced =
            Url::parse("https://example.com/v1/Flymail%20Setup_0.2.0_x64-setup.exe").unwrap();
        assert_eq!(
            file_name(&spaced).unwrap(),
            "Flymail Setup_0.2.0_x64-setup.exe"
        );
        assert!(file_name(&Url::parse("https://example.com/").unwrap()).is_err());
    }

    fn release_json(server: &str) -> serde_json::Value {
        serde_json::json!({
            "tag_name": "v0.2.0",
            "body": "Novità",
            "published_at": "2026-12-21T10:00:00Z",
            "assets": [
                { "name": "latest.json", "url": format!("{server}/repos/o/r/releases/assets/1") },
                { "name": "Flymail.app.tar.gz", "url": format!("{server}/repos/o/r/releases/assets/2") }
            ]
        })
    }

    #[tokio::test]
    async fn finds_the_latest_release_and_its_assets() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/repos/o/r/releases/latest"))
            .and(header("authorization", format!("Bearer {TOKEN}").as_str()))
            .and(header("x-github-api-version", API_VERSION))
            .respond_with(
                ResponseTemplate::new(200)
                    .insert_header(
                        "github-authentication-token-expiration",
                        "2027-06-01 12:00:00 UTC",
                    )
                    .set_body_json(release_json(&server.uri())),
            )
            .mount(&server)
            .await;
        let gh = GitHub::new(&format!("{}/", server.uri()), "o/r").unwrap();
        let latest = gh.latest_release(&token()).await.unwrap();
        assert_eq!(latest.release.tag_name, "v0.2.0");
        assert_eq!(
            latest.token_expires.as_deref(),
            Some("2027-06-01 12:00:00 UTC")
        );
        assert!(
            latest
                .release
                .asset_url(MANIFEST_ASSET)
                .unwrap()
                .path()
                .ends_with("/assets/1")
        );
        assert_eq!(
            latest.release.asset_url("missing.exe").unwrap_err(),
            UpdateError::MissingAsset("missing.exe".into())
        );
    }

    #[tokio::test]
    async fn maps_github_errors() {
        async fn status_for(latest: u16, repo: u16) -> UpdateError {
            let server = MockServer::start().await;
            Mock::given(path("/repos/o/r/releases/latest"))
                .respond_with(ResponseTemplate::new(latest))
                .mount(&server)
                .await;
            Mock::given(path("/repos/o/r/"))
                .respond_with(ResponseTemplate::new(repo))
                .mount(&server)
                .await;
            let gh = GitHub::new(&format!("{}/", server.uri()), "o/r").unwrap();
            gh.latest_release(&token()).await.unwrap_err()
        }
        assert_eq!(status_for(401, 200).await, UpdateError::BadToken);
        assert_eq!(status_for(403, 200).await, UpdateError::Forbidden);
        assert_eq!(status_for(404, 200).await, UpdateError::NoRelease);
        assert_eq!(status_for(404, 404).await, UpdateError::NoAccess);
    }

    /// Records whether a request carried a token.
    struct Recorder(std::sync::Arc<std::sync::Mutex<Vec<bool>>>);
    impl Respond for Recorder {
        fn respond(&self, request: &Request) -> ResponseTemplate {
            self.0
                .lock()
                .unwrap()
                .push(request.headers.contains_key("authorization"));
            ResponseTemplate::new(200).set_body_bytes(b"package".to_vec())
        }
    }

    /// GitHub serves files by redirecting to its storage host: the token must not follow.
    /// Uses the same client settings as the updater plugin (reqwest defaults).
    #[tokio::test]
    async fn token_is_not_forwarded_across_redirects() {
        let api = MockServer::start().await;
        let storage = MockServer::start().await; // different port = different origin
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        Mock::given(path("/blob"))
            .respond_with(Recorder(seen.clone()))
            .mount(&storage)
            .await;
        Mock::given(path("/repos/o/r/releases/assets/2"))
            .and(header("authorization", format!("Bearer {TOKEN}").as_str()))
            .and(header("accept", "application/octet-stream"))
            .respond_with(
                ResponseTemplate::new(302)
                    .insert_header("location", format!("{}/blob", storage.uri())),
            )
            .mount(&api)
            .await;

        ensure_crypto_provider();
        let body = reqwest::Client::new()
            .get(format!("{}/repos/o/r/releases/assets/2", api.uri()))
            .headers(GitHub::file_headers(&token()).unwrap())
            .send()
            .await
            .unwrap()
            .bytes()
            .await
            .unwrap();
        assert_eq!(&body[..], b"package");
        assert_eq!(*seen.lock().unwrap(), vec![false]);
    }

    /// End-to-end through the real updater plugin: our headers reach the manifest, the
    /// download goes to the API asset URL, a good signature is accepted and a tampered package
    /// is refused (acceptance criterion 3 of phase 1b).
    mod with_plugin {
        use super::*;
        use base64::Engine;
        use base64::engine::general_purpose::STANDARD as B64;

        const PACKAGE: &[u8] = b"pretend this is Flymail.app.tar.gz";

        struct Signer {
            public_key: String,
            secret: minisign::SecretKey,
        }

        impl Signer {
            fn new() -> Self {
                let pair = minisign::KeyPair::generate_unencrypted_keypair().unwrap();
                Self {
                    public_key: B64.encode(pair.pk.to_box().unwrap().into_string()),
                    secret: pair.sk,
                }
            }

            /// Same format as the `.sig` files and `latest.json` written by `tauri build`.
            fn sign(&self, data: &[u8]) -> String {
                let signature =
                    minisign::sign(None, &self.secret, data, Some("test"), None).unwrap();
                B64.encode(signature.into_string())
            }
        }

        fn app(public_key: &str) -> tauri::App<tauri::test::MockRuntime> {
            let mut context = tauri::test::mock_context(tauri::test::noop_assets());
            context.config_mut().plugins.0.insert(
                "updater".into(),
                serde_json::json!({ "pubkey": public_key }),
            );
            tauri::test::mock_builder()
                .plugin(tauri_plugin_updater::Builder::new().build())
                .build(context)
                .unwrap()
        }

        async fn github(signature: &str, package: &[u8]) -> MockServer {
            let server = MockServer::start().await;
            let asset = |id: u32| format!("{}/repos/o/r/releases/assets/{id}", server.uri());
            let auth = format!("Bearer {TOKEN}");
            Mock::given(path("/repos/o/r/releases/latest"))
                .and(header("authorization", auth.as_str()))
                .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                    "tag_name": "v99.0.0",
                    "body": "Note di rilascio",
                    "assets": [
                        { "name": "latest.json", "url": asset(1) },
                        { "name": "Flymail_universal.app.tar.gz", "url": asset(2) },
                    ]
                })))
                .mount(&server)
                .await;
            // Public links, as tauri-action writes them: unusable for a private repository.
            let public =
                "https://github.com/o/r/releases/download/v99.0.0/Flymail_universal.app.tar.gz";
            let platform = serde_json::json!({ "signature": signature, "url": public });
            Mock::given(path("/repos/o/r/releases/assets/1"))
                .and(header("authorization", auth.as_str()))
                .and(header("accept", "application/octet-stream"))
                .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                    "version": "99.0.0",
                    "notes": "Note di rilascio",
                    "pub_date": "2026-12-21T10:00:00Z",
                    "platforms": {
                        "darwin-aarch64": platform,
                        "darwin-x86_64": platform,
                        "windows-x86_64": platform,
                        "linux-x86_64": platform,
                    }
                })))
                .mount(&server)
                .await;
            Mock::given(path("/repos/o/r/releases/assets/2"))
                .and(header("authorization", auth.as_str()))
                .and(header("accept", "application/octet-stream"))
                .respond_with(ResponseTemplate::new(200).set_body_bytes(package.to_vec()))
                .mount(&server)
                .await;
            server
        }

        async fn find(server: &MockServer, public_key: &str) -> Update {
            let app = app(public_key);
            let gh = GitHub::new(&format!("{}/", server.uri()), "o/r").unwrap();
            let (update, latest) = find_update(app.handle(), &gh, &token()).await.unwrap();
            assert_eq!(latest.release.tag_name, "v99.0.0");
            update.expect("99.0.0 is newer than the mock app's 0.1.0")
        }

        #[tokio::test]
        async fn downloads_through_the_api_and_verifies_the_signature() {
            let signer = Signer::new();
            let server = github(&signer.sign(PACKAGE), PACKAGE).await;
            let update = find(&server, &signer.public_key).await;
            assert_eq!(update.version, "99.0.0");
            assert_eq!(
                update.download_url.as_str(),
                format!("{}/repos/o/r/releases/assets/2", server.uri())
            );
            let bytes = update.download(|_, _| {}, || {}).await.unwrap();
            assert_eq!(bytes, PACKAGE);
        }

        #[tokio::test]
        async fn refuses_a_tampered_package() {
            let signer = Signer::new();
            let server = github(&signer.sign(PACKAGE), b"malicious package").await;
            let update = find(&server, &signer.public_key).await;
            let err = update.download(|_, _| {}, || {}).await.unwrap_err();
            assert!(matches!(UpdateError::from(err), UpdateError::Signature(_)));
        }

        #[tokio::test]
        async fn refuses_a_package_signed_with_another_key() {
            let (ours, theirs) = (Signer::new(), Signer::new());
            let server = github(&theirs.sign(PACKAGE), PACKAGE).await;
            let update = find(&server, &ours.public_key).await;
            let err = update.download(|_, _| {}, || {}).await.unwrap_err();
            assert!(matches!(UpdateError::from(err), UpdateError::Signature(_)));
        }
    }
}
