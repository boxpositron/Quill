//! OpenRouter OAuth PKCE.
//!
//! A reader connects their own OpenRouter account without registering a client
//! or sharing a secret with kahku. The verifier never leaves this process: the
//! system browser authorises, the loopback listener captures the one-time code,
//! and the exchange happens here. The resulting `sk-or-v1-…` key is written to
//! the OS credential store under the ordinary `openrouter` provider slot.

use std::time::Duration;

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use rand::RngCore;
use sha2::{Digest, Sha256};
use sqlx::SqlitePool;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use crate::error::{AppError, AppResult};
use crate::providers::{self, NewProvider, Protocol, Provider, ProviderPatch, Vendor};
use crate::secrets;

const PROVIDER_ID: &str = "openrouter";
const AUTH_URL: &str = "https://openrouter.ai/auth";
const EXCHANGE_URL: &str = "https://openrouter.ai/api/v1/auth/keys";
const CALLBACK_PATH: &str = "/openrouter/callback";
const TIMEOUT: Duration = Duration::from_secs(300);
const MAX_REQUEST_LINE: usize = 8192;
/// How long one connection may take to send its request line, so a stalled
/// connection cannot hold the listener for the rest of the sign-in.
const REQUEST_TIMEOUT: Duration = if cfg!(test) {
    Duration::from_secs(1)
} else {
    Duration::from_secs(10)
};

fn verifier() -> String {
    let mut bytes = [0u8; 32];
    rand::thread_rng().fill_bytes(&mut bytes);
    URL_SAFE_NO_PAD.encode(bytes)
}

fn challenge(verifier: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()))
}

fn auth_url(base: &str, callback: &str, challenge: &str, state: &str) -> AppResult<String> {
    let url = reqwest::Url::parse_with_params(
        base,
        &[
            ("callback_url", callback),
            ("code_challenge", challenge),
            ("code_challenge_method", "S256"),
            ("state", state),
            ("key_label", "kahku"),
        ],
    )
    .map_err(|error| {
        AppError::Other(format!("cannot build the OpenRouter sign-in URL: {error}"))
    })?;
    Ok(url.to_string())
}

/// Reads exactly one callback request and returns the authorization code.
async fn wait_for_code(listener: TcpListener, expected_state: &str) -> AppResult<String> {
    loop {
        let (mut stream, _) = listener
            .accept()
            .await
            .map_err(|error| AppError::Other(format!("the sign-in listener stopped: {error}")))?;
        let Ok(Some(target)) =
            tokio::time::timeout(REQUEST_TIMEOUT, read_request_target(&mut stream)).await
        else {
            continue;
        };
        let Ok(url) = reqwest::Url::parse(&format!("http://127.0.0.1{target}")) else {
            let _ = write_page(&mut stream, false, "That sign-in link was not understood.").await;
            continue;
        };
        if url.path() != CALLBACK_PATH {
            let _ = write_page(&mut stream, false, "That address is not a kahku sign-in.").await;
            continue;
        }

        let code = url
            .query_pairs()
            .find(|(key, _)| key == "code")
            .map(|(_, value)| value.to_string());
        let state = url
            .query_pairs()
            .find(|(key, _)| key == "state")
            .map(|(_, value)| value.to_string());
        let denial = url
            .query_pairs()
            .find(|(key, _)| key == "error")
            .map(|(_, value)| value.to_string());

        if let Some(denial) = denial {
            let _ = write_page(&mut stream, false, "OpenRouter sign-in was cancelled.").await;
            return Err(AppError::Other(format!(
                "OpenRouter sign-in was cancelled: {denial}"
            )));
        }
        // A browser or a health probe may open the callback without a code.
        // That is not the answer; keep waiting rather than ending the attempt.
        let Some(code) = code.filter(|value| !value.is_empty()) else {
            let _ = write_page(
                &mut stream,
                true,
                "Waiting for OpenRouter to finish authorizing kahku…",
            )
            .await;
            continue;
        };
        if state.as_deref() != Some(expected_state) {
            let _ = write_page(
                &mut stream,
                false,
                "That sign-in response did not match this request.",
            )
            .await;
            return Err(AppError::Other(
                "OpenRouter sign-in state did not match".into(),
            ));
        }
        let _ = write_page(
            &mut stream,
            true,
            "OpenRouter is connected. You can close this tab.",
        )
        .await;
        return Ok(code);
    }
}

