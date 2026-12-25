use std::io;
use std::path::Path;

use interprocess::local_socket::tokio::prelude::*;
use interprocess::local_socket::{GenericNamespaced, ListenerOptions, Name};
use interprocess::os::windows::local_socket::ListenerOptionsExt as _;
use interprocess::os::windows::security_descriptor::SecurityDescriptor;
use widestring::u16cstr;

pub type Stream = LocalSocketStream;

fn name(data_dir: &Path) -> io::Result<Name<'static>> {
    format!("flymail-{}", super::tag(data_dir)).to_ns_name::<GenericNamespaced>()
}

/// Waits for `flymail-mcp`.
pub struct Listener {
    inner: LocalSocketListener,
}

impl std::fmt::Debug for Listener {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Listener")
    }
}

impl Listener {
    pub fn bind(data_dir: &Path) -> io::Result<Self> {
        // Full access to the owner and the system, nothing to anyone else. Without this the
        // default lets every user of the computer read from the pipe.
        let only_me = SecurityDescriptor::deserialize(u16cstr!("D:P(A;;GA;;;OW)(A;;GA;;;SY)"))?;
        let inner = ListenerOptions::new()
            .name(name(data_dir)?)
            .security_descriptor(only_me)
            .create_tokio()?;
        Ok(Self { inner })
    }

    pub async fn accept(&mut self) -> io::Result<Stream> {
        self.inner.accept().await
    }
}

pub async fn connect(data_dir: &Path) -> io::Result<Stream> {
    LocalSocketStream::connect(name(data_dir)?).await
}
