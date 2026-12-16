//! ORCID connector: OAuth 3-legged authorization-code sign-in.
//!
//! Follows ORCID's OAuth sign-in guidelines and "Get an Authenticated ORCID iD"
//! tutorial:
//!   * authorize: `{base}/oauth/authorize?client_id=…&response_type=code&scope=/authenticate&redirect_uri=…&state=…`
//!   * token: `POST {base}/oauth/token` (form-encoded, `Accept: application/json`,
//!     `client_id`, `client_secret`, `grant_type=authorization_code`, `code`,
//!     `redirect_uri`). ORCID's token endpoint uses `client_secret_post`, and its
//!     OIDC discovery document advertises no PKCE `code_challenge_methods`, so no
//!     PKCE parameters are sent. The client secret is read from the environment
//!     and never persisted.
//!   * token response: `access_token`, `token_type`, `refresh_token`,
//!     `expires_in`, `scope`, `name`, `orcid`.
//!   * read: `GET https://pub.orcid.org/v3.0/{orcid}/person` with
//!     `Authorization: Bearer {access_token}` (public API).
//!
//! The connector credential (access/refresh tokens, ORCID iD, display name,
//! expiry) is stored as one JSON string in the OS keyring via `crate::secrets`
//! under the connector-scoped slot `orcid`. Tokens never cross the Tauri IPC
//! boundary.
//!
//! Configuration (read from the process environment, then Quill's `.env`):
//!   * `QUILL_ORCID_CLIENT_ID`     — required, ORCID API client id (`APP-…`)
//!   * `QUILL_ORCID_CLIENT_SECRET` — required, ORCID API client secret
//!   * `QUILL_ORCID_ENV`           — `production` (default) or `sandbox`
//!   * `QUILL_ORCID_REDIRECT_URI`  — optional full loopback redirect URI that
//!     exactly matches one registered in the ORCID developer tools
//!   * `QUILL_ORCID_REDIRECT_PORT` — optional fixed loopback port (default 45871)
//!     used when `QUILL_ORCID_REDIRECT_URI` is not set; the path is
//!     `/orcid/callback`
//!   * `QUILL_ORCID_SCOPE`         — optional scope override; defaults to
//!     `/authenticate` (ORCID iD + reading public record data). `/read-limited`
//!     is Member API only and intentionally not requested by default.

use std::time::Duration;

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;
use tauri::State;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use crate::error::{AppError, AppResult};
use crate::secrets;

const CONNECTOR_ID: &str = "orcid";
const DEFAULT_CALLBACK_PATH: &str = "/orcid/callback";
const DEFAULT_REDIRECT_PORT: u16 = 45871;
const DEFAULT_SCOPE: &str = "/authenticate";
const TIMEOUT: Duration = Duration::from_secs(300);

const PRODUCTION_AUTH: &str = "https://orcid.org/oauth/authorize";
const PRODUCTION_TOKEN: &str = "https://orcid.org/oauth/token";
const PRODUCTION_API: &str = "https://pub.orcid.org/v3.0";

const SANDBOX_AUTH: &str = "https://sandbox.orcid.org/oauth/authorize";
const SANDBOX_TOKEN: &str = "https://sandbox.orcid.org/oauth/token";
const SANDBOX_API: &str = "https://pub.sandbox.orcid.org/v3.0";

/// Public connector status. Tokens are deliberately absent.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectorStatus {
    pub connected: bool,
    pub orcid: Option<String>,
    pub display_name: Option<String>,
    pub updated_at: Option<String>,
    pub scope: Option<String>,
    pub expires_at: Option<String>,
}

/// Result of validating the stored credential against the ORCID API.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectorTestResult {
    pub ok: bool,
    pub orcid: Option<String>,
    pub display_name: Option<String>,
    pub checked_at: String,
    pub message: String,
}

/// Stored credential blob (JSON inside the OS keyring).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoredCredential {
    access_token: String,
    #[serde(default)]
    refresh_token: Option<String>,
    #[serde(default)]
    token_type: Option<String>,
    #[serde(default)]
    scope: Option<String>,
    orcid: String,
    #[serde(default)]
    display_name: Option<String>,
    /// Unix seconds.
    #[serde(default)]
    expires_at: Option<i64>,
    /// Which ORCID API base this credential belongs to (production or sandbox).
    #[serde(default)]
    api_base: Option<String>,
    updated_at: String,
}

