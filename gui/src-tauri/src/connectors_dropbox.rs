//! Dropbox connector OAuth 2.0 (PKCE + refresh tokens).
//!
//! kahku is a desktop public client, so authorization uses Dropbox's code flow
//! with PKCE (`S256`) and `token_access_type=offline`. The system browser
//! authorizes the app; a loopback listener captures the one-time code; the
//! code exchange and every token refresh happen in this process. The app key
//! comes from `QUILL_DROPBOX_APP_KEY` (never hard-coded). Tokens are written to
//! the OS credential store through `crate::secrets` under the connector-scoped
//! slot `"dropbox"` and are never returned to the frontend.
//!
//! Dropbox requires the exact loopback redirect URI to be registered in the
//! Developer Console, so unlike a dynamic-port listener the callback uses a
//! fixed loopback port by default (`http://127.0.0.1:53682/dropbox/callback`),
//! overridable with `QUILL_DROPBOX_REDIRECT_URI`.

use std::time::Duration;

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use chrono::Utc;
use rand::RngCore;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sqlx::SqlitePool;
use tauri::State;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use crate::error::{AppError, AppResult};
use crate::secrets;

/// Connector-scoped credential slot under `crate::secrets`.
const CONNECTOR_ID: &str = "dropbox";

pub const APP_KEY_ENV: &str = "QUILL_DROPBOX_APP_KEY";
pub const APP_SECRET_ENV: &str = "QUILL_DROPBOX_APP_SECRET";
pub const REDIRECT_URI_ENV: &str = "QUILL_DROPBOX_REDIRECT_URI";
pub const DEFAULT_REDIRECT_URI: &str = "http://127.0.0.1:53682/dropbox/callback";

const AUTH_URL: &str = "https://www.dropbox.com/oauth2/authorize";
const TOKEN_URL: &str = "https://api.dropboxapi.com/oauth2/token";
const ACCOUNT_URL: &str = "https://api.dropboxapi.com/2/users/get_current_account";

const CALLBACK_TIMEOUT: Duration = Duration::from_secs(300);
const HTTP_TIMEOUT: Duration = Duration::from_secs(30);
const REFRESH_SKEW_SECONDS: i64 = 60;

// ---------------------------------------------------------------------------
// Configuration and PKCE helpers
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
struct DropboxConfig {
    app_key: String,
    app_secret: Option<String>,
    redirect_uri: String,
}

impl DropboxConfig {
    fn from_env() -> AppResult<Self> {
        let app_key = env_nonempty(APP_KEY_ENV).ok_or_else(|| {
            AppError::Other(format!(
                "Dropbox is not configured. Set {APP_KEY_ENV} to your Dropbox app key \
                 (Dropbox Developer Console → your app → Settings → App key) and restart kahku."
            ))
        })?;
        let app_secret = env_nonempty(APP_SECRET_ENV);
        let redirect_uri =
            env_nonempty(REDIRECT_URI_ENV).unwrap_or_else(|| DEFAULT_REDIRECT_URI.to_string());
        RedirectConfig::parse(&redirect_uri)?;
        Ok(Self {
            app_key,
            app_secret,
            redirect_uri,
        })
    }

