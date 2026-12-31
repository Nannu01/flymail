//! Connects the programs that use Flymail through MCP, without the user touching their files:
//! writes our entry in their configuration, starts them again, tries the connection
//! (`docs/MCP.md` §3).

use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use flymail_mcp_server::{CHECK, hash_token};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use specta::Type;
use tokio::io::{AsyncBufReadExt as _, AsyncWriteExt as _, BufReader};
use tokio::process::Command;

use crate::error::{CommandError, CommandResult, ErrorKind};

/// Our entry in the configuration of every client.
const ENTRY: &str = "flymail";
const TOKEN: &str = "FLYMAIL_MCP_TOKEN";
/// The app may have to start, and to read a large database.
const CHECK_TIMEOUT: Duration = Duration::from_secs(20);
const CLI_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum AgentClient {
    ClaudeDesktop,
    ClaudeCode,
}

impl AgentClient {
    pub const ALL: [Self; 2] = [Self::ClaudeDesktop, Self::ClaudeCode];
}

/// What a client starts to reach Flymail.
#[derive(Clone, PartialEq, Eq)]
pub struct Link {
    pub command: String,
    pub token: String,
}

impl std::fmt::Debug for Link {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Link({})", self.command)
    }
}

impl Link {
    /// To find whose token it is.
    pub fn hash(&self) -> String {
        hash_token(&self.token)
    }
}

fn failed(kind: ErrorKind, e: impl std::fmt::Display) -> CommandError {
    CommandError::new(kind, e.to_string())
}

fn home() -> PathBuf {
    let name = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    std::env::var_os(name).map_or_else(PathBuf::new, PathBuf::from)
}

/// Where Claude Desktop keeps its configuration. `FLYMAIL_CLAUDE_DIR` is for the tests.
fn desktop_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("FLYMAIL_CLAUDE_DIR") {
        return dir.into();
    }
    if cfg!(target_os = "macos") {
        return home().join("Library/Application Support/Claude");
    }
    // Installed from the Microsoft Store it lives in the folder of its package.
    let packaged = std::env::var_os("LOCALAPPDATA")
        .map(|d| PathBuf::from(d).join("Packages"))
        .and_then(|d| fs::read_dir(d).ok())
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .filter(|e| e.file_name().to_string_lossy().starts_with("Claude_"))
        .map(|e| e.path().join("LocalCache/Roaming/Claude"))
        .find(|d| d.is_dir());
    packaged.unwrap_or_else(|| {
        std::env::var_os("APPDATA").map_or_else(PathBuf::new, |d| PathBuf::from(d).join("Claude"))
    })
}

fn config_path(client: AgentClient) -> PathBuf {
    match client {
        AgentClient::ClaudeDesktop => desktop_dir().join("claude_desktop_config.json"),
        AgentClient::ClaudeCode => std::env::var_os("CLAUDE_CONFIG_DIR")
            .map_or_else(home, PathBuf::from)
            .join(".claude.json"),
    }
}

/// The `claude` command: an app opened from the Finder does not know the user's `PATH`.
pub fn claude_code() -> Option<PathBuf> {
    claude_codes(None).into_iter().next()
}

/// Every copy of it, the most likely first: an old one may have been left behind. `path` is
/// the user's own `PATH`, when it is known.
pub fn claude_codes(path: Option<&std::ffi::OsStr>) -> Vec<PathBuf> {
    let names: &[&str] = if cfg!(windows) {
        &["claude.exe", "claude.cmd"]
    } else {
        &["claude"]
    };
    let home = home();
    let mut dirs = vec![
        home.join(".local/bin"),
        home.join(".claude/local"),
        home.join(".npm-global/bin"),
        home.join(".bun/bin"),
        PathBuf::from("/opt/homebrew/bin"),
        PathBuf::from("/usr/local/bin"),
    ];
    if let Some(dir) = std::env::var_os("APPDATA") {
        dirs.push(PathBuf::from(dir).join("npm"));
    }
    if let Some(dir) = std::env::var_os("LOCALAPPDATA") {
        dirs.push(PathBuf::from(dir).join("Microsoft/WinGet/Links"));
    }
    for path in [path.map(ToOwned::to_owned), std::env::var_os("PATH")]
        .into_iter()
        .flatten()
    {
        dirs.extend(std::env::split_paths(&path));
    }
    let mut found: Vec<(PathBuf, PathBuf)> = Vec::new();
    for program in dirs
        .iter()
        .flat_map(|d| names.iter().map(move |n| d.join(n)))
    {
        // Links to the same program count once.
        if let Ok(real) = program.canonicalize()
            && real.is_file()
            && !found.iter().any(|(_, r)| *r == real)
        {
            found.push((program, real));
        }
    }
    found.into_iter().map(|(p, _)| p).collect()
}