impl StoredCredential {
    fn into_status(self, updated_at: Option<String>) -> ConnectorStatus {
        ConnectorStatus {
            connected: true,
            orcid: Some(self.orcid),
            display_name: self.display_name,
            updated_at: updated_at.or(Some(self.updated_at)),
            scope: self.scope,
            expires_at: self.expires_at.and_then(format_unix_time),
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct Endpoints {
    auth: &'static str,
    token: &'static str,
    api: &'static str,
}

struct OrcidConfig {
    client_id: String,
    client_secret: String,
    redirect: RedirectTarget,
    scope: String,
    endpoints: Endpoints,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct RedirectTarget {
    /// Sent verbatim as `redirect_uri`; must match what is registered at ORCID.
    uri: String,
    host: String,
    port: u16,
    path: String,
}

#[derive(Debug, Clone, Deserialize)]
struct ParsedToken {
    access_token: String,
    refresh_token: Option<String>,
    token_type: Option<String>,
    scope: Option<String>,
    orcid: String,
    name: Option<String>,
    expires_in: Option<i64>,
}

#[derive(Debug, PartialEq, Eq)]
enum CallbackOutcome {
    NotCallback,
    Waiting,
    Code(String),
    Denied(String),
    StateMismatch,
}

struct PersonFailure {
    status: Option<u16>,
    message: String,
}

// ---------------------------------------------------------------------------
// Configuration
// ---------------------------------------------------------------------------

fn env_value(key: &str) -> Option<String> {
    // Same lookup the provider seeding uses: process environment first, then
    // Quill's `.env`, because a GUI-launched desktop process rarely inherits a
    // shell's exports.
    crate::providers::env_lookup(key)
}

fn endpoints(sandbox: bool) -> Endpoints {
    if sandbox {
        Endpoints {
            auth: SANDBOX_AUTH,
            token: SANDBOX_TOKEN,
            api: SANDBOX_API,
        }
    } else {
        Endpoints {
            auth: PRODUCTION_AUTH,
            token: PRODUCTION_TOKEN,
            api: PRODUCTION_API,
        }
    }
}

fn is_sandbox_requested() -> bool {
    if let Some(value) = env_value("QUILL_ORCID_ENV") {
        if value.trim().eq_ignore_ascii_case("sandbox") {
            return true;
        }
    }
    env_value("QUILL_ORCID_SANDBOX")
        .map(|value| matches!(value.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes"))
        .unwrap_or(false)
}

fn parse_redirect_uri(raw: &str) -> AppResult<RedirectTarget> {
    let trimmed = raw.trim();
    let url = reqwest::Url::parse(trimmed).map_err(|error| {
        AppError::Other(format!(
            "QUILL_ORCID_REDIRECT_URI is not a valid URL ({error}). Use a loopback URI such as http://127.0.0.1:45871/orcid/callback."
        ))
    })?;
    if url.scheme() != "http" {
        return Err(AppError::Other(
            "QUILL_ORCID_REDIRECT_URI must use http on a loopback address so Quill's local listener can receive the callback. ORCID's production registration docs ask for HTTPS redirect URIs; register the loopback URI you use with your ORCID client and check ORCID's current redirect-URI rules.".into(),
        ));
    }
    let host = url.host_str().unwrap_or_default().to_string();
    if !matches!(host.as_str(), "127.0.0.1" | "localhost" | "::1") {
        return Err(AppError::Other(
            "QUILL_ORCID_REDIRECT_URI must point at this machine (127.0.0.1, localhost or ::1); a remote redirect URL cannot be received by Quill's local listener.".into(),
        ));
    }
    if url.query().is_some() || url.fragment().is_some() {
        return Err(AppError::Other(
            "QUILL_ORCID_REDIRECT_URI must not contain a query string or fragment.".into(),
        ));
    }
    let path = url.path().to_string();
    if path.is_empty() || !path.starts_with('/') {
        return Err(AppError::Other(
            "QUILL_ORCID_REDIRECT_URI must include a path such as /orcid/callback.".into(),
        ));
    }
    let port = url.port().unwrap_or(80);
    Ok(RedirectTarget {
        uri: trimmed.to_string(),
        host,
        port,
        path,
    })
}

fn redirect_from_env() -> AppResult<RedirectTarget> {
    if let Some(uri) = env_value("QUILL_ORCID_REDIRECT_URI") {
        if !uri.trim().is_empty() {
            return parse_redirect_uri(&uri);
        }
    }
    let port = match env_value("QUILL_ORCID_REDIRECT_PORT") {
        Some(raw) if !raw.trim().is_empty() => raw.trim().parse::<u16>().ok().filter(|p| *p > 0).ok_or_else(|| {
            AppError::Other(
                "QUILL_ORCID_REDIRECT_PORT must be a port number between 1 and 65535.".into(),
            )
        })?,
        _ => DEFAULT_REDIRECT_PORT,
    };
    Ok(RedirectTarget {
        uri: format!("http://127.0.0.1:{port}{DEFAULT_CALLBACK_PATH}"),
        host: "127.0.0.1".into(),
        port,
        path: DEFAULT_CALLBACK_PATH.into(),
    })
}

fn config_from_env() -> AppResult<OrcidConfig> {
    let client_id = env_value("QUILL_ORCID_CLIENT_ID")
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
        .ok_or_else(|| {
            AppError::Other(
                "ORCID is not configured: set QUILL_ORCID_CLIENT_ID and QUILL_ORCID_CLIENT_SECRET from an ORCID API client. Register one at https://orcid.org/developer-tools (or the sandbox at https://sandbox.orcid.org/developer-tools with QUILL_ORCID_ENV=sandbox), add the variables to the environment or Quill's .env, then restart Quill.".into(),
            )
        })?;
    let client_secret = env_value("QUILL_ORCID_CLIENT_SECRET")
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
        .ok_or_else(|| {
            AppError::Other(
                "ORCID is not configured: QUILL_ORCID_CLIENT_ID is set but QUILL_ORCID_CLIENT_SECRET is missing. ORCID's authorization-code token endpoint requires the client secret; copy both from the same developer-tools page, then restart Quill.".into(),
            )
        })?;
    let scope = env_value("QUILL_ORCID_SCOPE")
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| DEFAULT_SCOPE.to_string());
    Ok(OrcidConfig {
        client_id,
        client_secret,
        redirect: redirect_from_env()?,
        scope,
        endpoints: endpoints(is_sandbox_requested()),
    })
}

// ---------------------------------------------------------------------------
// Pure OAuth/API helpers (unit tested)
// ---------------------------------------------------------------------------

fn random_state() -> String {
    uuid::Uuid::new_v4().to_string()
}

fn build_auth_url(
    auth_endpoint: &str,
    client_id: &str,
    redirect_uri: &str,
    scope: &str,
    state: &str,
) -> AppResult<String> {
    // ORCID is a confidential client (client_secret_post) and its discovery
    // document advertises no PKCE code_challenge_methods_supported, so PKCE is
    // not sent. State binds the callback to this attempt.
    let url = reqwest::Url::parse_with_params(
        auth_endpoint,
        &[
            ("client_id", client_id),
            ("response_type", "code"),
            ("scope", scope),
            ("redirect_uri", redirect_uri),
            ("state", state),
        ],
    )
    .map_err(|error| AppError::Other(format!("cannot build the ORCID sign-in URL: {error}")))?;
    Ok(url.to_string())
}

fn classify_callback(url: &reqwest::Url, expected_path: &str, expected_state: &str) -> CallbackOutcome {
    if url.path() != expected_path {
        return CallbackOutcome::NotCallback;
    }
    let param = |name: &str| {
        url.query_pairs()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.to_string())
    };
    if let Some(error) = param("error") {
        let state = param("state");
        if state.as_deref().is_some() && state.as_deref() != Some(expected_state) {
            return CallbackOutcome::StateMismatch;
        }
        let detail = param("error_description")
            .or_else(|| param("error-desc"))
            .filter(|value| !value.trim().is_empty())
            .map(|value| format!(": {value}"))
            .unwrap_or_default();
        return CallbackOutcome::Denied(format!("{error}{detail}"));
    }
    match param("code").filter(|value| !value.is_empty()) {
        Some(code) => {
            if param("state").as_deref() != Some(expected_state) {
                CallbackOutcome::StateMismatch
            } else {
                CallbackOutcome::Code(code)
            }
        }
        // A browser probe or an empty callback is not the answer; keep waiting.
        None => CallbackOutcome::Waiting,
    }
}

fn string_field<'a>(value: &'a serde_json::Value, key: &str) -> Option<&'a str> {
    value
        .get(key)
        .and_then(|field| field.as_str())
        .map(str::trim)
        .filter(|field| !field.is_empty())
}

fn jwt_payload_claims(token: &str) -> Option<serde_json::Value> {
    let payload = token.split('.').nth(1)?;
    let decoded = URL_SAFE_NO_PAD
        .decode(payload.trim_end_matches('='))
        .ok()?;
    serde_json::from_slice::<serde_json::Value>(&decoded).ok()
}

fn normalize_orcid(raw: &str) -> Option<String> {
    let value = raw.trim().to_ascii_uppercase();
    let parts: Vec<&str> = value.split('-').collect();
    if parts.len() != 4 {
        return None;
    }
    for (index, part) in parts.iter().enumerate() {
        if part.len() != 4 {
            return None;
        }
        let bytes = part.as_bytes();
        if index == 3 {
            if !bytes[..3].iter().all(u8::is_ascii_digit) {
                return None;
            }
            if !(bytes[3].is_ascii_digit() || bytes[3] == b'X') {
                return None;
            }
        } else if !bytes.iter().all(u8::is_ascii_digit) {
            return None;
        }
    }
    Some(value)
}

fn parse_token_response(value: &serde_json::Value) -> AppResult<ParsedToken> {
    let access_token = string_field(value, "access_token")
        .ok_or_else(|| AppError::Other("ORCID returned no access token".into()))?
        .to_string();
    let id_claims = string_field(value, "id_token").and_then(jwt_payload_claims);
    let raw_orcid = string_field(value, "orcid")
        .map(str::to_string)
        .or_else(|| {
            id_claims
                .as_ref()
                .and_then(|claims| string_field(claims, "sub"))
                .map(str::to_string)
        })
        .ok_or_else(|| AppError::Other("ORCID did not return an ORCID iD".into()))?;
    let orcid = normalize_orcid(&raw_orcid).ok_or_else(|| {
        AppError::Other(format!(
            "ORCID returned an ORCID iD Quill could not understand: {raw_orcid}"
        ))
    })?;
    let name = string_field(value, "name")
        .map(str::to_string)
        .or_else(|| {
            id_claims
                .as_ref()
                .and_then(|claims| string_field(claims, "name"))
                .map(str::to_string)
        });
    let refresh_token = string_field(value, "refresh_token").map(str::to_string);
    let token_type = string_field(value, "token_type").map(str::to_string);
    let scope = string_field(value, "scope").map(str::to_string);
    let expires_in = value
        .get("expires_in")
        .and_then(|field| {
            field
                .as_i64()
                .or_else(|| field.as_str().and_then(|text| text.parse::<i64>().ok()))
        })
        .filter(|seconds| *seconds > 0);
    Ok(ParsedToken {
        access_token,
        refresh_token,
        token_type,
        scope,
        orcid,
        name,
        expires_in,
    })
}

fn parse_refresh_response(
    value: &serde_json::Value,
    existing: &StoredCredential,
) -> AppResult<StoredCredential> {
    let access_token = string_field(value, "access_token")
        .ok_or_else(|| AppError::Other("ORCID returned no access token when refreshing".into()))?
        .to_string();
    let orcid = string_field(value, "orcid")
        .and_then(normalize_orcid)
        .or_else(|| normalize_orcid(&existing.orcid))
        .ok_or_else(|| AppError::Other("ORCID refresh response had no usable ORCID iD".into()))?;
    let now = chrono::Utc::now();
    let expires_at = value
        .get("expires_in")
        .and_then(|field| {
            field
                .as_i64()
                .or_else(|| field.as_str().and_then(|text| text.parse::<i64>().ok()))
        })
        .filter(|seconds| *seconds > 0)
        .map(|seconds| now.timestamp().saturating_add(seconds));
    Ok(StoredCredential {
        access_token,
        refresh_token: string_field(value, "refresh_token")
            .map(str::to_string)
            .or_else(|| existing.refresh_token.clone()),
        token_type: string_field(value, "token_type")
            .map(str::to_string)
            .or_else(|| existing.token_type.clone()),
        scope: string_field(value, "scope")
            .map(str::to_string)
            .or_else(|| existing.scope.clone()),
        orcid,
        display_name: string_field(value, "name")
            .map(str::to_string)
            .or_else(|| existing.display_name.clone()),
        expires_at,
        api_base: existing.api_base.clone(),
        updated_at: now.to_rfc3339(),
    })
}

fn value_node_string(node: &serde_json::Value) -> Option<String> {
    match node {
        serde_json::Value::String(text) => {
            let trimmed = text.trim();
            (!trimmed.is_empty()).then(|| trimmed.to_string())
        }
        serde_json::Value::Object(map) => map
            .get("value")
            .and_then(|field| field.as_str())
            .map(str::trim)
            .filter(|field| !field.is_empty())
            .map(str::to_string),
        _ => None,
    }
}

fn display_name_from_person(person: &serde_json::Value) -> Option<String> {
    let name = person.get("name")?;
    if let Some(credit) = name.get("credit-name").and_then(value_node_string) {
        return Some(credit);
    }
    let given = name.get("given-names").and_then(value_node_string);
    let family = name.get("family-name").and_then(value_node_string);
    match (given, family) {
        (Some(given), Some(family)) => Some(format!("{given} {family}")),
        (Some(given), None) => Some(given),
        (None, Some(family)) => Some(family),
        (None, None) => None,
    }
}

fn token_error_message(status: reqwest::StatusCode, body: &serde_json::Value) -> String {
    let error = string_field(body, "error");
    let description = string_field(body, "error_description")
        .or_else(|| string_field(body, "error-desc"))
        .or_else(|| string_field(body, "message"));
    match (description, error) {
        (Some(description), Some(error)) => {
            format!("ORCID rejected the token request: {description} ({error}, HTTP {status})")
        }
        (Some(description), None) => {
            format!("ORCID rejected the token request: {description} (HTTP {status})")
        }
        (None, Some(error)) => {
            format!("ORCID rejected the token request: {error} (HTTP {status})")
        }
        (None, None) => format!("ORCID rejected the token request (HTTP {status})"),
    }
}

fn api_error_suffix(body: &serde_json::Value, text: &str) -> String {
    let detail = string_field(body, "error")
        .or_else(|| string_field(body, "error-description"))
        .or_else(|| string_field(body, "error_description"))
        .or_else(|| string_field(body, "message"))
        .map(str::to_string)
        .or_else(|| {
            let trimmed = text.trim();
            (!trimmed.is_empty()).then(|| trimmed.chars().take(120).collect::<String>())
        });
    detail
        .map(|detail| format!(": {detail}"))
        .unwrap_or_default()
}

fn format_unix_time(seconds: i64) -> Option<String> {
    chrono::DateTime::from_timestamp(seconds, 0).map(|time| time.to_rfc3339())
}

// ---------------------------------------------------------------------------
// HTTP / loopback flow
// ---------------------------------------------------------------------------

fn http_client() -> AppResult<reqwest::Client> {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(30))
        .build()
        .map_err(|error| AppError::Other(format!("cannot build the ORCID HTTP client: {error}")))
}

async fn post_token(
    client: &reqwest::Client,
    endpoints: &Endpoints,
    form: &[(&str, &str)],
) -> AppResult<serde_json::Value> {
    let response = client
        .post(endpoints.token)
        .header("Accept", "application/json")
        .form(form)
        .send()
        .await
        .map_err(|error| AppError::Other(format!("could not reach ORCID's token endpoint: {error}")))?;
    let status = response.status();
    let text = response.text().await.unwrap_or_default();
    let body: serde_json::Value = serde_json::from_str(&text).unwrap_or(serde_json::Value::Null);
    if !status.is_success() {
        return Err(AppError::Other(token_error_message(status, &body)));
    }
    if !body.is_object() {
        return Err(AppError::Other(format!(
            "ORCID returned an unreadable token response (HTTP {status})"
        )));
    }
    Ok(body)
}

async fn exchange_code(
    client: &reqwest::Client,
    config: &OrcidConfig,
    code: &str,
) -> AppResult<ParsedToken> {
    let body = post_token(
        client,
        &config.endpoints,
        &[
            ("client_id", config.client_id.as_str()),
            ("client_secret", config.client_secret.as_str()),
            ("grant_type", "authorization_code"),
            ("code", code),
            ("redirect_uri", config.redirect.uri.as_str()),
        ],
    )
    .await?;
    parse_token_response(&body)
}

async fn refresh_stored_credential(
    client: &reqwest::Client,
    config: &OrcidConfig,
    existing: &StoredCredential,
) -> AppResult<StoredCredential> {
    let refresh_token = existing
        .refresh_token
        .as_deref()
        .filter(|token| !token.is_empty())
        .ok_or_else(|| {
            AppError::Other("the stored ORCID credential has no refresh token; reconnect ORCID".into())
        })?;
    let body = post_token(
        client,
        &config.endpoints,
        &[
            ("client_id", config.client_id.as_str()),
            ("client_secret", config.client_secret.as_str()),
            ("grant_type", "refresh_token"),
            ("refresh_token", refresh_token),
        ],
    )
    .await?;
    parse_refresh_response(&body, existing)
}

async fn fetch_person(
    client: &reqwest::Client,
    api_base: &str,
    orcid: &str,
    access_token: &str,
) -> Result<serde_json::Value, PersonFailure> {
    let url = format!("{api_base}/{orcid}/person");
    let response = client
        .get(&url)
        .header("Accept", "application/json")
        .bearer_auth(access_token)
        .send()
        .await
        .map_err(|error| PersonFailure {
            status: None,
            message: format!("could not reach the ORCID API: {error}"),
        })?;
    let status = response.status();
    let text = response.text().await.unwrap_or_default();
    let body: serde_json::Value = serde_json::from_str(&text).unwrap_or(serde_json::Value::Null);
    if !status.is_success() {
        return Err(PersonFailure {
            status: Some(status.as_u16()),
            message: format!(
                "ORCID API rejected the request (HTTP {status}){}",
                api_error_suffix(&body, &text)
            ),
        });
    }
    if !body.is_object() {
        return Err(PersonFailure {
            status: Some(status.as_u16()),
            message: format!("ORCID returned an unreadable person record (HTTP {status})"),
        });
    }
    Ok(body)
}

async fn write_page(
    stream: &mut tokio::net::TcpStream,
    ok: bool,
    message: &str,
) -> std::io::Result<()> {
    let title = if ok { "Connected" } else { "Sign-in failed" };
    // Follows ORCID's redirect-page guidance: make the outcome clear and tell
    // the reader they can return to the submitting service.
    let body = format!(
        "<!doctype html><meta charset=\"utf-8\"><title>{title} · Quill</title>\
         <body style=\"font:16px system-ui;padding:48px;background:#f9f9f9;color:#111\">\
         <h1 style=\"font-size:22px;margin:0 0 8px\">{title}</h1><p>{message}</p>\
         <script>setTimeout(()=>{{try{{window.close()}}catch(e){{}}}},1600)</script></body>"
    );
    let response = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        body.len(),
        body
    );
    stream.write_all(response.as_bytes()).await?;
    stream.shutdown().await
}