/// Returns the target of the request line once all of it has arrived, however
/// many reads that takes. A connection that closes, fails or passes
/// `MAX_REQUEST_LINE` bytes before the line ends yields nothing, so a cut-off
/// callback is never taken for a complete one.
async fn read_request_target<R: AsyncRead + Unpin>(reader: &mut R) -> Option<String> {
    let mut line = Vec::new();
    let mut chunk = [0u8; 1024];
    loop {
        let read = reader.read(&mut chunk).await.ok()?;
        if read == 0 {
            return None;
        }
        let start = line.len();
        line.extend_from_slice(&chunk[..read]);
        if let Some(end) = line[start..].iter().position(|&byte| byte == b'\n') {
            line.truncate(start + end);
            break;
        }
        if line.len() > MAX_REQUEST_LINE {
            return None;
        }
    }
    if line.len() > MAX_REQUEST_LINE {
        return None;
    }
    let line = String::from_utf8_lossy(&line);
    Some(line.split_whitespace().nth(1).unwrap_or("").to_string())
}

async fn write_page(
    stream: &mut tokio::net::TcpStream,
    ok: bool,
    message: &str,
) -> std::io::Result<()> {
    let title = if ok { "Connected" } else { "Sign-in failed" };
    let body = format!(
        "<!doctype html><meta charset=\"utf-8\"><title>{title} · kahku</title>\
         <body style=\"font:16px system-ui;padding:48px;background:#f9f9f9;color:#111\">\
         <h1 style=\"font-size:22px;margin:0 0 8px\">{title}</h1><p>{message}</p>\
         <script>setTimeout(()=>window.close(),1200)</script></body>"
    );
    let response = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        body.len(),
        body
    );
    stream.write_all(response.as_bytes()).await?;
    stream.shutdown().await
}

async fn exchange(url: &str, code: &str, verifier: &str) -> AppResult<String> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(30))
        .build()
        .map_err(|error| AppError::Other(format!("cannot build the OpenRouter client: {error}")))?;
    let response = client
        .post(url)
        .json(&serde_json::json!({
            "code": code,
            "code_verifier": verifier,
            "code_challenge_method": "S256",
        }))
        .send()
        .await
        .map_err(|error| AppError::Other(format!("could not reach OpenRouter: {error}")))?;
    let status = response.status();
    let body: serde_json::Value = response.json().await.unwrap_or(serde_json::Value::Null);
    if !status.is_success() {
        let reason = body
            .get("error")
            .and_then(|value| value.as_str())
            .unwrap_or("OpenRouter rejected the authorization code");
        return Err(AppError::Other(format!("{reason} (HTTP {status})")));
    }
    body.get("key")
        .and_then(|value| value.as_str())
        .map(str::trim)
        .filter(|key| !key.is_empty())
        .map(str::to_string)
        .ok_or_else(|| AppError::Other("OpenRouter returned no API key".into()))
}

async fn ensure_provider(pool: &SqlitePool) -> AppResult<Provider> {
    if let Some(provider) = providers::list(pool)
        .await?
        .into_iter()
        .find(|provider| provider.id == PROVIDER_ID)
    {
        if provider.base_url.trim().is_empty() || provider.default_model.trim().is_empty() {
            return providers::update(
                pool,
                ProviderPatch {
                    id: PROVIDER_ID.into(),
                    base_url: Some("https://openrouter.ai/api/v1".into()),
                    default_model: Some(if provider.default_model.trim().is_empty() {
                        "openrouter/auto".into()
                    } else {
                        provider.default_model
                    }),
                    ..ProviderPatch::default()
                },
            )
            .await;
        }
        return Ok(provider);
    }
    providers::create(
        pool,
        NewProvider {
            id: PROVIDER_ID.into(),
            label: Some("OpenRouter".into()),
            vendor: Some(Vendor::Compatible),
            protocol: Some(Protocol::OpenaiChat),
            base_url: Some("https://openrouter.ai/api/v1".into()),
            default_model: Some("openrouter/auto".into()),
            models: Some(Vec::new()),
            ..NewProvider::default()
        },
    )
    .await
}

/// Runs the whole browser flow and returns the provider ready for inference.
/// `open_url` shows the sign-in page in the system browser.
pub async fn connect(
    pool: &SqlitePool,
    open_url: impl FnOnce(&str) -> Result<(), String>,
) -> AppResult<Provider> {
    connect_to(pool, open_url, AUTH_URL, EXCHANGE_URL).await
}