pub fn installed(client: AgentClient) -> bool {
    match client {
        AgentClient::ClaudeDesktop => desktop_dir().is_dir(),
        AgentClient::ClaudeCode => claude_code().is_some(),
    }
}

/// The configuration, or an empty one if there is none yet.
fn read_config(path: &Path) -> io::Result<Map<String, Value>> {
    let text = match fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) if e.kind() == io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e),
    };
    // Some editors on Windows leave a mark at the start.
    let text = text.trim_start_matches('\u{feff}');
    if text.trim().is_empty() {
        return Ok(Map::new());
    }
    match serde_json::from_str(text) {
        Ok(Value::Object(map)) => Ok(map),
        Ok(_) => Err(io::Error::new(io::ErrorKind::InvalidData, "not an object")),
        Err(e) => Err(io::Error::new(io::ErrorKind::InvalidData, e)),
    }
}

/// Our entry, however it was written: by us, or by hand from the guide.
fn link_in(config: &Map<String, Value>) -> Option<Link> {
    let entry = config.get("mcpServers")?.get(ENTRY)?;
    if let Some(token) = entry.get("env").and_then(|e| e.get(TOKEN)) {
        return Some(Link {
            command: entry.get("command")?.as_str()?.to_owned(),
            token: token.as_str()?.trim().to_owned(),
        });
    }
    let header = entry.get("headers")?.get("Authorization")?.as_str()?;
    Some(Link {
        command: String::new(),
        token: header.strip_prefix("Bearer ")?.trim().to_owned(),
    })
}

/// How a client reaches Flymail now, if it does.
pub fn linked(client: AgentClient) -> Option<Link> {
    link_in(&read_config(&config_path(client)).ok()?)
}

/// Puts our entry in a configuration, or takes it out. The rest stays as it is.
fn with_link(
    mut config: Map<String, Value>,
    link: Option<&Link>,
) -> io::Result<Map<String, Value>> {
    let servers = config
        .entry("mcpServers")
        .or_insert_with(|| json!({}))
        .as_object_mut()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "mcpServers"))?;
    match link {
        Some(l) => {
            servers.insert(
                ENTRY.into(),
                json!({ "command": l.command, "env": { TOKEN: l.token } }),
            );
        }
        None => {
            servers.shift_remove(ENTRY);
        }
    }
    Ok(config)
}

/// Replaces the file in one go: a crash half way must not ruin the user's configuration.
fn write_config(path: &Path, config: &Map<String, Value>) -> io::Result<()> {
    let dir = path.parent().unwrap_or(Path::new("."));
    let mut file = tempfile::Builder::new()
        .prefix(".flymail-")
        .tempfile_in(dir)?;
    file.write_all(&serde_json::to_vec_pretty(config)?)?;
    file.write_all(b"\n")?;
    file.as_file().sync_all()?;
    // The file has a token now: only its owner reads it (temporary files are made so).
    file.persist(path).map_err(|e| e.error)?;
    Ok(())
}

fn change_desktop(link: Option<&Link>) -> CommandResult<()> {
    let path = config_path(AgentClient::ClaudeDesktop);
    // A link would be replaced with a plain file.
    let path = fs::canonicalize(&path).unwrap_or(path);
    let config = read_config(&path).and_then(|c| with_link(c, link));
    let config = config.map_err(|e| match e.kind() {
        io::ErrorKind::InvalidData => failed(ErrorKind::ClientConfigBroken, e),
        _ => failed(ErrorKind::ClientFailed, e),
    })?;
    write_config(&path, &config).map_err(|e| failed(ErrorKind::ClientFailed, e))
}

/// Runs `claude mcp …`.
async fn cli(args: &[&str]) -> CommandResult<bool> {
    let program = claude_code().ok_or_else(|| failed(ErrorKind::ClientMissing, "claude"))?;
    let mut command = Command::new(program);
    command
        .arg("mcp")
        .args(args)
        .current_dir(home())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    #[cfg(windows)]
    command.creation_flags(NO_WINDOW);
    let done = tokio::time::timeout(CLI_TIMEOUT, command.status()).await;
    match done {
        Ok(Ok(status)) => Ok(status.success()),
        Ok(Err(e)) => Err(failed(ErrorKind::ClientFailed, e)),
        Err(_) => Err(failed(ErrorKind::ClientFailed, "claude did not answer")),
    }
}

#[cfg(windows)]
pub const NO_WINDOW: u32 = 0x0800_0000;