async fn wait_for_code(
    listener: TcpListener,
    expected_path: &str,
    expected_state: &str,
) -> AppResult<String> {
    loop {
        let (mut stream, _) = listener
            .accept()
            .await
            .map_err(|error| AppError::Other(format!("the ORCID sign-in listener stopped: {error}")))?;
        let mut buffer = vec![0u8; 8192];
        let read = stream.read(&mut buffer).await.unwrap_or(0);
        let request = String::from_utf8_lossy(&buffer[..read]);
        let target = request
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .unwrap_or("");
        let Ok(url) = reqwest::Url::parse(&format!("http://127.0.0.1{target}")) else {
            let _ = write_page(&mut stream, false, "That sign-in link was not understood.").await;
            continue;
        };
        match classify_callback(&url, expected_path, expected_state) {
            CallbackOutcome::NotCallback => {
                let _ = write_page(&mut stream, false, "That address is not a Quill ORCID sign-in.").await;
            }
            CallbackOutcome::Waiting => {
                let _ = write_page(
                    &mut stream,
                    true,
                    "Waiting for ORCID to finish authorizing Quill…",
                )
                .await;
            }
            CallbackOutcome::StateMismatch => {
                let _ = write_page(
                    &mut stream,
                    false,
                    "That ORCID response did not match this request.",
                )
                .await;
                return Err(AppError::Other(
                    "ORCID sign-in state did not match this request".into(),
                ));
            }
            CallbackOutcome::Denied(detail) => {
                let _ = write_page(&mut stream, false, "ORCID sign-in was cancelled.").await;
                return Err(AppError::Other(format!(
                    "ORCID sign-in was cancelled: {detail}"
                )));
            }
            CallbackOutcome::Code(code) => {
                let _ = write_page(
                    &mut stream,
                    true,
                    "ORCID is connected. Return to Quill — you can close this tab.",
                )
                .await;
                return Ok(code);
            }
        }
    }
}

