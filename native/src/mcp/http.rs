//! The MCP server over streamable HTTP, on 127.0.0.1 only and behind a bearer token, for
//! agents that connect to a running kahku instead of starting `quill-native mcp` themselves.

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

use axum::extract::{Request, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use rmcp::transport::streamable_http_server::session::local::LocalSessionManager;
use rmcp::transport::streamable_http_server::{StreamableHttpServerConfig, StreamableHttpService};
use sqlx::SqlitePool;
use tokio_util::sync::CancellationToken;

use super::Kahku;

/// A running HTTP server. Dropping it stops the server and closes its sessions.
pub struct HttpHandle {
    addr: SocketAddr,
    stop: CancellationToken,
    runtime: Option<tokio::runtime::Runtime>,
}

impl HttpHandle {
    /// The port it listens on (the one asked for, or the one the system chose for port 0).
    pub fn port(&self) -> u16 {
        self.addr.port()
    }
}

impl Drop for HttpHandle {
    fn drop(&mut self) {
        self.stop.cancel();
        if let Some(runtime) = self.runtime.take() {
            runtime.shutdown_background();
        }
    }
}

/// Starts serving on `127.0.0.1:port` (port 0 lets the system choose), answering only
/// requests that carry `Authorization: Bearer <token>`. Fails when the port cannot be bound.
pub fn start_http(pool: SqlitePool, data_dir: PathBuf, port: u16, token: String) -> Result<HttpHandle, String> {
    let listener = std::net::TcpListener::bind(("127.0.0.1", port))
        .and_then(|l| l.set_nonblocking(true).map(|()| l))
        .map_err(|e| format!("could not listen on 127.0.0.1:{port}: {e}"))?;
    let addr = listener.local_addr().map_err(|e| e.to_string())?;
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .map_err(|e| format!("could not start the MCP runtime: {e}"))?;
    let listener = {
        let _in_runtime = runtime.enter();
        tokio::net::TcpListener::from_std(listener).map_err(|e| e.to_string())?
    };

    let stop = CancellationToken::new();
    let server = Kahku::new(pool, data_dir);
    let service = StreamableHttpService::new(
        move || Ok(server.clone()),
        Arc::new(LocalSessionManager::default()),
        StreamableHttpServerConfig::default().with_cancellation_token(stop.child_token()),
    );
    let router = axum::Router::new()
        .route_service("/mcp", service)
        .layer(middleware::from_fn_with_state(Arc::<str>::from(token), require_token));
    let shutdown = stop.clone().cancelled_owned();
    runtime.spawn(async move {
        if let Err(e) = axum::serve(listener, router).with_graceful_shutdown(shutdown).await {
            eprintln!("quill-native: the MCP server stopped: {e}");
        }
    });
    Ok(HttpHandle { addr, stop, runtime: Some(runtime) })
}

async fn require_token(State(token): State<Arc<str>>, request: Request, next: Next) -> Response {
    let given = request
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "));
    if given.is_some_and(|given| same(given.as_bytes(), token.as_bytes())) {
        return next.run(request).await;
    }
    let challenge = [(header::WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"))];
    (StatusCode::UNAUTHORIZED, challenge, "A bearer token is required.").into_response()
}

/// Compares without stopping at the first difference, so timing does not reveal the token.
fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |diff, (x, y)| diff | (x ^ y)) == 0
}
