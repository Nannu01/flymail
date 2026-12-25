//! Log files in the data folder: `logs/flymail.log` and up to six older ones, 5 MB each.
//!
//! They help to understand a problem after it happened. They hold account numbers, message
//! ids and error texts, never addresses, subjects, contents or secrets (`docs/SECURITY.md`).

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use tracing_subscriber::{EnvFilter, Registry, reload};

const MAX_BYTES: u64 = 5 * 1024 * 1024;
const FILES: u32 = 7;

#[derive(Debug)]
struct RotatingFile {
    dir: PathBuf,
    file: File,
    written: u64,
    max: u64,
}

impl RotatingFile {
    fn open(dir: &Path, max: u64) -> io::Result<Self> {
        fs::create_dir_all(dir)?;
        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(dir.join("flymail.log"))?;
        let written = file.metadata()?.len();
        Ok(Self {
            dir: dir.to_owned(),
            file,
            written,
            max,
        })
    }

    fn rotate(&mut self) -> io::Result<()> {
        let name = |n: u32| match n {
            0 => self.dir.join("flymail.log"),
            n => self.dir.join(format!("flymail.{n}.log")),
        };
        for n in (0..FILES - 1).rev() {
            if name(n).exists() {
                // Windows does not rename over an existing file.
                let _ = fs::remove_file(name(n + 1));
                fs::rename(name(n), name(n + 1))?;
            }
        }
        *self = Self::open(&self.dir.clone(), self.max)?;
        Ok(())
    }
}

impl Write for RotatingFile {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        // If the old file cannot be moved, keep writing to it.
        if self.written >= self.max && self.rotate().is_err() {
            self.written = 0;
        }
        let n = self.file.write(buf)?;
        self.written += n as u64;
        Ok(n)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}

const USUAL: &str = "info,tao=warn,wry=warn,rmcp=warn";
const DETAILED: &str = "info,flymail=debug,flymail_lib=debug,flymail_mail=debug,\
    flymail_calendar=debug,flymail_contacts=debug,flymail_mcp_server=debug,flymail_store=debug,\
    tao=warn,wry=warn";

static FILTER: OnceLock<reload::Handle<EnvFilter, Registry>> = OnceLock::new();

/// Tells more in the logs, or as much as usual (`FLYMAIL_LOG` wins over both).
pub fn detailed(on: bool) {
    if std::env::var_os("FLYMAIL_LOG").is_some() {
        return;
    }
    if let Some(filter) = FILTER.get() {
        let _ = filter.reload(EnvFilter::new(if on { DETAILED } else { USUAL }));
    }
}

/// Starts logging to standard output and, when the folder is writable, to files.
pub fn init(data_dir: &Path) {
    use tracing_subscriber::fmt;
    use tracing_subscriber::layer::SubscriberExt;
    use tracing_subscriber::util::SubscriberInitExt;

    let filter = EnvFilter::try_from_env("FLYMAIL_LOG").unwrap_or_else(|_| EnvFilter::new(USUAL));
    let (filter, handle) = reload::Layer::new(filter);
    let _ = FILTER.set(handle);
    let file = RotatingFile::open(&data_dir.join("logs"), MAX_BYTES).ok();
    let _ = tracing_subscriber::registry()
        .with(filter)
        .with(fmt::layer().with_target(false))
        .with(file.map(|f| {
            fmt::layer()
                .with_target(false)
                .with_ansi(false)
                .with_writer(Mutex::new(f))
        }))
        .try_init();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_a_bounded_number_of_files() {
        let dir = tempfile::tempdir().unwrap();
        let mut log = RotatingFile::open(dir.path(), 10).unwrap();
        for n in 0..30 {
            log.write_all(format!("line {n:06}\n").as_bytes()).unwrap();
        }
        let mut names: Vec<_> = fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        assert_eq!(names.len(), FILES as usize);
        let latest = fs::read_to_string(dir.path().join("flymail.log")).unwrap();
        assert_eq!(latest, "line 000029\n");
    }
}