async fn open_listener(redirect: &RedirectTarget) -> AppResult<TcpListener> {
    let host = if redirect.host == "::1" {
        "::1"
    } else {
        "127.0.0.1"
    };
    TcpListener::bind((host, redirect.port))
        .await
        .map_err(|error| {
            AppError::Other(format!(
                "cannot open the ORCID sign-in listener on {host}:{}: {error}. Close whatever is using that port, or set QUILL_ORCID_REDIRECT_PORT / QUILL_ORCID_REDIRECT_URI to a free port that is registered with your ORCID client.",
                redirect.port
            ))
        })
}

// ---------------------------------------------------------------------------
// Credential storage (keyring via crate::secrets)
// ---------------------------------------------------------------------------

async fn save_credential(pool: &SqlitePool, credential: &StoredCredential) -> AppResult<()> {
    let json = serde_json::to_string(credential)
        .map_err(|error| AppError::Other(format!("cannot encode the ORCID credential: {error}")))?;
    secrets::set(pool, CONNECTOR_ID, &json).await?;
    Ok(())
}

async fn load_credential() -> AppResult<StoredCredential> {
    let raw = secrets::read_for_job(CONNECTOR_ID).await.map_err(|_| {
        AppError::Other("ORCID is not connected. Connect an ORCID iD first.".into())
    })?;
    serde_json::from_str::<StoredCredential>(&raw).map_err(|error| {
        AppError::Other(format!(
            "the stored ORCID credential could not be read ({error}); disconnect and reconnect ORCID"
        ))
    })
}