/// Lets a client into Flymail.
pub async fn link(client: AgentClient, link: &Link) -> CommandResult<()> {
    if !installed(client) {
        return Err(failed(ErrorKind::ClientMissing, "not installed"));
    }
    match client {
        AgentClient::ClaudeDesktop => change_desktop(Some(link)),
        AgentClient::ClaudeCode => {
            // Its file is always in use: only its own command changes it safely.
            if linked(client).is_some() {
                cli(&["remove", "--scope", "user", ENTRY]).await?;
            }
            let token = format!("{TOKEN}={}", link.token);
            let args = [
                "add",
                "--scope",
                "user",
                ENTRY,
                "--env",
                &token,
                "--",
                &link.command,
            ];
            let added = cli(&args).await?;
            if added && linked(client).as_ref() == Some(link) {
                Ok(())
            } else {
                Err(failed(ErrorKind::ClientFailed, "claude mcp add failed"))
            }
        }
    }
}

/// Takes our entry out of a client.
pub async fn unlink(client: AgentClient) -> CommandResult<()> {
    match client {
        AgentClient::ClaudeDesktop => change_desktop(None),
        AgentClient::ClaudeCode => cli(&["remove", "--scope", "user", ENTRY]).await.map(|_| ()),
    }
}

/// Claude Desktop reads its configuration only when it starts.
#[cfg(target_os = "macos")]
mod desktop {
    use std::time::Duration;

    use objc2_app_kit::NSRunningApplication;
    use objc2_foundation::NSString;

    const BUNDLE: &str = "com.anthropic.claudefordesktop";
    const PAUSE: Duration = Duration::from_millis(200);
    /// It may ask the user about work in progress.
    const PATIENCE: u32 = 150;

    pub fn running() -> bool {
        !NSRunningApplication::runningApplicationsWithBundleIdentifier(&NSString::from_str(BUNDLE))
            .is_empty()
    }

    /// Asks it to quit, as from its menu. False if it is still open after a while.
    pub async fn quit() -> bool {
        for app in NSRunningApplication::runningApplicationsWithBundleIdentifier(
            &NSString::from_str(BUNDLE),
        ) {
            app.terminate();
        }
        for _ in 0..PATIENCE {
            if !running() {
                return true;
            }
            tokio::time::sleep(PAUSE).await;
        }
        false
    }

    pub async fn open() -> bool {
        tokio::process::Command::new("/usr/bin/open")
            .args(["-b", BUNDLE])
            .status()
            .await
            .is_ok_and(|s| s.success())
    }
}

/// Whether Claude Desktop is open; unknown on Windows.
#[allow(clippy::unnecessary_wraps, reason = "not known everywhere")]
pub fn desktop_running() -> Option<bool> {
    #[cfg(target_os = "macos")]
    return Some(desktop::running());
    #[cfg(not(target_os = "macos"))]
    None
}

/// Closes and opens Claude Desktop. While it closes it may write its configuration from memory:
/// our entry is checked in between.
#[cfg(target_os = "macos")]
pub async fn restart_desktop() -> CommandResult<()> {
    let before = linked(AgentClient::ClaudeDesktop);
    if !desktop::quit().await {
        return Err(failed(ErrorKind::ClientStillOpen, "Claude is still open"));
    }
    if before.is_some() && linked(AgentClient::ClaudeDesktop) != before {
        change_desktop(before.as_ref())?;
    }
    if desktop::open().await {
        Ok(())
    } else {
        Err(failed(ErrorKind::ClientFailed, "cannot open Claude"))
    }
}

/// On Windows closing its window leaves it running: only the user can quit it.
#[cfg(not(target_os = "macos"))]
#[allow(clippy::unused_async, reason = "as on macOS")]
pub async fn restart_desktop() -> CommandResult<()> {
    Err(failed(ErrorKind::ClientStillOpen, "quit it by hand"))
}

/// What a client would find.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct LinkCheck {
    pub tools: u32,
    /// Accounts the profile can see.
    pub accounts: u32,
}

/// Does what a client does: starts the program with the token, asks for the tools and calls
/// one. If this works, Flymail's side is all right.
pub async fn check(link: &Link) -> CommandResult<LinkCheck> {
    let mut command = Command::new(&link.command);
    command
        .env(TOKEN, &link.token)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    #[cfg(windows)]
    command.creation_flags(NO_WINDOW);
    let mut child = command
        .spawn()
        .map_err(|e| failed(ErrorKind::ClientFailed, e))?;
    let talked = tokio::time::timeout(CHECK_TIMEOUT, talk(&mut child)).await;
    match talked {
        Ok(Ok(found)) => Ok(found),
        Ok(Err(e)) => {
            // The program says why it gave up.
            let mut why = String::new();
            if let Some(err) = child.stderr.take() {
                let mut err = BufReader::new(err);
                let _ = tokio::time::timeout(Duration::from_secs(1), err.read_line(&mut why)).await;
            }
            let why = why.trim().trim_start_matches("flymail-mcp: ");
            Err(failed(
                ErrorKind::ClientFailed,
                if why.is_empty() {
                    e.to_string()
                } else {
                    why.to_owned()
                },
            ))
        }
        Err(_) => Err(failed(ErrorKind::ClientFailed, "no answer in time")),
    }
}

