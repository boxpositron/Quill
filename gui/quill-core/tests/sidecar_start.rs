//! `sidecar::ensure_started` against a stand-in sidecar: a shell script serving
//! `/health`, never the project's `api.py`. Its own test binary, because the
//! supervisor is configured through process-wide environment variables.

use std::os::unix::fs::PermissionsExt;
use std::time::Duration;

use quill_core::sidecar::{self, Supervisor};

const STAND_IN: &str = r#"#!/bin/sh
port=""
while [ $# -gt 0 ]; do
  case "$1" in --port) port="$2"; shift;; esac
  shift
done
exec python3 -I -c '
import http.server, sys
class Health(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        self.send_response(200 if self.path == "/health" else 404)
        self.end_headers()
    def log_message(self, *args):
        pass
http.server.HTTPServer(("127.0.0.1", int(sys.argv[1])), Health).serve_forever()
' "$port"
"#;

fn free_port() -> u16 {
    let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).expect("a free port");
    listener.local_addr().expect("its address").port()
}

#[tokio::test]
async fn ensure_started_starts_the_sidecar_once_adopts_it_after_and_shutdown_stops_it() {
    let dir = tempfile::tempdir().expect("temp dir");
    let script = dir.path().join("stand-in-sidecar");
    std::fs::write(&script, STAND_IN).expect("script");
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).expect("executable");
    let base = format!("http://127.0.0.1:{}", free_port());
    std::env::set_var("QUILL_API_URL", &base);
    std::env::set_var("QUILL_SIDECAR_BIN", &script);
    std::env::set_var("QUILL_PIPELINE_ROOT", dir.path());

    let supervisor = Supervisor::default();
    assert!(
        !sidecar::serving(&base).await,
        "nothing answers before the first call"
    );
    sidecar::ensure_started(&supervisor, dir.path())
        .await
        .expect("the stand-in starts");
    assert!(sidecar::serving(&base).await);
    assert_eq!(
        supervisor.running().await.as_deref(),
        Some(script.as_path())
    );

    sidecar::ensure_started(&supervisor, dir.path())
        .await
        .expect("a second call adopts it");
    assert_eq!(
        supervisor.running().await.as_deref(),
        Some(script.as_path()),
        "still the first child"
    );

    supervisor.shutdown().await;
    assert!(supervisor.running().await.is_none());
    let mut stopped = false;
    for _ in 0..40 {
        if !sidecar::serving(&base).await {
            stopped = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(stopped, "the port is released once the child is reaped");
    assert!(
        dir.path().join("database").is_dir(),
        "the app-data workspace is prepared as the packaged app's is"
    );
}
