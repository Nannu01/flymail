//! The clients that come through `flymail-mcp` (stdio).

use std::io;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use flymail_link::{Listener, Stream, answer, read_hello};
use rmcp::ServiceExt;
use tokio::io::{BufReader, split};
use tokio_util::sync::{CancellationToken, DropGuard};

use crate::engine::{CHECK, Caller, Engine, Transport};
use crate::server::Server;

const REFUSED: &str = "Il token non è valido: creane uno nuovo in Flymail, in Impostazioni → \
                       Agenti, e aggiornalo nella configurazione del client";

/// Listens until the guard is dropped.
pub fn serve_local(engine: Arc<Engine>, data_dir: &Path) -> io::Result<DropGuard> {
    let mut listener = Listener::bind(data_dir)?;
    let stop = CancellationToken::new();
    let ended = stop.clone();
    tokio::spawn(async move {
        loop {
            let accepted = tokio::select! {
                a = listener.accept() => a,
                () = ended.cancelled() => return,
            };
            match accepted {
                Ok(stream) => {
                    let (engine, ended) = (engine.clone(), ended.clone());
                    tokio::spawn(async move {
                        tokio::select! {
                            done = talk(engine, stream) => if let Err(e) = done {
                                tracing::debug!(error = %e, "an agent left");
                            },
                            () = ended.cancelled() => {}
                        }
                    });
                }
                Err(e) => {
                    tracing::warn!(error = %e, "cannot accept an agent");
                    tokio::time::sleep(Duration::from_millis(500)).await;
                }
            }
        }
    });
    Ok(stop.drop_guard())
}

/// Counts a connection for as long as it lasts, however it ends.
struct Open {
    engine: Arc<Engine>,
    profile: i64,
}

impl Open {
    fn new(engine: &Arc<Engine>, profile: i64) -> Self {
        engine.connection(profile, true);
        Self {
            engine: engine.clone(),
            profile,
        }
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        self.engine.connection(self.profile, false);
    }
}

async fn talk(engine: Arc<Engine>, stream: Stream) -> io::Result<()> {
    let (from, mut to) = split(stream);
    let mut from = BufReader::new(from);
    let hello = read_hello(&mut from).await?;
    let caller = Caller::new(&hello.token, Transport::Stdio, None);
    let known = engine.profile(&caller).await.map_err(io::Error::other)?;
    let Some(profile) = known else {
        return answer(&mut to, Some(REFUSED)).await;
    };
    answer(&mut to, None).await?;

    let server = Server {
        engine: engine.clone(),
        caller: Some(caller),
    };
    let running = server.serve((from, to)).await.map_err(io::Error::other)?;
    let check = running
        .peer()
        .peer_info()
        .is_some_and(|i| i.client_info.name == CHECK);
    let _open = (!check).then(|| Open::new(&engine, profile.id));
    running.waiting().await.map_err(io::Error::other)?;
    Ok(())
}
