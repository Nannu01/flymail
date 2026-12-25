//! The program that MCP clients start (`docs/MCP.md` §3): it lets the client on its standard
//! input and output talk with the app, which it opens if needed. It decides nothing.

use std::io;
use std::path::Path;
use std::process::{Command, ExitCode, Stdio};
use std::time::{Duration, Instant};

use tokio::io::{AsyncWriteExt, BufReader, split};

/// How long to wait for the app to start.
const PATIENCE: Duration = Duration::from_secs(10);
const PAUSE: Duration = Duration::from_millis(200);
const LAST_ANSWERS: Duration = Duration::from_secs(2);

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    let code = match run().await {
        Ok(()) => 0,
        Err(e) => {
            // Clients show it in their logs.
            eprintln!("flymail-mcp: {e}");
            1
        }
    };
    // Reading the standard input may be stuck in a thread: do not wait for it.
    std::process::exit(code)
}

async fn run() -> Result<(), String> {
    let token = std::env::var("FLYMAIL_MCP_TOKEN")
        .ok()
        .map(|t| t.trim().to_owned())
        .filter(|t| !t.is_empty())
        .ok_or("FLYMAIL_MCP_TOKEN is missing: make a profile in Flymail, Settings > Agents")?;
    let dir = flymail_link::data_dir().ok_or("cannot find the data folder of Flymail")?;
    let stream = reach(&dir).await?;
    let (from, mut to) = split(stream);
    let mut from = BufReader::new(from);
    let refused = flymail_link::greet(&mut from, &mut to, token)
        .await
        .map_err(|e| format!("Flymail did not answer: {e}"))?;
    if let Some(why) = refused {
        return Err(why);
    }
    let sending = async {
        tokio::io::copy(&mut tokio::io::stdin(), &mut to).await?;
        to.shutdown().await
    };
    let mut out = tokio::io::stdout();
    let receiving = async {
        tokio::io::copy_buf(&mut from, &mut out).await?;
        io::Result::Ok(())
    };
    tokio::pin!(receiving);
    tokio::select! {
        done = sending => {
            done.map_err(|e| e.to_string())?;
            // The client is leaving: the last answers may still be on their way.
            let _ = tokio::time::timeout(LAST_ANSWERS, receiving).await;
            Ok(())
        }
        done = &mut receiving => {
            done.map_err(|e| e.to_string())?;
            Err("Flymail was closed".into())
        }
    }
}

/// The app, opened if it is not running.
async fn reach(dir: &Path) -> Result<flymail_link::Stream, String> {
    if let Ok(stream) = flymail_link::connect(dir).await {
        return Ok(stream);
    }
    open_app().map_err(|e| format!("cannot open Flymail: {e}"))?;
    let started = Instant::now();
    loop {
        tokio::time::sleep(PAUSE).await;
        match flymail_link::connect(dir).await {
            Ok(stream) => return Ok(stream),
            Err(e) if started.elapsed() > PATIENCE => {
                return Err(format!(
                    "Flymail is not running, and did not start in time: {e}"
                ));
            }
            Err(_) => {}
        }
    }
}

/// Opens the app without its window.
fn open_app() -> io::Result<()> {
    let me = std::env::current_exe()?;
    let name = if cfg!(windows) {
        "flymail.exe"
    } else {
        "flymail"
    };
    let app = me.with_file_name(name);
    let bundle = me
        .ancestors()
        .nth(3)
        .filter(|p| p.extension().is_some_and(|e| e == "app"));
    let mut command = match bundle {
        // As from the Finder, but behind the other windows.
        Some(bundle) if std::env::var_os("FLYMAIL_DATA_DIR").is_none() => {
            let mut c = Command::new("/usr/bin/open");
            c.arg("-g").arg("-j").arg(bundle).arg("--args");
            c
        }
        _ => Command::new(app),
    };
    command
        .arg("--background")
        .env_remove("FLYMAIL_MCP_TOKEN")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        command.creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP);
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt as _;
        // It must not end with the client.
        command.process_group(0);
    }
    command.spawn().map(|_| ())
}