// ---------------------------------------------------------------------------
// Tauri commands
// ---------------------------------------------------------------------------

/// Public status: whether connected and the non-secret profile summary.
#[tauri::command]
pub async fn connector_orcid_status(state: State<'_, crate::AppState>) -> AppResult<ConnectorStatus> {
    status(&state.pool).await
}

/// Runs the ORCID OAuth authorization-code flow in the system browser and
/// stores the resulting credential in the OS keyring.
#[tauri::command]
pub async fn connector_orcid_connect(
    state: State<'_, crate::AppState>,
) -> AppResult<ConnectorStatus> {
    connect(&state.pool).await
}

/// Deletes the stored ORCID credential from the OS keyring.
#[tauri::command]
pub async fn connector_orcid_disconnect(state: State<'_, crate::AppState>) -> AppResult<()> {
    disconnect(&state.pool).await
}

/// Validates the stored ORCID credential against the public ORCID API.
#[tauri::command]
pub async fn connector_orcid_test(
    state: State<'_, crate::AppState>,
) -> AppResult<ConnectorTestResult> {
    test_connection(&state.pool).await
}

// ---------------------------------------------------------------------------
// Flow implementation
// ---------------------------------------------------------------------------

pub async fn status(pool: &SqlitePool) -> AppResult<ConnectorStatus> {
    let meta_updated_at = secrets::status(pool, CONNECTOR_ID)
        .await
        .ok()
        .and_then(|status| status.updated_at);
    match load_credential().await {
        Ok(credential) => Ok(credential.into_status(meta_updated_at)),
        Err(_) => Ok(ConnectorStatus {
            connected: false,
            orcid: None,
            display_name: None,
            updated_at: meta_updated_at,
            scope: None,
            expires_at: None,
        }),
    }
}

