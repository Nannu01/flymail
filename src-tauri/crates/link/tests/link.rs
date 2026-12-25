//! The greeting over the real socket (or pipe) of the system.
#![allow(clippy::unwrap_used, reason = "tests")]

use flymail_link::{Listener, answer, connect, greet, read_hello};
use tokio::io::{AsyncReadExt, AsyncWriteExt, BufReader, split};

#[tokio::test]
async fn both_sides_meet() {
    let dir = tempfile::tempdir().unwrap();
    assert!(connect(dir.path()).await.is_err(), "nobody is listening");
    let mut listener = Listener::bind(dir.path()).unwrap();

    let app = tokio::spawn(async move {
        for refused in [Some("no"), None] {
            let (from, mut to) = split(listener.accept().await.unwrap());
            let mut from = BufReader::new(from);
            assert_eq!(read_hello(&mut from).await.unwrap().token, "fly_prova");
            answer(&mut to, refused).await.unwrap();
            if refused.is_none() {
                let mut said = [0; 5];
                from.read_exact(&mut said).await.unwrap();
                assert_eq!(&said, b"ciao\n", "what follows the greeting is not lost");
            }
        }
    });

    for refused in [Some("no".to_owned()), None] {
        let (from, mut to) = split(connect(dir.path()).await.unwrap());
        let mut from = BufReader::new(from);
        let got = greet(&mut from, &mut to, "fly_prova".into()).await;
        assert_eq!(got.unwrap(), refused);
        let _ = to.write_all(b"ciao\n").await;
        let _ = to.flush().await;
    }
    app.await.unwrap();
}

#[cfg(unix)]
#[tokio::test]
async fn only_the_user_can_open_it() {
    use std::os::unix::fs::PermissionsExt as _;
    let dir = tempfile::tempdir().unwrap();
    // Too long for a socket: it goes elsewhere.
    let deep = dir.path().join("a".repeat(120));
    let _long = Listener::bind(&deep).unwrap();
    connect(&deep).await.unwrap();

    let listener = Listener::bind(dir.path()).unwrap();
    let mode = |p: &std::path::Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
    let run = dir.path().join("run");
    if run.exists() {
        assert_eq!(mode(&run), 0o700);
        assert_eq!(mode(&run.join("mcp.sock")), 0o600);
        // A second start takes over what a crash left behind.
        drop(Listener::bind(dir.path()).unwrap());
    }
    drop(listener);
    assert!(!run.join("mcp.sock").exists());
}
