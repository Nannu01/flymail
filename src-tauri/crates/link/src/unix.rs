use std::io;
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::path::{Path, PathBuf};

use tokio::net::{UnixListener, UnixStream};

pub type Stream = UnixStream;

/// The longest path a socket can have on macOS is 103 bytes.
const MAX_PATH: usize = 100;

/// In the data folder, or in the user's temporary one if that path is too long.
fn socket(data_dir: &Path) -> PathBuf {
    let path = data_dir.join("run").join("mcp.sock");
    if path.as_os_str().len() <= MAX_PATH {
        return path;
    }
    std::env::temp_dir()
        .join(format!("flymail-{}", super::tag(data_dir)))
        .join("mcp.sock")
}

/// Waits for `flymail-mcp`. The socket goes away with it.
#[derive(Debug)]
pub struct Listener {
    inner: UnixListener,
    path: PathBuf,
}

impl Listener {
    pub fn bind(data_dir: &Path) -> io::Result<Self> {
        let path = socket(data_dir);
        if let Some(dir) = path.parent() {
            std::fs::DirBuilder::new()
                .recursive(true)
                .mode(0o700)
                .create(dir)?;
            // It may have been there already. If it belongs to someone else this fails.
            std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
        }
        // Left by a run that ended badly: only one copy of the app runs at a time.
        match std::fs::remove_file(&path) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
        let inner = UnixListener::bind(&path)?;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
        Ok(Self { inner, path })
    }

    pub async fn accept(&mut self) -> io::Result<Stream> {
        Ok(self.inner.accept().await?.0)
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

pub async fn connect(data_dir: &Path) -> io::Result<Stream> {
    UnixStream::connect(socket(data_dir)).await
}