pub async fn connect(pool: &SqlitePool) -> AppResult<ConnectorStatus> {
    // Validate configuration before opening a browser or a port, so a missing
    // client id is an immediate, actionable error rather than a half-finished
    // sign-in.
    let config = config_from_env()?;
    let listener = open_listener(&config.redirect).await?;
    let state = random_state();
    let auth_url = build_auth_url(
        config.endpoints.auth,
        &config.client_id,
        &config.redirect.uri,
        &config.scope,
        &state,
    )?;
    tauri_plugin_opener::open_url(auth_url, None::<&str>)
        .map_err(|error| AppError::Other(format!("could not open the browser: {error}")))?;

    let code = tokio::time::timeout(
        TIMEOUT,
        wait_for_code(listener, &config.redirect.path, &state),
    )
    .await
    .map_err(|_| AppError::Other("ORCID sign-in timed out. Try connecting again.".into()))??;

    let client = http_client()?;
    let token = exchange_code(&client, &config, &code).await?;
    let now = chrono::Utc::now();
    let mut credential = StoredCredential {
        access_token: token.access_token,
        refresh_token: token.refresh_token,
        token_type: token.token_type,
        scope: token.scope,
        orcid: token.orcid,
        display_name: token.name,
        expires_at: token
            .expires_in
            .map(|seconds| now.timestamp().saturating_add(seconds)),
        api_base: Some(config.endpoints.api.to_string()),
        updated_at: now.to_rfc3339(),
    };

    // Enrich the display name from the person record. The authenticated ORCID
    // iD from the token response is already authoritative; a transient profile
    // read failure should not discard a completed authorization.
    match fetch_person(&client, config.endpoints.api, &credential.orcid, &credential.access_token).await {
        Ok(person) => {
            if let Some(name) = display_name_from_person(&person) {
                credential.display_name = Some(name);
            }
        }
        Err(failure) => {
            tracing::warn!("ORCID person lookup skipped after sign-in: {}", failure.message);
        }
    }
    save_credential(pool, &credential).await?;
    let updated_at = secrets::status(pool, CONNECTOR_ID)
        .await
        .ok()
        .and_then(|status| status.updated_at);
    Ok(credential.into_status(updated_at))
}

pub async fn disconnect(pool: &SqlitePool) -> AppResult<()> {
    secrets::delete(pool, CONNECTOR_ID).await
}