    fn redirect(&self) -> AppResult<RedirectConfig> {
        RedirectConfig::parse(&self.redirect_uri)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct RedirectConfig {
    /// Exact URI sent as `redirect_uri`; must match the Developer Console entry.
    uri: String,
    bind_host: String,
    port: u16,
    path: String,
}

impl RedirectConfig {
    fn parse(uri: &str) -> AppResult<Self> {
        let trimmed = uri.trim();
        let parsed = reqwest::Url::parse(trimmed).map_err(|error| {
            AppError::Other(format!(
                "the Dropbox redirect URI {trimmed:?} is not a valid URL: {error}"
            ))
        })?;
        if parsed.scheme() != "http" {
            return Err(AppError::Other(format!(
                "the Dropbox redirect URI must use http:// on a loopback address because kahku \
                 listens locally without TLS (got {:?})",
                parsed.scheme()
            )));
        }
        if !parsed.username().is_empty() || parsed.password().is_some() {
            return Err(AppError::Other(
                "the Dropbox redirect URI must not include a username or password".into(),
            ));
        }
        if parsed.query().is_some() || parsed.fragment().is_some() {
            return Err(AppError::Other(
                "the Dropbox redirect URI must not include a query string or fragment".into(),
            ));
        }
        let host = parsed.host_str().unwrap_or_default();
        let bind_host = match host {
            "127.0.0.1" | "localhost" => "127.0.0.1",
            other => {
                return Err(AppError::Other(format!(
                    "the Dropbox redirect URI must point at 127.0.0.1 or localhost \
                     (got {other:?})"
                )))
            }
        };
        let port = parsed.port().ok_or_else(|| {
            AppError::Other(
                "the Dropbox redirect URI must include an explicit loopback port, for example \
                 http://127.0.0.1:53682/dropbox/callback"
                    .into(),
            )
        })?;
        let path = parsed.path().to_string();
        if !path.starts_with('/') {
            return Err(AppError::Other(
                "the Dropbox redirect URI must include a path beginning with '/'".into(),
            ));
        }
        Ok(Self {
            uri: trimmed.to_string(),
            bind_host: bind_host.to_string(),
            port,
            path,
        })
    }
}

fn env_nonempty(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

/// Generates a PKCE verifier permitted by Dropbox: 43 URL-safe characters.
fn verifier() -> String {
    let mut bytes = [0u8; 32];
    rand::thread_rng().fill_bytes(&mut bytes);
    URL_SAFE_NO_PAD.encode(bytes)
}

fn challenge(verifier: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()))
}

fn state_token() -> String {
    let mut bytes = [0u8; 24];
    rand::thread_rng().fill_bytes(&mut bytes);
    URL_SAFE_NO_PAD.encode(bytes)
}

fn auth_url(
    client_id: &str,
    redirect_uri: &str,
    challenge: &str,
    state: &str,
) -> AppResult<String> {
    let url = reqwest::Url::parse_with_params(
        AUTH_URL,
        &[
            ("client_id", client_id),
            ("response_type", "code"),
            ("redirect_uri", redirect_uri),
            ("token_access_type", "offline"),
            ("code_challenge", challenge),
            ("code_challenge_method", "S256"),
            ("state", state),
        ],
    )
    .map_err(|error| AppError::Other(format!("cannot build the Dropbox sign-in URL: {error}")))?;
    Ok(url.to_string())
}

fn code_exchange_form(
    code: &str,
    verifier: &str,
    config: &DropboxConfig,
) -> Vec<(&'static str, String)> {
    let mut form = vec![
        ("code", code.to_string()),
        ("grant_type", "authorization_code".to_string()),
        ("redirect_uri", config.redirect_uri.clone()),
        ("code_verifier", verifier.to_string()),
        ("client_id", config.app_key.clone()),
    ];
    if let Some(secret) = &config.app_secret {
        form.push(("client_secret", secret.clone()));
    }
    form
}

fn refresh_form(refresh_token: &str, config: &DropboxConfig) -> Vec<(&'static str, String)> {
    let mut form = vec![
        ("grant_type", "refresh_token".to_string()),
        ("refresh_token", refresh_token.to_string()),
        ("client_id", config.app_key.clone()),
    ];
    if let Some(secret) = &config.app_secret {
        form.push(("client_secret", secret.clone()));
    }
    form
}

// ---------------------------------------------------------------------------
// Credential shape and parsing
// ---------------------------------------------------------------------------

/// What `GET /oauth2/token` returned, normalised with an absolute expiry.
#[derive(Debug, Clone, PartialEq, Eq)]
struct TokenGrant {
    access_token: String,
    refresh_token: Option<String>,
    token_type: Option<String>,
    scope: Option<String>,
    account_id: Option<String>,
    expires_at: Option<i64>,
}

/// The JSON blob stored in the OS credential vault under `provider:dropbox`.
/// Never serialized to the frontend; only the public summary is.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
struct StoredCredential {
    access_token: String,
    #[serde(default)]
    refresh_token: Option<String>,
    /// Unix seconds. `None` means Dropbox did not report an expiry (legacy
    /// long-lived token); such a token is used until the API rejects it.
    #[serde(default)]
    expires_at: Option<i64>,
    #[serde(default)]
    token_type: Option<String>,
    #[serde(default)]
    scope: Option<String>,
    #[serde(default)]
    account_id: Option<String>,
    #[serde(default)]
    account_name: Option<String>,
    #[serde(default)]
    email: Option<String>,
    #[serde(default)]
    obtained_at: Option<i64>,
    #[serde(default)]
    last_refreshed_at: Option<i64>,
}

impl StoredCredential {
    fn with_grant(mut self, grant: TokenGrant, now: i64) -> Self {
        self.access_token = grant.access_token;
        if grant.refresh_token.is_some() {
            self.refresh_token = grant.refresh_token;
        }
        self.expires_at = grant.expires_at;
        if grant.token_type.is_some() {
            self.token_type = grant.token_type;
        }
        if grant.scope.is_some() {
            self.scope = grant.scope;
        }
        if self.account_id.is_none() && grant.account_id.is_some() {
            self.account_id = grant.account_id;
        }
        self.last_refreshed_at = Some(now);
        self
    }
}

fn needs_refresh(credential: &StoredCredential, now: i64) -> bool {
    match credential.expires_at {
        Some(expires_at) => now >= expires_at.saturating_sub(REFRESH_SKEW_SECONDS),
        None => false,
    }
}

fn nonempty_string(value: Option<&serde_json::Value>) -> Option<String> {
    value
        .and_then(|value| value.as_str())
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}

fn parse_token_json(value: &serde_json::Value, now: i64) -> AppResult<TokenGrant> {
    let access_token = nonempty_string(value.get("access_token"))
        .ok_or_else(|| AppError::Other("Dropbox returned no access token".into()))?;
    let expires_in = value
        .get("expires_in")
        .and_then(|value| value.as_i64())
        .filter(|seconds| *seconds > 0);
    Ok(TokenGrant {
        access_token,
        refresh_token: nonempty_string(value.get("refresh_token")),
        token_type: nonempty_string(value.get("token_type")),
        scope: nonempty_string(value.get("scope")),
        account_id: nonempty_string(value.get("account_id")),
        expires_at: expires_in.map(|seconds| now.saturating_add(seconds)),
    })
}

fn parse_token_body(body: &str, now: i64) -> AppResult<TokenGrant> {
    let value: serde_json::Value = serde_json::from_str(body).map_err(|error| {
        AppError::Other(format!(
            "Dropbox returned a token response that was not JSON: {error}"
        ))
    })?;
    parse_token_json(&value, now)
}

/// Pulls a human-readable reason out of Dropbox's error bodies (JSON or text).
fn parse_error_reason(body: &str, fallback: &str) -> String {
    if let Ok(value) = serde_json::from_str::<serde_json::Value>(body) {
        for key in ["error_description", "error_summary", "error"] {
            if let Some(entry) = value.get(key) {
                if let Some(text) = entry.as_str() {
                    let trimmed = text.trim();
                    if !trimmed.is_empty() {
                        return trimmed.to_string();
                    }
                }
                if let Some(tag) = entry.get(".tag").and_then(|tag| tag.as_str()) {
                    if !tag.trim().is_empty() {
                        return tag.trim().to_string();
                    }
                }
            }
        }
    }
    let trimmed = body.trim();
    if trimmed.is_empty() {
        fallback.to_string()
    } else {
        trimmed.chars().take(300).collect()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
struct DropboxProfile {
    account_id: String,
    display_name: String,
    email: Option<String>,
}

fn parse_profile(value: &serde_json::Value) -> AppResult<DropboxProfile> {
    if value.get("disabled").and_then(|value| value.as_bool()) == Some(true) {
        return Err(AppError::Other("this Dropbox account is disabled".into()));
    }
    let account_id = nonempty_string(value.get("account_id"))
        .ok_or_else(|| AppError::Other("Dropbox returned an account profile without an id".into()))?;
    let email = nonempty_string(value.get("email"));
    let display_name = nonempty_string(value.pointer("/name/display_name"))
        .or_else(|| nonempty_string(value.pointer("/name/familiar_name")))
        .or_else(|| nonempty_string(value.pointer("/name/given_name")))
        .or_else(|| email.clone())
        .unwrap_or_else(|| "Dropbox account".to_string());
    Ok(DropboxProfile {
        account_id,
        display_name,
        email,
    })
}

// ---------------------------------------------------------------------------
// Public frontend shapes
// ---------------------------------------------------------------------------

/// Public connector status. Tokens never cross this boundary.
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DropboxStatus {
    pub connected: bool,
    pub account_id: Option<String>,
    pub account_name: Option<String>,
    pub email: Option<String>,
    pub updated_at: Option<String>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DropboxTestResult {
    pub ok: bool,
    pub message: String,
    pub account_name: Option<String>,
    pub email: Option<String>,
    pub checked_at: String,
}

impl DropboxTestResult {
    fn failed(message: impl Into<String>) -> Self {
        Self {
            ok: false,
            message: message.into(),
            account_name: None,
            email: None,
            checked_at: Utc::now().to_rfc3339(),
        }
    }
}

// ---------------------------------------------------------------------------
// Credential storage
// ---------------------------------------------------------------------------

async fn read_credential(pool: &SqlitePool) -> AppResult<Option<StoredCredential>> {
    let meta = secrets::status(pool, CONNECTOR_ID).await?;
    if !meta.has_credential {
        return Ok(None);
    }
    let raw = secrets::read_for_job(CONNECTOR_ID)
        .await
        .map_err(|error| {
            AppError::Keyring(format!(
                "could not read the stored Dropbox credential: {error}"
            ))
        })?;
    let credential: StoredCredential = serde_json::from_str(&raw).map_err(|error| {
        AppError::Other(format!(
            "the stored Dropbox credential could not be read ({error}); \
             disconnect and reconnect Dropbox"
        ))
    })?;
    if credential.access_token.trim().is_empty() {
        return Err(AppError::Other(
            "the stored Dropbox credential has no access token; disconnect and reconnect Dropbox"
                .into(),
        ));
    }
    Ok(Some(credential))
}

async fn save_credential(
    pool: &SqlitePool,
    credential: &StoredCredential,
) -> AppResult<Option<String>> {
    let raw = serde_json::to_string(credential).map_err(|error| {
        AppError::Other(format!(
            "could not serialize the Dropbox credential: {error}"
        ))
    })?;
    let status = secrets::set(pool, CONNECTOR_ID, &raw).await?;
    Ok(status.updated_at)
}

// ---------------------------------------------------------------------------
// HTTP calls
// ---------------------------------------------------------------------------

fn http_client() -> AppResult<reqwest::Client> {
    reqwest::Client::builder()
        .timeout(HTTP_TIMEOUT)
        .user_agent(format!("kahku/{}", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|error| AppError::Other(format!("cannot build the Dropbox client: {error}")))
}

async fn post_token(
    client: &reqwest::Client,
    params: &[(&str, String)],
    now: i64,
) -> AppResult<TokenGrant> {
    let response = client
        .post(TOKEN_URL)
        .form(params)
        .send()
        .await
        .map_err(|error| AppError::Other(format!("could not reach Dropbox: {error}")))?;
    let status = response.status();
    let body = response.text().await.unwrap_or_default();
    if !status.is_success() {
        let reason = parse_error_reason(&body, "Dropbox rejected the token request");
        return Err(AppError::Other(format!(
            "Dropbox token request failed: {reason} (HTTP {status})"
        )));
    }
    parse_token_body(&body, now)
}

async fn exchange_code(
    client: &reqwest::Client,
    code: &str,
    verifier: &str,
    config: &DropboxConfig,
    now: i64,
) -> AppResult<TokenGrant> {
    let form = code_exchange_form(code, verifier, config);
    post_token(client, &form, now).await
}

async fn refresh_credential(
    client: &reqwest::Client,
    config: &DropboxConfig,
    credential: &StoredCredential,
    now: i64,
) -> AppResult<StoredCredential> {
    let refresh_token = credential
        .refresh_token
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| {
            AppError::Other(
                "Dropbox access expired and no refresh token is stored; reconnect Dropbox".into(),
            )
        })?;
    let form = refresh_form(refresh_token, config);
    let grant = post_token(client, &form, now)
        .await
        .map_err(|error| AppError::Other(format!("Dropbox token refresh failed: {error}")))?;
    Ok(credential.clone().with_grant(grant, now))
}

enum ProfileFailure {
    Unauthorized(String),
    Failed(String),
}

impl ProfileFailure {
    fn message(&self) -> &str {
        match self {
            ProfileFailure::Unauthorized(reason) | ProfileFailure::Failed(reason) => reason,
        }
    }
}

async fn fetch_profile(
    client: &reqwest::Client,
    access_token: &str,
) -> Result<DropboxProfile, ProfileFailure> {
    // Dropbox's RPC endpoints expect JSON; `null` is the body for a no-argument
    // endpoint like get_current_account.
    let response = client
        .post(ACCOUNT_URL)
        .bearer_auth(access_token)
        .header("Content-Type", "application/json")
        .body("null")
        .send()
        .await
        .map_err(|error| {
            ProfileFailure::Failed(format!("could not reach Dropbox: {error}"))
        })?;
    let status = response.status();
    let body = response.text().await.unwrap_or_default();
    if status == reqwest::StatusCode::UNAUTHORIZED {
        let reason = parse_error_reason(&body, "access token rejected");
        return Err(ProfileFailure::Unauthorized(reason));
    }
    if !status.is_success() {
        let reason = parse_error_reason(&body, "Dropbox rejected the account request");
        return Err(ProfileFailure::Failed(format!(
            "{reason} (HTTP {status})"
        )));
    }
    let value: serde_json::Value = serde_json::from_str(&body).map_err(|error| {
        ProfileFailure::Failed(format!(
            "Dropbox returned a profile that was not JSON: {error}"
        ))
    })?;
    parse_profile(&value).map_err(|error| ProfileFailure::Failed(error.to_string()))
}

// ---------------------------------------------------------------------------
// Loopback OAuth listener
// ---------------------------------------------------------------------------

fn escape_html(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len());
    for character in value.chars() {
        match character {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&#39;"),
            other => escaped.push(other),
        }
    }
    escaped
}

async fn write_page(
    stream: &mut tokio::net::TcpStream,
    ok: bool,
    message: &str,
) -> std::io::Result<()> {
    let title = if ok {
        "Dropbox connected"
    } else {
        "Dropbox sign-in failed"
    };
    let safe_title = escape_html(title);
    let safe_message = escape_html(message);
    let body = format!(
        "<!doctype html><html lang=\"en\"><meta charset=\"utf-8\">\
         <meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\
         <title>{safe_title} · kahku</title>\
         <body style=\"margin:0;min-height:100vh;display:grid;place-items:center;\
         font:16px/1.5 Inter,system-ui,-apple-system,sans-serif;\
         background:#f7f4ee;color:#161616\">\
         <main style=\"max-width:420px;padding:32px;\">\
         <div style=\"font:600 12px/1.2 'Funnel Display',Inter,system-ui,sans-serif;\
         letter-spacing:.08em;text-transform:uppercase;color:#6b6b6b;margin-bottom:12px\">kahku</div>\
         <h1 style=\"font-size:24px;line-height:1.2;margin:0 0 12px\">{safe_title}</h1>\
         <p style=\"margin:0;color:#444\">{safe_message}</p>\
         <script>setTimeout(()=>window.close(),1200)</script></main></body></html>"
    );
    let response = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\n\
         Cache-Control: no-store\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        body.len(),
        body
    );
    stream.write_all(response.as_bytes()).await?;
    stream.shutdown().await
}

/// Reads callback requests until an authorization code arrives (or a denial
/// or state mismatch ends the attempt).
async fn wait_for_code(
    listener: TcpListener,
    expected_state: &str,
    callback_path: &str,
) -> AppResult<String> {
    loop {
        let (mut stream, _) = listener
            .accept()
            .await
            .map_err(|error| {
                AppError::Other(format!("the Dropbox sign-in listener stopped: {error}"))
            })?;
        let mut buffer = vec![0u8; 8192];
        let read = stream.read(&mut buffer).await.unwrap_or(0);
        let request = String::from_utf8_lossy(&buffer[..read]);
        let target = request
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .unwrap_or("");
        let Ok(url) = reqwest::Url::parse(&format!("http://127.0.0.1{target}")) else {
            let _ = write_page(
                &mut stream,
                false,
                "That sign-in link was not understood. Return to kahku and try again.",
            )
            .await;
            continue;
        };
        if url.path() != callback_path {
            let _ = write_page(
                &mut stream,
                false,
                "That address is not a kahku Dropbox sign-in callback.",
            )
            .await;
            continue;
        }

        let mut code: Option<String> = None;
        let mut state: Option<String> = None;
        let mut error: Option<String> = None;
        let mut error_description: Option<String> = None;
        for (key, value) in url.query_pairs() {
            match key.as_ref() {
                "code" => code = Some(value.into_owned()),
                "state" => state = Some(value.into_owned()),
                "error" => error = Some(value.into_owned()),
                "error_description" => error_description = Some(value.into_owned()),
                _ => {}
            }
        }

        // Browsers and health probes may hit the callback without an OAuth
        // response. Keep waiting rather than aborting the attempt.
        if code.is_none() && error.is_none() {
            let _ = write_page(
                &mut stream,
                true,
                "Waiting for Dropbox to finish authorizing kahku…",
            )
            .await;
            continue;
        }

        if let Some(denial) = error {
            if let Some(returned_state) = state.as_deref() {
                if returned_state != expected_state {
                    let _ = write_page(
                        &mut stream,
                        false,
                        "That sign-in response did not match this request. Return to kahku and try again.",
                    )
                    .await;
                    return Err(AppError::Other(
                        "Dropbox sign-in state did not match".into(),
                    ));
                }
            }
            let detail = error_description
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(|description| format!("{denial} ({description})"))
                .unwrap_or(denial);
            let _ = write_page(
                &mut stream,
                false,
                &format!("Dropbox sign-in was not completed: {detail}"),
            )
            .await;
            return Err(AppError::Other(format!(
                "Dropbox sign-in was not completed: {detail}"
            )));
        }

        let code = code.filter(|value| !value.is_empty());
        let Some(code) = code else {
            let _ = write_page(
                &mut stream,
                true,
                "Waiting for Dropbox to finish authorizing kahku…",
            )
            .await;
            continue;
        };
        if state.as_deref() != Some(expected_state) {
            let _ = write_page(
                &mut stream,
                false,
                "That sign-in response did not match this request. Return to kahku and try again.",
            )
            .await;
            return Err(AppError::Other(
                "Dropbox sign-in state did not match".into(),
            ));
        }
        let _ = write_page(
            &mut stream,
            true,
            "Dropbox is connected. You can close this tab and return to kahku.",
        )
        .await;
        return Ok(code);
    }
}

// ---------------------------------------------------------------------------
// Core operations
// ---------------------------------------------------------------------------

pub async fn status(pool: &SqlitePool) -> AppResult<DropboxStatus> {
    let meta = secrets::status(pool, CONNECTOR_ID).await?;
    if !meta.has_credential {
        return Ok(DropboxStatus {
            connected: false,
            updated_at: meta.updated_at,
            ..DropboxStatus::default()
        });
    }
    match read_credential(pool).await {
        Ok(Some(credential)) => Ok(DropboxStatus {
            connected: true,
            account_id: credential.account_id,
            account_name: credential.account_name,
            email: credential.email,
            updated_at: meta.updated_at,
            error: None,
        }),
        Ok(None) => Ok(DropboxStatus {
            connected: false,
            updated_at: meta.updated_at,
            ..DropboxStatus::default()
        }),
        Err(error) => Ok(DropboxStatus {
            connected: false,
            updated_at: meta.updated_at,
            error: Some(error.to_string()),
            ..DropboxStatus::default()
        }),
    }
}

pub async fn connect(_app: &tauri::AppHandle, pool: &SqlitePool) -> AppResult<DropboxStatus> {
    let config = DropboxConfig::from_env()?;
    let redirect = config.redirect()?;
    let listener = TcpListener::bind((redirect.bind_host.as_str(), redirect.port))
        .await
        .map_err(|error| {
            AppError::Other(format!(
                "cannot open the Dropbox sign-in listener on {}:{}: {error}. \
                 Free that port, or set {REDIRECT_URI_ENV} to another loopback redirect URI \
                 registered in your Dropbox app.",
                redirect.bind_host, redirect.port
            ))
        })?;
    let bound_port = listener
        .local_addr()
        .map_err(|error| {
            AppError::Other(format!(
                "cannot read the Dropbox sign-in listener port: {error}"
            ))
        })?
        .port();
    if bound_port != redirect.port {
        return Err(AppError::Other(format!(
            "the Dropbox sign-in listener bound port {bound_port} instead of {}",
            redirect.port
        )));
    }

    let verifier = verifier();
    let challenge = challenge(&verifier);
    let state = state_token();
    let url = auth_url(
        &config.app_key,
        &redirect.uri,
        &challenge,
        &state,
    )?;
    tauri_plugin_opener::open_url(url, None::<&str>)
        .map_err(|error| AppError::Other(format!("could not open the browser: {error}")))?;

    let code = tokio::time::timeout(
        CALLBACK_TIMEOUT,
        wait_for_code(listener, &state, &redirect.path),
    )
    .await
    .map_err(|_| AppError::Other("Dropbox sign-in timed out; try connecting again".into()))??;

    let client = http_client()?;
    let now = Utc::now().timestamp();
    let grant = exchange_code(&client, &code, &verifier, &config, now).await?;
    let profile = fetch_profile(&client, &grant.access_token)
        .await
        .map_err(|failure| {
            AppError::Other(format!(
                "Dropbox authorized kahku, but the account could not be verified: {}. \
                 Check that the Dropbox app has the account_info.read permission and try again.",
                failure.message()
            ))
        })?;

    let credential = StoredCredential {
        access_token: grant.access_token,
        refresh_token: grant.refresh_token,
        expires_at: grant.expires_at,
        token_type: grant.token_type,
        scope: grant.scope,
        account_id: Some(profile.account_id.clone()),
        account_name: Some(profile.display_name.clone()),
        email: profile.email.clone(),
        obtained_at: Some(now),
        last_refreshed_at: None,
    };
    let updated_at = save_credential(pool, &credential).await?;

    Ok(DropboxStatus {
        connected: true,
        account_id: Some(profile.account_id),
        account_name: Some(profile.display_name),
        email: profile.email,
        updated_at,
        error: None,
    })
}

pub async fn disconnect(pool: &SqlitePool) -> AppResult<()> {
    secrets::delete(pool, CONNECTOR_ID).await
}

pub async fn test_connection(pool: &SqlitePool) -> AppResult<DropboxTestResult> {
    let mut credential = match read_credential(pool).await {
        Ok(Some(credential)) => credential,
        Ok(None) => {
            return Ok(DropboxTestResult::failed(
                "Dropbox is not connected. Connect Dropbox first.",
            ))
        }
        Err(error) => {
            return Ok(DropboxTestResult::failed(format!(
                "The stored Dropbox credential could not be read: {error}. \
                 Disconnect and reconnect Dropbox."
            )))
        }
    };
    let client = http_client()?;
    let config = DropboxConfig::from_env().ok();
    let now = Utc::now().timestamp();
    let mut refreshed = false;

    if needs_refresh(&credential, now) {
        let Some(config) = config.as_ref() else {
            return Ok(DropboxTestResult::failed(format!(
                "Dropbox access expired and {APP_KEY_ENV} is not set, so kahku cannot refresh it. \
                 Set {APP_KEY_ENV} and restart kahku, or reconnect Dropbox."
            )));
        };
        match refresh_credential(&client, config, &credential, now).await {
            Ok(updated) => {
                if let Err(error) = save_credential(pool, &updated).await {
                    return Err(error);
                }
                credential = updated;
                refreshed = true;
            }
            Err(error) => {
                return Ok(DropboxTestResult::failed(format!(
                    "Dropbox access expired and could not be refreshed: {error}. \
                     Reconnect Dropbox."
                )))
            }
        }
    }

    let mut profile_result = fetch_profile(&client, &credential.access_token).await;
    if let Err(ProfileFailure::Unauthorized(reason)) = &profile_result {
        if !refreshed && credential.refresh_token.is_some() {
            let Some(config) = config.as_ref() else {
                return Ok(DropboxTestResult::failed(format!(
                    "Dropbox rejected the stored token ({reason}) and {APP_KEY_ENV} is not set, \
                     so kahku cannot refresh it. Set {APP_KEY_ENV} and restart kahku, or \
                     reconnect Dropbox."
                )));
            };
            match refresh_credential(&client, config, &credential, now).await {
                Ok(updated) => {
                    if let Err(error) = save_credential(pool, &updated).await {
                        return Err(error);
                    }
                    credential = updated;
                    profile_result = fetch_profile(&client, &credential.access_token).await;
                }
                Err(error) => {
                    return Ok(DropboxTestResult::failed(format!(
                        "Dropbox rejected the stored token ({reason}) and it could not be \
                         refreshed: {error}. Reconnect Dropbox."
                    )))
                }
            }
        }
    }

    let profile = match profile_result {
        Ok(profile) => profile,
        Err(ProfileFailure::Unauthorized(reason)) => {
            return Ok(DropboxTestResult::failed(format!(
                "Dropbox rejected the stored token ({reason}). Reconnect Dropbox."
            )))
        }
        Err(failure) => {
            return Ok(DropboxTestResult::failed(format!(
                "Dropbox connection test failed: {}",
                failure.message()
            )))
        }
    };

    credential.account_id = Some(profile.account_id.clone());
    credential.account_name = Some(profile.display_name.clone());
    credential.email = profile.email.clone();
    save_credential(pool, &credential).await?;

    Ok(DropboxTestResult {
        ok: true,
        message: format!("Connection OK · {}", profile.display_name),
        account_name: Some(profile.display_name),
        email: profile.email,
        checked_at: Utc::now().to_rfc3339(),
    })
}

// ---------------------------------------------------------------------------
// Tauri commands
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn connector_dropbox_status(
    state: State<'_, crate::AppState>,
) -> AppResult<DropboxStatus> {
    status(&state.pool).await
}

#[tauri::command]
pub async fn connector_dropbox_connect(
    app: tauri::AppHandle,
    state: State<'_, crate::AppState>,
) -> AppResult<DropboxStatus> {
    connect(&app, &state.pool).await
}

#[tauri::command]
pub async fn connector_dropbox_disconnect(
    state: State<'_, crate::AppState>,
) -> AppResult<()> {
    disconnect(&state.pool).await
}

#[tauri::command]
pub async fn connector_dropbox_test(
    state: State<'_, crate::AppState>,
) -> AppResult<DropboxTestResult> {
    test_connection(&state.pool).await
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    fn config(secret: Option<&str>) -> DropboxConfig {
        DropboxConfig {
            app_key: "test-app-key".into(),
            app_secret: secret.map(str::to_string),
            redirect_uri: DEFAULT_REDIRECT_URI.into(),
        }
    }

    fn credential(expires_at: Option<i64>) -> StoredCredential {
        StoredCredential {
            access_token: "sl.test-access".into(),
            refresh_token: Some("refresh-token".into()),
            expires_at,
            token_type: Some("bearer".into()),
            scope: Some("account_info.read".into()),
            account_id: Some("dbid:abc".into()),
            account_name: Some("Mara Lee".into()),
            email: Some("mara@example.com".into()),
            obtained_at: Some(1_000),
            last_refreshed_at: None,
        }
    }

    #[test]
    fn the_verifier_and_state_are_pkce_sized_and_url_safe() {
        let value = verifier();
        assert!((43..=128).contains(&value.len()));
        assert!(value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_'));
        let state = state_token();
        assert!(state.len() >= 32);
        assert_ne!(state, state_token());
    }

    #[test]
    fn the_challenge_matches_the_rfc7636_s256_example() {
        let value = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        assert_eq!(
            challenge(value),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
        assert_eq!(challenge(value).len(), 43);
    }

    #[test]
    fn the_authorization_url_requests_code_pkce_and_offline_access() {
        let url = auth_url(
            "my-app-key",
            "http://127.0.0.1:53682/dropbox/callback",
            "my-challenge",
            "my-state",
        )
        .unwrap();
        let parsed = reqwest::Url::parse(&url).unwrap();
        assert_eq!(parsed.scheme(), "https");
        assert_eq!(parsed.host_str(), Some("www.dropbox.com"));
        assert_eq!(parsed.path(), "/oauth2/authorize");
        let pairs: HashMap<String, String> = parsed.query_pairs().into_owned().collect();
        assert_eq!(pairs.get("client_id").map(String::as_str), Some("my-app-key"));
        assert_eq!(pairs.get("response_type").map(String::as_str), Some("code"));
        assert_eq!(
            pairs.get("redirect_uri").map(String::as_str),
            Some("http://127.0.0.1:53682/dropbox/callback")
        );
        assert_eq!(
            pairs.get("token_access_type").map(String::as_str),
            Some("offline")
        );
        assert_eq!(
            pairs.get("code_challenge").map(String::as_str),
            Some("my-challenge")
        );
        assert_eq!(
            pairs.get("code_challenge_method").map(String::as_str),
            Some("S256")
        );
        assert_eq!(pairs.get("state").map(String::as_str), Some("my-state"));
        assert!(!pairs.contains_key("client_secret"));
        assert!(!pairs.contains_key("scope"));
    }

    #[test]
    fn the_code_exchange_form_uses_pkce_without_a_secret_by_default() {
        let form = code_exchange_form("auth-code", "verifier-value", &config(None));
        let pairs: HashMap<&str, &str> = form
            .iter()
            .map(|(key, value)| (*key, value.as_str()))
            .collect();
        assert_eq!(pairs.get("code"), Some(&"auth-code"));
        assert_eq!(pairs.get("grant_type"), Some(&"authorization_code"));
        assert_eq!(
            pairs.get("redirect_uri"),
            Some(&"http://127.0.0.1:53682/dropbox/callback")
        );
        assert_eq!(pairs.get("code_verifier"), Some(&"verifier-value"));
        assert_eq!(pairs.get("client_id"), Some(&"test-app-key"));
        assert!(!pairs.contains_key("client_secret"));
    }

    #[test]
    fn configured_secrets_are_included_in_token_requests() {
        let exchange = code_exchange_form("auth-code", "verifier-value", &config(Some("app-secret")));
        assert!(exchange
            .iter()
            .any(|(key, value)| *key == "client_secret" && value == "app-secret"));
        let refresh = refresh_form("refresh-value", &config(Some("app-secret")));
        assert!(refresh
            .iter()
            .any(|(key, value)| *key == "client_secret" && value == "app-secret"));
    }

    #[test]
    fn the_refresh_form_uses_the_refresh_token_grant() {
        let form = refresh_form("refresh-value", &config(None));
        let pairs: HashMap<&str, &str> = form
            .iter()
            .map(|(key, value)| (*key, value.as_str()))
            .collect();
        assert_eq!(pairs.get("grant_type"), Some(&"refresh_token"));
        assert_eq!(pairs.get("refresh_token"), Some(&"refresh-value"));
        assert_eq!(pairs.get("client_id"), Some(&"test-app-key"));
        assert!(!pairs.contains_key("code"));
        assert!(!pairs.contains_key("client_secret"));
    }

    #[test]
    fn an_offline_token_response_parses_tokens_and_expiry() {
        let value = serde_json::json!({
            "access_token": "sl.access",
            "expires_in": 14400,
            "token_type": "bearer",
            "scope": "account_info.read files.content.read",
            "refresh_token": "nBiM85-refresh",
            "account_id": "dbid:AAH4f99",
            "uid": "12345"
        });
        let grant = parse_token_json(&value, 1_000).unwrap();
        assert_eq!(grant.access_token, "sl.access");
        assert_eq!(grant.refresh_token.as_deref(), Some("nBiM85-refresh"));
        assert_eq!(grant.expires_at, Some(15_400));
        assert_eq!(grant.token_type.as_deref(), Some("bearer"));
        assert_eq!(
            grant.scope.as_deref(),
            Some("account_info.read files.content.read")
        );
        assert_eq!(grant.account_id.as_deref(), Some("dbid:AAH4f99"));
    }

    #[test]
    fn a_legacy_long_lived_token_without_expiry_is_accepted() {
        let value = serde_json::json!({
            "access_token": "legacy-token",
            "token_type": "bearer",
            "account_id": "dbid:legacy"
        });
        let grant = parse_token_json(&value, 1_000).unwrap();
        assert_eq!(grant.access_token, "legacy-token");
        assert_eq!(grant.refresh_token, None);
        assert_eq!(grant.expires_at, None);
    }

    #[test]
    fn a_token_response_without_an_access_token_is_rejected() {
        let value = serde_json::json!({ "expires_in": 14400 });
        assert!(parse_token_json(&value, 1_000).is_err());
        let blank = serde_json::json!({ "access_token": "   " });
        assert!(parse_token_json(&blank, 1_000).is_err());
        assert!(parse_token_body("not json", 1_000).is_err());
    }

    #[test]
    fn token_errors_prefer_the_description_then_summary_then_plain_text() {
        let described = serde_json::json!({
            "error": "invalid_grant",
            "error_description": "code has expired",
            "error_summary": "invalid_grant/..."
        });
        assert_eq!(
            parse_error_reason(&described.to_string(), "fallback"),
            "code has expired"
        );
        let summarized = serde_json::json!({
            "error_summary": "missing_scope/..",
            "error": { ".tag": "missing_scope" }
        });
        assert_eq!(
            parse_error_reason(&summarized.to_string(), "fallback"),
            "missing_scope/.."
        );
        assert_eq!(parse_error_reason("Bad Request", "fallback"), "Bad Request");
        assert_eq!(parse_error_reason("   ", "fallback"), "fallback");
    }

    #[test]
    fn expiry_uses_a_refresh_skew_and_honours_unknown_expiry() {
        let expiring = credential(Some(1_000));
        assert!(!needs_refresh(&expiring, 900));
        assert!(!needs_refresh(&expiring, 939));
        assert!(needs_refresh(&expiring, 940));
        assert!(needs_refresh(&expiring, 1_000));
        assert!(needs_refresh(&expiring, 5_000));
        let no_expiry = credential(None);
        assert!(!needs_refresh(&no_expiry, 9_999_999));
    }

    #[test]
    fn refreshing_preserves_the_refresh_token_and_updates_expiry() {
        let old = credential(Some(1_000));
        let grant = TokenGrant {
            access_token: "sl.new-access".into(),
            refresh_token: None,
            token_type: Some("bearer".into()),
            scope: None,
            account_id: None,
            expires_at: Some(15_400),
        };
        let updated = old.with_grant(grant, 2_000);
        assert_eq!(updated.access_token, "sl.new-access");
        assert_eq!(updated.refresh_token.as_deref(), Some("refresh-token"));
        assert_eq!(updated.expires_at, Some(15_400));
        assert_eq!(updated.last_refreshed_at, Some(2_000));
        assert_eq!(updated.account_id.as_deref(), Some("dbid:abc"));
        assert_eq!(updated.account_name.as_deref(), Some("Mara Lee"));
        assert_eq!(updated.scope.as_deref(), Some("account_info.read"));
    }

    #[test]
    fn profile_parsing_reads_name_email_and_account_id() {
        let value = serde_json::json!({
            "account_id": "dbid:AAH4f99",
            "disabled": false,
            "email": "franz@dropbox.com",
            "name": {
                "given_name": "Franz",
                "surname": "Ferdinand",
                "familiar_name": "Franz",
                "display_name": "Franz Ferdinand (Personal)",
                "abbreviated_name": "FF"
            }
        });
        let profile = parse_profile(&value).unwrap();
        assert_eq!(profile.account_id, "dbid:AAH4f99");
        assert_eq!(profile.display_name, "Franz Ferdinand (Personal)");
        assert_eq!(profile.email.as_deref(), Some("franz@dropbox.com"));
    }

    #[test]
    fn profile_parsing_falls_back_to_familiar_name_and_rejects_bad_profiles() {
        let fallback = serde_json::json!({
            "account_id": "dbid:xyz",
            "name": {
                "display_name": "",
                "familiar_name": "Franz"
            }
        });
        assert_eq!(parse_profile(&fallback).unwrap().display_name, "Franz");
        let disabled = serde_json::json!({
            "account_id": "dbid:xyz",
            "disabled": true
        });
        assert!(parse_profile(&disabled).is_err());
        let missing_id = serde_json::json!({ "name": { "display_name": "Someone" } });
        assert!(parse_profile(&missing_id).is_err());
    }

    #[test]
    fn redirect_uri_must_be_an_explicit_loopback_http_uri() {
        let parsed = RedirectConfig::parse("http://127.0.0.1:53682/dropbox/callback").unwrap();
        assert_eq!(parsed.bind_host, "127.0.0.1");
        assert_eq!(parsed.port, 53682);
        assert_eq!(parsed.path, "/dropbox/callback");
        let localhost = RedirectConfig::parse("http://localhost:9000/cb").unwrap();
        assert_eq!(localhost.bind_host, "127.0.0.1");
        assert_eq!(localhost.port, 9000);
        assert_eq!(localhost.path, "/cb");

        assert!(RedirectConfig::parse("https://127.0.0.1:53682/dropbox/callback").is_err());
        assert!(RedirectConfig::parse("http://127.0.0.1/dropbox/callback").is_err());
        assert!(RedirectConfig::parse("http://example.com:53682/dropbox/callback").is_err());
        assert!(RedirectConfig::parse("http://127.0.0.1:53682/dropbox/callback?x=1").is_err());
        assert!(RedirectConfig::parse("http://127.0.0.1:53682/dropbox/callback#frag").is_err());
    }

    #[test]
    fn callback_page_escapes_untrusted_query_text() {
        assert_eq!(
            escape_html("<script>alert('x')</script> & \"quoted\""),
            "&lt;script&gt;alert(&#39;x&#39;)&lt;/script&gt; &amp; &quot;quoted&quot;"
        );
    }
}
