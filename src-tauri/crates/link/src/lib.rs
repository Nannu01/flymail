//! The local link between the app and `flymail-mcp` (`docs/ARCHITECTURE.md` §4.10): a Unix
//! socket on macOS, a named pipe on Windows, open to the current user only.
//!
//! The first line each way is a greeting in JSON ([`Hello`], then [`Welcome`]); the MCP
//! messages follow, one per line.

use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader};

#[cfg(unix)]
#[path = "unix.rs"]
mod os;
#[cfg(windows)]
#[path = "windows.rs"]
mod os;

pub use os::{Listener, Stream, connect};

/// Names the data folder of the app: the same as in `tauri.conf.json`.
const IDENTIFIER: &str = "dev.flymail.desktop";
/// A greeting is a token and a few words.
const MAX_LINE: u64 = 4096;
const GREETING: Duration = Duration::from_secs(10);

/// What `flymail-mcp` says first.
#[derive(Clone, Serialize, Deserialize)]
pub struct Hello {
    pub token: String,
}

impl std::fmt::Debug for Hello {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Hello(…)")
    }
}

/// What the app answers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Welcome {
    /// Why the agent may not come in; `None` if it may.
    pub refused: Option<String>,
}

/// The data folder of the app, without having the app.
pub fn data_dir() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("FLYMAIL_DATA_DIR") {
        return Some(dir.into());
    }
    let base = if cfg!(windows) {
        PathBuf::from(std::env::var_os("APPDATA")?)
    } else if cfg!(target_os = "macos") {
        PathBuf::from(std::env::var_os("HOME")?).join("Library/Application Support")
    } else {
        PathBuf::from(std::env::var_os("HOME")?).join(".local/share")
    };
    Some(base.join(IDENTIFIER))
}

/// Short name of a data folder: more copies of the app do not get in each other's way.
fn tag(data_dir: &Path) -> String {
    let hash = Sha256::digest(data_dir.to_string_lossy().as_bytes());
    hash.iter().take(8).fold(String::new(), |mut out, b| {
        use std::fmt::Write as _;
        let _ = write!(out, "{b:02x}");
        out
    })
}

async fn line<R: AsyncRead + Unpin>(from: &mut BufReader<R>) -> io::Result<String> {
    let mut text = String::new();
    let mut limited = from.take(MAX_LINE);
    let read = limited.read_line(&mut text);
    tokio::time::timeout(GREETING, read)
        .await
        .map_err(|_| io::ErrorKind::TimedOut)??;
    if text.ends_with('\n') {
        Ok(text)
    } else {
        Err(io::ErrorKind::UnexpectedEof.into())
    }
}

async fn say<W: AsyncWrite + Unpin>(to: &mut W, what: &impl Serialize) -> io::Result<()> {
    let mut text = serde_json::to_string(what)?;
    text.push('\n');
    to.write_all(text.as_bytes()).await?;
    to.flush().await
}

/// App side: reads who is there.
pub async fn read_hello<R: AsyncRead + Unpin>(from: &mut BufReader<R>) -> io::Result<Hello> {
    Ok(serde_json::from_str(&line(from).await?)?)
}

/// App side: lets it in, or says why not.
pub async fn answer<W: AsyncWrite + Unpin>(to: &mut W, refused: Option<&str>) -> io::Result<()> {
    let refused = refused.map(str::to_owned);
    say(to, &Welcome { refused }).await
}

/// Other side: presents the token. Returns why it was refused, if it was.
pub async fn greet<R, W>(
    from: &mut BufReader<R>,
    to: &mut W,
    token: String,
) -> io::Result<Option<String>>
where
    R: AsyncRead + Unpin,
    W: AsyncWrite + Unpin,
{
    say(to, &Hello { token }).await?;
    Ok(serde_json::from_str::<Welcome>(&line(from).await?)?.refused)
}
