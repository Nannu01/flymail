//! The text of a PDF, read in a process of its own: a broken or malicious file can stop that
//! one, never the app.

use std::io::{Read, Write};
use std::process::Stdio;
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// The app started with this only reads a PDF from its input and writes its text.
pub const FLAG: &str = "--pdf-text";
const PATIENCE: Duration = Duration::from_secs(20);
const MAX_TEXT: u64 = 8 * 1024 * 1024;

/// What that process does. Its exit code.
pub fn child() -> i32 {
    let mut data = Vec::new();
    if std::io::stdin().read_to_end(&mut data).is_err() {
        return 1;
    }
    match pdf_extract::extract_text_from_mem(&data) {
        Ok(text) => i32::from(std::io::stdout().write_all(text.as_bytes()).is_err()),
        Err(_) => 1,
    }
}

pub async fn text(pdf: &[u8]) -> Option<String> {
    let mut command = tokio::process::Command::new(std::env::current_exe().ok()?);
    command
        .arg(FLAG)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let mut process = command.spawn().ok()?;
    let mut input = process.stdin.take()?;
    let mut output = process.stdout.take()?.take(MAX_TEXT);
    let read = async {
        let mut out = Vec::new();
        let ((), read) = tokio::join!(
            async {
                let _ = input.write_all(pdf).await;
                drop(input);
            },
            output.read_to_end(&mut out)
        );
        read.ok()?;
        process.wait().await.ok()?.success().then_some(out)
    };
    let out = tokio::time::timeout(PATIENCE, read).await.ok()??;
    let text = String::from_utf8(out).ok()?;
    // The form feeds and the many empty lines between the pages say nothing.
    let lines: Vec<&str> = text.lines().map(str::trim_end).collect();
    Some(
        lines
            .chunk_by(|a, b| a.is_empty() == b.is_empty())
            .flat_map(|c| if c[0].is_empty() { &c[..1] } else { c })
            .copied()
            .collect::<Vec<_>>()
            .join("\n"),
    )
}
