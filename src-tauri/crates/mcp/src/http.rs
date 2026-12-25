//! Streamable HTTP, on this computer only (`docs/SECURITY.md` §5.2).

use std::io;
use std::net::{Ipv4Addr, SocketAddr};
use std::sync::Arc;

use axum::Router;
use axum::extract::{Request, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use rmcp::transport::streamable_http_server::session::never::NeverSessionManager;
use rmcp::transport::streamable_http_server::{StreamableHttpServerConfig, StreamableHttpService};
use tokio::net::TcpListener;
use tokio_util::sync::{CancellationToken, DropGuard};

use crate::engine::{Caller, Engine, Transport};
use crate::server::Server;

const MAX_BODY: usize = 1024 * 1024;

/// Dropping it closes the port.
#[derive(Debug)]
pub struct HttpServer {
    pub address: SocketAddr,
    _running: DropGuard,
}

struct Door {
    engine: Arc<Engine>,
    port: u16,
}

/// Listens on `127.0.0.1` (never elsewhere) for the clients with a token.
pub async fn serve_http(engine: Arc<Engine>, port: u16) -> io::Result<HttpServer> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port)).await?;
    let address = listener.local_addr()?;
    let stop = CancellationToken::new();
    // Every request stands alone and brings its token: nothing to steal, nothing to lose when
    // the app restarts.
    let config = StreamableHttpServerConfig::default()
        .with_legacy_session_mode(false)
        .with_max_request_body_bytes(MAX_BODY)
        .enforce_origin_validation()
        .with_cancellation_token(stop.child_token());
    let server = Server {
        engine: engine.clone(),
        caller: None,
    };
    let mcp = StreamableHttpService::new(
        move || Ok(server.clone()),
        Arc::new(NeverSessionManager::default()),
        config,
    );
    let door = Arc::new(Door {
        engine,
        port: address.port(),
    });
    let app = Router::new()
        .nest_service("/mcp", mcp)
        .layer(middleware::from_fn_with_state(door, enter));
    let ended = stop.clone();
    tokio::spawn(async move {
        let run = axum::serve(listener, app).with_graceful_shutdown(ended.cancelled_owned());
        if let Err(e) = run.await {
            tracing::error!(error = %e, "the MCP server stopped");
        }
    });
    Ok(HttpServer {
        address,
        _running: stop.drop_guard(),
    })
}

fn text<'a>(headers: &'a HeaderMap, name: &header::HeaderName) -> Option<&'a str> {
    headers.get(name).and_then(|v| v.to_str().ok())
}

/// The checks before anything else. Web pages cannot come in: browsers always say the origin
/// of a page, and a name that points here (DNS rebinding) is not in the list.
async fn enter(State(door): State<Arc<Door>>, mut request: Request, next: Next) -> Response {
    let headers = request.headers();
    let ours = |host: &str| {
        host.rsplit_once(':').is_some_and(|(name, port)| {
            matches!(name, "127.0.0.1" | "localhost") && port == door.port.to_string()
        })
    };
    if headers.contains_key(header::ORIGIN) || !text(headers, &header::HOST).is_some_and(ours) {
        return (StatusCode::FORBIDDEN, "not from here").into_response();
    }
    let token = text(headers, &header::AUTHORIZATION)
        .and_then(|v| v.split_once(' '))
        .filter(|(scheme, _)| scheme.eq_ignore_ascii_case("bearer"))
        .map(|(_, token)| token.trim());
    let client = text(headers, &header::USER_AGENT).map(|u| u.chars().take(80).collect());
    let caller = token.map(|t| Caller::new(t, Transport::Http, client));
    let known = match &caller {
        Some(c) => door.engine.profile(c).await,
        None => Ok(None),
    };
    match (known, caller) {
        (Ok(Some(_)), Some(caller)) => {
            request.extensions_mut().insert(caller);
            next.run(request).await
        }
        (Ok(_), _) => (
            StatusCode::UNAUTHORIZED,
            [(header::WWW_AUTHENTICATE, "Bearer")],
            "a valid Flymail token is needed",
        )
            .into_response(),
        (Err(e), _) => {
            tracing::error!(error = %e, "cannot check a token");
            StatusCode::INTERNAL_SERVER_ERROR.into_response()
        }
    }
}