async fn talk(child: &mut tokio::process::Child) -> io::Result<LinkCheck> {
    let gone = || io::Error::new(io::ErrorKind::UnexpectedEof, "no answer");
    let mut to = child.stdin.take().ok_or_else(gone)?;
    let mut from = BufReader::new(child.stdout.take().ok_or_else(gone)?).lines();
    let mut ask = async |id: u32, method: &str, params: Value| -> io::Result<Value> {
        let call = json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params });
        to.write_all(format!("{call}\n").as_bytes()).await?;
        if id == 1 {
            let ready = json!({ "jsonrpc": "2.0", "method": "notifications/initialized" });
            to.write_all(format!("{ready}\n").as_bytes()).await?;
        }
        to.flush().await?;
        while let Some(line) = from.next_line().await? {
            let mut answer: Value = serde_json::from_str(&line)?;
            if answer["id"] == id {
                return match answer.get_mut("result") {
                    Some(result) => Ok(result.take()),
                    None => Err(io::Error::other(answer["error"]["message"].to_string())),
                };
            }
        }
        Err(gone())
    };
    let who = json!({ "name": CHECK, "version": env!("CARGO_PKG_VERSION") });
    ask(
        1,
        "initialize",
        json!({ "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": who }),
    )
    .await?;
    let tools = ask(2, "tools/list", json!({})).await?;
    let accounts = ask(
        3,
        "tools/call",
        json!({ "name": "list_accounts", "arguments": {} }),
    )
    .await?;
    let text = accounts["content"][0]["text"].as_str().unwrap_or_default();
    if accounts["isError"] == true {
        let e: Value = serde_json::from_str(text).unwrap_or_default();
        let message = e["error"]["message"].as_str().unwrap_or(text);
        return Err(io::Error::other(message.to_owned()));
    }
    let count = |v: &Value| {
        v.as_array()
            .map_or(0, |a| u32::try_from(a.len()).unwrap_or(0))
    };
    let listed: Value = serde_json::from_str(text).unwrap_or_default();
    Ok(LinkCheck {
        tools: count(&tools["tools"]),
        accounts: count(&listed["accounts"]),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn link() -> Link {
        Link {
            command: "/Applications/Flymail.app/Contents/MacOS/flymail-mcp".into(),
            token: "fly_prova".into(),
        }
    }

    #[test]
    fn the_rest_of_the_configuration_stays() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("claude_desktop_config.json");
        assert!(read_config(&path).unwrap().is_empty(), "no file yet");
        let before = "\u{feff}{\"preferences\":{\"z\":1,\"a\":2},\
                      \"mcpServers\":{\"spark\":{\"command\":\"x\"}}}";
        fs::write(&path, before).unwrap();
        let config = with_link(read_config(&path).unwrap(), Some(&link())).unwrap();
        write_config(&path, &config).unwrap();

        let after = read_config(&path).unwrap();
        assert_eq!(link_in(&after), Some(link()));
        assert_eq!(after["mcpServers"]["spark"]["command"], "x");
        let text = fs::read_to_string(&path).unwrap();
        assert!(
            text.find("preferences") < text.find("mcpServers")
                && text.find("\"z\"") < text.find("\"a\""),
            "in the order the user knows: {text}"
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o77, 0);
        }
        let without = with_link(after, None).unwrap();
        assert_eq!(link_in(&without), None);
        assert_eq!(without["mcpServers"]["spark"]["command"], "x");
        assert_eq!(
            fs::read_dir(dir.path()).unwrap().count(),
            1,
            "nothing left around"
        );
    }

    #[test]
    fn a_broken_configuration_is_not_touched() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("c.json");
        for broken in ["{ \"mcpServers\": ", "[]"] {
            fs::write(&path, broken).unwrap();
            assert_eq!(
                read_config(&path).unwrap_err().kind(),
                io::ErrorKind::InvalidData
            );
        }
        let wrong = json!({ "mcpServers": [] }).as_object().unwrap().clone();
        assert!(with_link(wrong, Some(&link())).is_err());
    }

    #[test]
    fn entries_written_by_hand_are_recognized() {
        let http = json!({ "mcpServers": { "flymail": {
            "type": "http", "url": "http://127.0.0.1:47833/mcp",
            "headers": { "Authorization": "Bearer fly_prova" }
        } } });
        let found = link_in(http.as_object().unwrap()).unwrap();
        assert_eq!(found.token, "fly_prova");
        assert_eq!(found.hash(), link().hash());
    }
}