async fn connect_to(
    pool: &SqlitePool,
    open_url: impl FnOnce(&str) -> Result<(), String>,
    auth_base: &str,
    exchange_url: &str,
) -> AppResult<Provider> {
    let listener = TcpListener::bind(("127.0.0.1", 0))
        .await
        .map_err(|error| AppError::Other(format!("cannot open the sign-in listener: {error}")))?;
    let port = listener
        .local_addr()
        .map_err(|error| AppError::Other(format!("cannot read the sign-in port: {error}")))?
        .port();
    let callback = format!("http://127.0.0.1:{port}{CALLBACK_PATH}");
    let verifier = verifier();
    let challenge = challenge(&verifier);
    let state = uuid::Uuid::new_v4().to_string();
    let url = auth_url(auth_base, &callback, &challenge, &state)?;
    open_url(&url)
        .map_err(|error| AppError::Other(format!("could not open the browser: {error}")))?;

    let code = tokio::time::timeout(TIMEOUT, wait_for_code(listener, &state))
        .await
        .map_err(|_| AppError::Other("OpenRouter sign-in timed out".into()))??;
    let key = exchange(exchange_url, &code, &verifier).await?;

    secrets::set(pool, PROVIDER_ID, &key).await?;
    providers::mark_key_user_owned(pool, PROVIDER_ID).await?;
    let provider = ensure_provider(pool).await?;
    let active = providers::set_active(pool, PROVIDER_ID).await?;
    // `set_active` returns the row it activated; keep the provider shape the
    // caller expects even if a future version stops returning it.
    Ok(if active.id == PROVIDER_ID {
        active
    } else {
        provider
    })
}

pub async fn disconnect(pool: &SqlitePool) -> AppResult<()> {
    secrets::delete(pool, PROVIDER_ID).await?;
    providers::clear_key_source(pool, PROVIDER_ID).await
}

