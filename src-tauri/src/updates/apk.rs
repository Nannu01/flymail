//! Updates of the Android app: the same release and the same signature as on the computers,
//! but the package is downloaded here and handed to the system, which asks the user.

use std::path::PathBuf;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use minisign_verify::{PublicKey, Signature};
use serde::Deserialize;
use tauri::{AppHandle, Runtime};
use url::Url;

use super::{GitHub, LatestRelease, MANIFEST_ASSET, Token, UpdateError, file_name, without_url};

const PLATFORM: &str = "android-aarch64";
/// No package is this big.
const MAX_BYTES: usize = 300 * 1024 * 1024;
const PATIENCE: std::time::Duration = std::time::Duration::from_secs(15 * 60);

#[derive(Debug, Deserialize)]
struct Manifest {
    version: String,
    #[serde(default)]
    notes: Option<String>,
    platforms: std::collections::HashMap<String, Package>,
}

#[derive(Debug, Clone, Deserialize)]
struct Package {
    signature: String,
    url: Url,
}

/// A newer version, ready to be downloaded.
#[derive(Debug, Clone)]
pub struct Found {
    pub version: String,
    pub body: Option<String>,
    url: Url,
    signature: String,
    public_key: String,
}

fn network(e: &reqwest::Error) -> UpdateError {
    UpdateError::Network(without_url(e))
}

fn version(text: &str) -> Result<semver::Version, UpdateError> {
    semver::Version::parse(text.trim_start_matches('v'))
        .map_err(|e| UpdateError::Invalid(e.to_string()))
}

/// Finds the latest release and says whether it is newer than this app.
pub async fn find_update<R: Runtime>(
    app: &AppHandle<R>,
    github: &GitHub,
    token: &Token,
) -> Result<(Option<Found>, LatestRelease), UpdateError> {
    let latest = github.latest_release(token).await?;
    let manifest = latest.release.asset_url(MANIFEST_ASSET)?.clone();
    let manifest: Manifest = github
        .client
        .get(manifest)
        .headers(GitHub::file_headers(token)?)
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(|e| network(&e))?
        .json()
        .await
        .map_err(|e| UpdateError::Invalid(without_url(&e)))?;
    if version(&manifest.version)? <= app.package_info().version {
        return Ok((None, latest));
    }
    let package = manifest
        .platforms
        .get(PLATFORM)
        .ok_or_else(|| UpdateError::MissingAsset("Android".into()))?;
    let name = file_name(&package.url)?;
    let public_key = app
        .config()
        .plugins
        .0
        .get("updater")
        .and_then(|u| u.get("pubkey"))
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| UpdateError::Signature("no public key".into()))?
        .to_owned();
    let found = Found {
        version: manifest.version.clone(),
        body: manifest.notes.clone(),
        url: latest.release.asset_url(&name)?.clone(),
        signature: package.signature.clone(),
        public_key,
    };
    Ok((Some(found), latest))
}

/// Both the key and the signatures of the releases are minisign files in base64.
fn text_of(encoded: &str) -> Result<String, UpdateError> {
    BASE64
        .decode(encoded.trim())
        .ok()
        .and_then(|b| String::from_utf8(b).ok())
        .ok_or_else(|| UpdateError::Signature("unreadable".into()))
}

impl Found {
    /// Downloads the package and checks its signature. Returns where it is.
    pub async fn download(
        &self,
        token: &Token,
        mut progress: impl FnMut(usize, Option<u64>),
    ) -> Result<PathBuf, UpdateError> {
        use futures_util::StreamExt as _;

        let response = flymail_net::client_builder()
            .timeout(PATIENCE)
            .build()
            .map_err(|e| network(&e))?
            .get(self.url.clone())
            .headers(GitHub::file_headers(token)?)
            .send()
            .await
            .and_then(reqwest::Response::error_for_status)
            .map_err(|e| network(&e))?;
        let total = response.content_length();
        let mut package = Vec::new();
        let mut stream = response.bytes_stream();
        while let Some(chunk) = stream.next().await {
            let chunk = chunk.map_err(|e| network(&e))?;
            if package.len() + chunk.len() > MAX_BYTES {
                return Err(UpdateError::Invalid("the package is too big".into()));
            }
            package.extend_from_slice(&chunk);
            progress(chunk.len(), total);
        }
        let bad = |e: minisign_verify::Error| UpdateError::Signature(e.to_string());
        let key = PublicKey::decode(&text_of(&self.public_key)?).map_err(bad)?;
        let signature = Signature::decode(&text_of(&self.signature)?).map_err(bad)?;
        key.verify(&package, &signature, true).map_err(bad)?;
        let path = crate::phone::shared_dir()
            .map_err(UpdateError::Invalid)?
            .join(format!("flymail-{}.apk", self.version));
        tokio::fs::write(&path, package)
            .await
            .map_err(|e| UpdateError::Invalid(e.to_string()))?;
        Ok(path)
    }
}