pub async fn test_connection(pool: &SqlitePool) -> AppResult<ConnectorTestResult> {
    let stored = load_credential().await?;
    let client = http_client()?;
    // Test against the environment the credential was issued in, even if the
    // app was later launched without the client env vars.
    let api_base = stored
        .api_base
        .clone()
        .unwrap_or_else(|| PRODUCTION_API.to_string());
    let config = config_from_env().ok();

    let checked_at = || chrono::Utc::now().to_rfc3339();
    match fetch_person(&client, &api_base, &stored.orcid, &stored.access_token).await {
        Ok(person) => {
            let display_name = display_name_from_person(&person).or(stored.display_name.clone());
            if display_name != stored.display_name {
                let mut updated = stored.clone();
                updated.display_name = display_name.clone();
                updated.updated_at = chrono::Utc::now().to_rfc3339();
                save_credential(pool, &updated).await?;
            }
            Ok(ConnectorTestResult {
                ok: true,
                orcid: Some(stored.orcid.clone()),
                display_name: display_name.clone(),
                checked_at: checked_at(),
                message: match display_name {
                    Some(name) => format!("ORCID connection OK · {name} ({})", stored.orcid),
                    None => format!("ORCID connection OK · {}", stored.orcid),
                },
            })
        }
        Err(failure) if matches!(failure.status, Some(401) | Some(403)) => {
            // Expired/revoked access token: refresh once if we can.
            let Some(config) = config else {
                return Ok(ConnectorTestResult {
                    ok: false,
                    orcid: Some(stored.orcid.clone()),
                    display_name: stored.display_name.clone(),
                    checked_at: checked_at(),
                    message: "ORCID rejected the stored token. Configure QUILL_ORCID_CLIENT_ID and QUILL_ORCID_CLIENT_SECRET, then reconnect ORCID.".into(),
                });
            };
            if stored.refresh_token.as_deref().unwrap_or_default().is_empty() {
                return Ok(ConnectorTestResult {
                    ok: false,
                    orcid: Some(stored.orcid.clone()),
                    display_name: stored.display_name.clone(),
                    checked_at: checked_at(),
                    message: "ORCID rejected the stored token and there is no refresh token. Disconnect and reconnect ORCID.".into(),
                });
            }
            let refreshed = match refresh_stored_credential(&client, &config, &stored).await {
                Ok(refreshed) => refreshed,
                Err(error) => {
                    return Ok(ConnectorTestResult {
                        ok: false,
                        orcid: Some(stored.orcid.clone()),
                        display_name: stored.display_name.clone(),
                        checked_at: checked_at(),
                        message: format!(
                            "ORCID rejected the stored token and refresh failed: {error}. Reconnect ORCID."
                        ),
                    });
                }
            };
            match fetch_person(&client, &api_base, &refreshed.orcid, &refreshed.access_token).await {
                Ok(person) => {
                    let mut saved = refreshed;
                    if let Some(name) = display_name_from_person(&person) {
                        saved.display_name = Some(name);
                    }
                    save_credential(pool, &saved).await?;
                    let display_name = saved.display_name.clone();
                    Ok(ConnectorTestResult {
                        ok: true,
                        orcid: Some(saved.orcid.clone()),
                        display_name: display_name.clone(),
                        checked_at: checked_at(),
                        message: match display_name {
                            Some(name) => format!("ORCID connection OK · {name} ({})", saved.orcid),
                            None => format!("ORCID connection OK · {}", saved.orcid),
                        },
                    })
                }
                Err(retry_failure) if matches!(retry_failure.status, Some(401) | Some(403)) => {
                    Ok(ConnectorTestResult {
                        ok: false,
                        orcid: Some(refreshed.orcid.clone()),
                        display_name: refreshed.display_name.clone(),
                        checked_at: checked_at(),
                        message: "ORCID rejected the refreshed token. Disconnect and reconnect ORCID.".into(),
                    })
                }
                Err(retry_failure) => Err(AppError::Other(retry_failure.message)),
            }
        }
        Err(failure) => Err(AppError::Other(failure.message)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn auth_url_contains_oauth_params_and_no_pkce() {
        let url = build_auth_url(
            PRODUCTION_AUTH,
            "APP-123",
            "http://127.0.0.1:45871/orcid/callback",
            "/authenticate",
            "state-abc",
        )
        .expect("url");
        let parsed = reqwest::Url::parse(&url).expect("parse");
        assert_eq!(parsed.scheme(), "https");
        assert_eq!(parsed.host_str(), Some("orcid.org"));
        assert_eq!(parsed.path(), "/oauth/authorize");
        let params: std::collections::HashMap<_, _> = parsed.query_pairs().into_owned().collect();
        assert_eq!(params.get("client_id").map(String::as_str), Some("APP-123"));
        assert_eq!(params.get("response_type").map(String::as_str), Some("code"));
        assert_eq!(params.get("scope").map(String::as_str), Some("/authenticate"));
        assert_eq!(
            params.get("redirect_uri").map(String::as_str),
            Some("http://127.0.0.1:45871/orcid/callback")
        );
        assert_eq!(params.get("state").map(String::as_str), Some("state-abc"));
        assert!(!params.contains_key("code_challenge"));
        assert!(!params.contains_key("code_challenge_method"));
        assert!(!params.contains_key("code_verifier"));
    }

    #[test]
    fn callback_classification_handles_code_probe_denial_and_state() {
        let path = "/orcid/callback";
        let state = "expected";
        let parse = |query: &str| {
            reqwest::Url::parse(&format!("http://127.0.0.1:45871{path}?{query}")).unwrap()
        };
        assert_eq!(
            classify_callback(&parse("code=abc123&state=expected"), path, state),
            CallbackOutcome::Code("abc123".into())
        );
        assert_eq!(
            classify_callback(&parse("code=abc123&state=wrong"), path, state),
            CallbackOutcome::StateMismatch
        );
        assert_eq!(
            classify_callback(&parse("code=abc123"), path, state),
            CallbackOutcome::StateMismatch
        );
        assert_eq!(
            classify_callback(&parse("state=expected"), path, state),
            CallbackOutcome::Waiting
        );
        assert_eq!(
            classify_callback(
                &parse("error=access_denied&error_description=User%20denied&state=expected"),
                path,
                state
            ),
            CallbackOutcome::Denied("access_denied: User denied".into())
        );
        assert_eq!(
            classify_callback(&parse("error=access_denied&state=wrong"), path, state),
            CallbackOutcome::StateMismatch
        );
        let other = reqwest::Url::parse("http://127.0.0.1:45871/favicon.ico").unwrap();
        assert_eq!(classify_callback(&other, path, state), CallbackOutcome::NotCallback);
    }

    #[test]
    fn token_response_parses_orcid_guid_fields() {
        let body = json!({
            "access_token": "f5af9f51-07e6-4332-8f1a-c0c11c1e3728",
            "token_type": "bearer",
            "refresh_token": "f725f747-3a65-49f6-a231-3e8944ce464d",
            "expires_in": 631138518,
            "scope": "/authenticate",
            "name": "Sofia Garcia",
            "orcid": "0000-0002-1825-0097"
        });
        let parsed = parse_token_response(&body).expect("token");
        assert_eq!(parsed.access_token, "f5af9f51-07e6-4332-8f1a-c0c11c1e3728");
        assert_eq!(parsed.refresh_token.as_deref(), Some("f725f747-3a65-49f6-a231-3e8944ce464d"));
        assert_eq!(parsed.expires_in, Some(631138518));
        assert_eq!(parsed.scope.as_deref(), Some("/authenticate"));
        assert_eq!(parsed.name.as_deref(), Some("Sofia Garcia"));
        assert_eq!(parsed.orcid, "0000-0002-1825-0097");
    }

    #[test]
    fn token_response_rejects_missing_fields_and_bad_orcid() {
        assert!(parse_token_response(&json!({"orcid": "0000-0002-1825-0097"})).is_err());
        assert!(parse_token_response(&json!({"access_token": "x"})).is_err());
        assert!(parse_token_response(&json!({"access_token": "x", "orcid": "nope"})).is_err());
    }

    #[test]
    fn token_response_falls_back_to_id_token_claims() {
        // {"sub":"0000-0002-1825-0097","name":"Ada Lovelace"}
        let payload = URL_SAFE_NO_PAD.encode(br#"{"sub":"0000-0002-1825-0097","name":"Ada Lovelace"}"#);
        let body = json!({
            "access_token": "token",
            "id_token": format!("header.{payload}.signature")
        });
        let parsed = parse_token_response(&body).expect("token");
        assert_eq!(parsed.orcid, "0000-0002-1825-0097");
        assert_eq!(parsed.name.as_deref(), Some("Ada Lovelace"));
    }

    #[test]
    fn person_name_prefers_credit_name_then_given_family() {
        let credit = json!({"name": {"credit-name": {"value": "Sofia Garcia"}, "given-names": {"value": "Sofia"}, "family-name": {"value": "Garcia"}}});
        assert_eq!(display_name_from_person(&credit).as_deref(), Some("Sofia Garcia"));
        let plain = json!({"name": {"credit-name": null, "given-names": {"value": "Ada"}, "family-name": {"value": "Lovelace"}}});
        assert_eq!(display_name_from_person(&plain).as_deref(), Some("Ada Lovelace"));
        let only_family = json!({"name": {"given-names": {"value": ""}, "family-name": {"value": "Curie"}}});
        assert_eq!(display_name_from_person(&only_family).as_deref(), Some("Curie"));
        assert_eq!(display_name_from_person(&json!({})), None);
    }

    #[test]
    fn refresh_response_preserves_existing_identity_when_omitted() {
        let existing = StoredCredential {
            access_token: "old".into(),
            refresh_token: Some("refresh-1".into()),
            token_type: Some("bearer".into()),
            scope: Some("/authenticate".into()),
            orcid: "0000-0002-1825-0097".into(),
            display_name: Some("Ada Lovelace".into()),
            expires_at: Some(1),
            api_base: Some(PRODUCTION_API.into()),
            updated_at: "2000-01-01T00:00:00Z".into(),
        };
        let refreshed = parse_refresh_response(
            &json!({"access_token": "new", "expires_in": 3600}),
            &existing,
        )
        .expect("refresh");
        assert_eq!(refreshed.access_token, "new");
        assert_eq!(refreshed.refresh_token.as_deref(), Some("refresh-1"));
        assert_eq!(refreshed.orcid, "0000-0002-1825-0097");
        assert_eq!(refreshed.display_name.as_deref(), Some("Ada Lovelace"));
        assert_eq!(refreshed.scope.as_deref(), Some("/authenticate"));
        assert!(refreshed.expires_at.unwrap() > 1);
    }

    #[test]
    fn redirect_uri_parsing_accepts_loopback_and_rejects_remote_or_https() {
        let parsed = parse_redirect_uri("http://127.0.0.1:45871/orcid/callback").unwrap();
        assert_eq!(parsed.port, 45871);
        assert_eq!(parsed.path, "/orcid/callback");
        assert_eq!(parsed.host, "127.0.0.1");

        let localhost = parse_redirect_uri("http://localhost:9999/cb").unwrap();
        assert_eq!(localhost.port, 9999);
        assert_eq!(localhost.host, "localhost");

        assert!(parse_redirect_uri("https://example.com/callback").is_err());
        assert!(parse_redirect_uri("http://example.com/callback").is_err());
        assert!(parse_redirect_uri("http://127.0.0.1:45871/cb?x=1").is_err());
        assert!(parse_redirect_uri("not a url").is_err());
    }

    #[test]
    fn orcid_shape_validation_accepts_checksum_x_and_rejects_malformed() {
        assert_eq!(
            normalize_orcid("0000-0002-1825-0097").as_deref(),
            Some("0000-0002-1825-0097")
        );
        assert_eq!(
            normalize_orcid(" 0000-0002-1694-233x ").as_deref(),
            Some("0000-0002-1694-233X")
        );
        assert!(normalize_orcid("0000-0002-1825").is_none());
        assert!(normalize_orcid("0000-0002-1825-009Y").is_none());
        assert!(normalize_orcid("XXXX-0002-1825-0097").is_none());
    }

    #[test]
    fn token_error_message_reads_orcid_error_fields() {
        let status = reqwest::StatusCode::BAD_REQUEST;
        assert!(token_error_message(
            status,
            &json!({"error": "invalid_grant", "error_description": "Invalid authorization code"})
        )
        .contains("Invalid authorization code"));
        assert!(token_error_message(status, &json!({"error": "invalid_client"}))
            .contains("invalid_client"));
        assert!(token_error_message(status, &json!({})).contains("HTTP 400"));
    }
}