#[cfg(test)]
mod tests {
    use super::{
        challenge, connect_to, read_request_target, verifier, wait_for_code, CALLBACK_PATH,
        MAX_REQUEST_LINE, PROVIDER_ID,
    };
    use crate::{providers, secrets};
    use sqlx::SqlitePool;
    use std::collections::VecDeque;
    use std::pin::Pin;
    use std::task::{Context, Poll};
    use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt, ReadBuf};
    use tokio::net::{TcpListener, TcpStream};

    /// A connection that hands over its bytes one chunk per read, then ends.
    struct Chunks(VecDeque<Vec<u8>>);

    impl AsyncRead for Chunks {
        fn poll_read(
            mut self: Pin<&mut Self>,
            _: &mut Context<'_>,
            buf: &mut ReadBuf<'_>,
        ) -> Poll<std::io::Result<()>> {
            if let Some(mut chunk) = self.0.pop_front() {
                let take = chunk.len().min(buf.remaining());
                buf.put_slice(&chunk[..take]);
                if take < chunk.len() {
                    self.0.push_front(chunk.split_off(take));
                }
            }
            Poll::Ready(Ok(()))
        }
    }

    fn chunks(parts: &[&str]) -> Chunks {
        Chunks(parts.iter().map(|part| part.as_bytes().to_vec()).collect())
    }

    #[tokio::test]
    async fn a_complete_request_line_is_read() {
        let mut reader = chunks(&[
            "GET /openrouter/callback?code=one-time&state=abc HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n",
        ]);
        assert_eq!(
            read_request_target(&mut reader).await.as_deref(),
            Some("/openrouter/callback?code=one-time&state=abc")
        );
    }

    #[tokio::test]
    async fn a_request_line_split_across_reads_is_read_whole() {
        let mut reader = chunks(&[
            "GET /openrouter/callback?co",
            "de=one-ti",
            "me&sta",
            "te=abc HTTP/1.1\r",
            "\nHost: 127.0.0.1\r\n\r\n",
        ]);
        assert_eq!(
            read_request_target(&mut reader).await.as_deref(),
            Some("/openrouter/callback?code=one-time&state=abc")
        );
    }

    #[tokio::test]
    async fn a_request_line_cut_off_by_the_connection_closing_yields_nothing() {
        let mut reader = chunks(&["GET /openrouter/callback?state=abc&", "code=one-ti"]);
        assert_eq!(read_request_target(&mut reader).await, None);
    }

    #[tokio::test]
    async fn an_oversized_request_line_yields_nothing() {
        let filler = "x".repeat(1024);
        let mut parts = vec!["GET /openrouter/callback?state=abc&code="];
        parts.extend(std::iter::repeat_n(
            filler.as_str(),
            MAX_REQUEST_LINE / 1024 + 1,
        ));
        parts.push(" HTTP/1.1\r\n\r\n");
        assert_eq!(read_request_target(&mut chunks(&parts)).await, None);
    }

    #[tokio::test]
    async fn stalled_and_truncated_connections_do_not_end_the_wait() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.expect("bind");
        let address = listener.local_addr().expect("addr");
        // Queued in this order, so the listener meets them in this order.
        let _stalled = TcpStream::connect(address).await.expect("connect");
        let mut truncated = TcpStream::connect(address).await.expect("connect");
        truncated
            .write_all(b"GET /openrouter/callback?state=abc&code=one-ti")
            .await
            .expect("write");
        truncated.shutdown().await.expect("shutdown");
        let mut browser = TcpStream::connect(address).await.expect("connect");
        browser
            .write_all(b"GET /openrouter/callback?state=abc&code=one-time HTTP/1.1\r\n\r\n")
            .await
            .expect("write");

        let code = tokio::time::timeout(
            std::time::Duration::from_secs(10),
            wait_for_code(listener, "abc"),
        )
        .await
        .expect("the valid callback was reached")
        .expect("code");
        assert_eq!(code, "one-time");
        let mut page = String::new();
        browser.read_to_string(&mut page).await.expect("page");
        assert!(
            page.starts_with("HTTP/1.1 200 OK") && page.contains("OpenRouter is connected"),
            "{page}"
        );
    }

    async fn test_pool() -> SqlitePool {
        let options = sqlx::sqlite::SqliteConnectOptions::new()
            .filename(":memory:")
            .create_if_missing(true);
        let pool = sqlx::sqlite::SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(options)
            .await
            .expect("open in-memory database");
        sqlx::migrate!("../src-tauri/migrations")
            .run(&pool)
            .await
            .expect("migrations");
        pool
    }

    /// A stand-in for OpenRouter's key exchange: one request, checked, answered with a key.
    async fn fake_exchange() -> (String, tokio::task::JoinHandle<String>) {
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .expect("bind");
        let url = format!(
            "http://{}/api/v1/auth/keys",
            listener.local_addr().expect("addr")
        );
        let served = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.expect("accept");
            let mut request = vec![0u8; 8192];
            let read = stream.read(&mut request).await.expect("read");
            let request = String::from_utf8_lossy(&request[..read]).to_string();
            let body = r#"{"key":"sk-or-v1-fake"}"#;
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            stream.write_all(response.as_bytes()).await.expect("write");
            request
        });
        (url, served)
    }

    #[tokio::test]
    async fn signing_in_stores_the_key_and_activates_openrouter() {
        let pool = test_pool().await;
        let (exchange_url, served) = fake_exchange().await;
        let opened = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
        let seen = opened.clone();
        let browser = move |url: &str| {
            *seen.lock().expect("lock") = url.to_string();
            let page = reqwest::Url::parse(url).map_err(|e| e.to_string())?;
            let param = |k: &str| {
                page.query_pairs()
                    .find(|(key, _)| key == k)
                    .map(|(_, v)| v.to_string())
            };
            let callback = param("callback_url").ok_or("no callback")?;
            let state = param("state").ok_or("no state")?;
            // The browser comes back to the loopback listener with the one-time code.
            tokio::spawn(async move {
                let _ = reqwest::get(format!("{callback}?code=one-time&state={state}")).await;
            });
            Ok(())
        };
        let provider = connect_to(
            &pool,
            browser,
            "https://openrouter.test/auth",
            &exchange_url,
        )
        .await
        .expect("signed in");
        assert_eq!(
            (provider.id.as_str(), provider.is_active),
            (PROVIDER_ID, true)
        );
        assert_eq!(provider.base_url, "https://openrouter.ai/api/v1");
        // The mock keyring keeps no value between entries, so the stored key shows as its record.
        let stored = secrets::status(&pool, PROVIDER_ID).await.expect("status");
        assert!(
            stored.updated_at.is_some(),
            "the key was written to the keyring"
        );

        let opened = opened.lock().expect("lock").clone();
        assert!(
            opened.starts_with("https://openrouter.test/auth?"),
            "{opened}"
        );
        assert!(
            opened.contains("code_challenge_method=S256")
                && opened.contains(&urlencode(CALLBACK_PATH)),
            "{opened}"
        );
        let request = served.await.expect("served");
        assert!(
            request.contains("\"code\":\"one-time\"") && request.contains("code_verifier"),
            "{request}"
        );

        super::disconnect(&pool).await.expect("disconnect");
        let removed = secrets::status(&pool, PROVIDER_ID).await.expect("status");
        assert!(
            removed.updated_at.is_none(),
            "disconnecting removes the key"
        );
        assert!(
            providers::list(&pool)
                .await
                .expect("list")
                .iter()
                .any(|p| p.id == PROVIDER_ID),
            "the row stays for a reconnect"
        );
    }

    fn urlencode(path: &str) -> String {
        path.replace('/', "%2F")
    }

    #[test]
    fn the_verifier_is_pkce_sized_and_url_safe() {
        let value = verifier();
        assert!((43..=128).contains(&value.len()));
        assert!(value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_'));
    }

    #[test]
    fn the_challenge_is_deterministic_and_distinct_from_the_verifier() {
        let value = verifier();
        let first = challenge(&value);
        assert_eq!(first, challenge(&value));
        assert_ne!(first, value);
        assert_eq!(first.len(), 43);
    }
}
