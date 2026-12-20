//! Zotero connector.
//!
//! Zotero's Web API v3 authenticates with API keys. As of the official docs
//! (https://www.zotero.org/support/dev/web_api/v3/basics#authentication and
//! https://www.zotero.org/support/dev/web_api/v3/oauth), Zotero supports only
//! OAuth 1.0a for third-party key exchange, and that flow requires a
//! pre-registered client key and secret. It does not offer OAuth 2.0 / PKCE.
//! So this connector is deliberately honest: the reader creates a Zotero API
//! key at https://www.zotero.org/settings/keys/new and pastes it here. We
//! validate it with `GET /keys/current`, which also supplies the numeric
//! `userID` and `username`, and store the credential JSON in the OS keyring
//! through `crate::secrets` under the `zotero` slot. The key is never returned
//! to the frontend.

use std::time::Duration;

use reqwest::header::{HeaderMap, HeaderName, HeaderValue};
use serde::{Deserialize, Serialize};

use crate::commands::SharedState;
use crate::error::{AppError, AppResult};
use crate::secrets;

const CONNECTOR_ID: &str = "zotero";
const API_BASE: &str = "https://api.zotero.org";
const API_VERSION: &str = "3";
const USER_AGENT: &str = concat!("kahku/", env!("CARGO_PKG_VERSION"));
const DEFAULT_ITEM_LIMIT: u32 = 25;
const MAX_ITEM_LIMIT: u32 = 100;

// ---------------------------------------------------------------------------
// Public response shapes
// ---------------------------------------------------------------------------

/// Connection state as seen by the UI. Never contains the API key.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ZoteroStatus {
    pub connected: bool,
    #[serde(rename = "userID")]
    pub user_id: Option<i64>,
    pub username: Option<String>,
    #[serde(rename = "libraryType")]
    pub library_type: Option<String>,
    #[serde(rename = "libraryID")]
    pub library_id: Option<i64>,
    #[serde(rename = "updatedAt")]
    pub updated_at: Option<String>,
}

impl ZoteroStatus {
    fn disconnected() -> Self {
        Self {
            connected: false,
            user_id: None,
            username: None,
            library_type: None,
            library_id: None,
            updated_at: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ZoteroTestResult {
    pub ok: bool,
    pub message: String,
    #[serde(rename = "userID")]
    pub user_id: i64,
    pub username: Option<String>,
    #[serde(rename = "libraryType")]
    pub library_type: String,
    #[serde(rename = "libraryID")]
    pub library_id: i64,
    pub item_count: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ZoteroLibrary {
    #[serde(rename = "type")]
    pub kind: String,
    pub id: i64,
    pub name: String,
    pub selected: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ZoteroCreator {
    pub creator_type: Option<String>,
    pub first_name: Option<String>,
    pub last_name: Option<String>,
    pub name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ZoteroReference {
    pub key: String,
    pub version: Option<i64>,
    pub item_type: String,
    pub title: String,
    pub creators: Vec<ZoteroCreator>,
    pub date: Option<String>,
    pub url: Option<String>,
    pub doi: Option<String>,
    pub publication_title: Option<String>,
    pub abstract_note: Option<String>,
    pub tags: Vec<String>,
    pub date_modified: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ZoteroItemsPage {
    pub items: Vec<ZoteroReference>,
    pub total_results: Option<i64>,
    pub start: u32,
    pub limit: u32,
    pub library_version: Option<i64>,
}

// ---------------------------------------------------------------------------
// Stored credential (JSON in the OS keyring; never returned to the frontend)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
struct StoredCredential {
    api_key: String,
    #[serde(rename = "userID", alias = "userId")]
    user_id: i64,
    #[serde(default)]
    username: Option<String>,
    #[serde(default = "default_library_type", rename = "libraryType")]
    library_type: String,
    #[serde(default, rename = "libraryID", alias = "libraryId")]
    library_id: i64,
}

fn default_library_type() -> String {
    "user".to_string()
}

// ---------------------------------------------------------------------------
// Zotero API response shapes
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Deserialize)]
struct KeyInfo {
    #[serde(rename = "userID")]
    user_id: i64,
    #[serde(default)]
    username: Option<String>,
    #[serde(default)]
    access: KeyAccess,
}

#[derive(Debug, Clone, Default, Deserialize)]
struct KeyAccess {
    #[serde(default)]
    user: Option<KeyUserAccess>,
}

#[derive(Debug, Clone, Default, Deserialize)]
struct KeyUserAccess {
    #[serde(default)]
    library: Option<bool>,
}

// ---------------------------------------------------------------------------
// Validation and pure helpers (unit-tested without network or keyring)
// ---------------------------------------------------------------------------

/// Trims and validates a Zotero API key before it can ever reach a header.
///
/// Zotero keys are alphanumeric strings (for example
/// `P9NiFoyLeZu2bZNvvuQPDWsd`). Rejecting surrounding whitespace, control
/// characters and header separators keeps a pasted key from corrupting the
/// request or injecting headers.
fn validate_api_key(raw: &str) -> AppResult<String> {
    let key = raw.trim();
    if key.is_empty() {
        return Err(AppError::Validation("Enter your Zotero API key.".into()));
    }
    if key.len() > 128 {
        return Err(AppError::Validation(
            "That Zotero API key is longer than expected.".into(),
        ));
    }
    if !key
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
    {
        return Err(AppError::Validation(
            "That does not look like a Zotero API key. Paste the key exactly as shown on zotero.org/settings/keys.".into(),
        ));
    }
    Ok(key.to_string())
}

fn validate_user_id(value: Option<i64>) -> AppResult<Option<i64>> {
    match value {
        None => Ok(None),
        Some(id) if id > 0 => Ok(Some(id)),
        Some(_) => Err(AppError::Validation(
            "The Zotero user ID must be a positive number.".into(),
        )),
    }
}

fn normalize_library_type(value: Option<&str>) -> AppResult<String> {
    match value.map(str::trim).filter(|value| !value.is_empty()) {
        None => Ok("user".into()),
        Some(value)
            if value.eq_ignore_ascii_case("user") || value.eq_ignore_ascii_case("personal") =>
        {
            Ok("user".into())
        }
        Some(value) if value.eq_ignore_ascii_case("group") => Ok("group".into()),
        Some(other) => Err(AppError::Validation(format!(
            "Unknown Zotero library type '{other}'. Use 'user' or 'group'."
        ))),
    }
}

fn library_prefix(library_type: &str, library_id: i64) -> AppResult<String> {
    if library_id <= 0 {
        return Err(AppError::Validation(
            "The Zotero library ID must be a positive number.".into(),
        ));
    }
    match library_type {
        "user" => Ok(format!("users/{library_id}")),
        "group" => Ok(format!("groups/{library_id}")),
        other => Err(AppError::Validation(format!(
            "Unknown Zotero library type '{other}'. Use 'user' or 'group'."
        ))),
    }
}

fn library_url(library_type: &str, library_id: i64, path: &str) -> AppResult<String> {
    Ok(format!(
        "{API_BASE}/{}/{path}",
        library_prefix(library_type, library_id)?
    ))
}

/// Headers required by the Zotero Web API v3.
fn api_headers(api_key: &str) -> AppResult<HeaderMap> {
    let key = validate_api_key(api_key)?;
    let mut headers = HeaderMap::new();
    headers.insert(
        HeaderName::from_static("zotero-api-version"),
        HeaderValue::from_static(API_VERSION),
    );
    let value = HeaderValue::from_str(&key).map_err(|_| {
        AppError::Validation("The Zotero API key contains characters that cannot be sent.".into())
    })?;
    headers.insert(HeaderName::from_static("zotero-api-key"), value);
    Ok(headers)
}

fn parse_key_info(value: &serde_json::Value) -> AppResult<KeyInfo> {
    let info: KeyInfo = serde_json::from_value(value.clone()).map_err(|error| {
        AppError::Other(format!("Zotero returned an unexpected key record: {error}"))
    })?;
    if info.user_id <= 0 {
        return Err(AppError::Other(
            "Zotero returned no numeric user ID for this API key.".into(),
        ));
    }
    Ok(info)
}

fn parse_stored_credential(raw: &str) -> AppResult<StoredCredential> {
    let mut credential: StoredCredential = serde_json::from_str(raw).map_err(|_| {
        AppError::Other("Saved Zotero credentials are unreadable; reconnect Zotero.".into())
    })?;
    credential.api_key = validate_api_key(&credential.api_key)?;
    if credential.user_id <= 0 {
        return Err(AppError::Other(
            "Saved Zotero credentials are incomplete; reconnect Zotero.".into(),
        ));
    }
    credential.library_type = normalize_library_type(Some(&credential.library_type))?;
    if credential.library_id <= 0 {
        if credential.library_type == "user" {
            credential.library_id = credential.user_id;
        } else {
            return Err(AppError::Other(
                "Saved Zotero credentials are missing a group library ID; reconnect Zotero.".into(),
            ));
        }
    }
    credential.username = credential
        .username
        .map(|name| name.trim().to_string())
        .filter(|name| !name.is_empty());
    Ok(credential)
}

fn pagination(limit: Option<u32>, start: Option<u32>) -> (u32, u32) {
    let limit = limit.unwrap_or(DEFAULT_ITEM_LIMIT).clamp(1, MAX_ITEM_LIMIT);
    (limit, start.unwrap_or(0))
}

fn items_url(
    credential: &StoredCredential,
    limit: u32,
    start: u32,
    query: Option<&str>,
) -> AppResult<reqwest::Url> {
    let base = library_url(&credential.library_type, credential.library_id, "items/top")?;
    let limit_text = limit.to_string();
    let start_text = start.to_string();
    let mut params: Vec<(&str, &str)> = vec![
        ("format", "json"),
        ("limit", &limit_text),
        ("start", &start_text),
        ("sort", "dateModified"),
        ("direction", "desc"),
    ];
    if let Some(query) = query.map(str::trim).filter(|query| !query.is_empty()) {
        params.push(("q", query));
    }
    reqwest::Url::parse_with_params(&base, &params)
        .map_err(|error| AppError::Other(format!("cannot build the Zotero request: {error}")))
}

fn header_i64(headers: &HeaderMap, name: &str) -> Option<i64> {
    headers
        .get(name)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.trim().parse::<i64>().ok())
}

fn optional_string(value: &serde_json::Value, key: &str) -> Option<String> {
    value
        .get(key)
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_string)
}

fn parse_creator(value: &serde_json::Value) -> Option<ZoteroCreator> {
    let creator = ZoteroCreator {
        creator_type: optional_string(value, "creatorType"),
        first_name: optional_string(value, "firstName"),
        last_name: optional_string(value, "lastName"),
        name: optional_string(value, "name"),
    };
    if creator.first_name.is_none() && creator.last_name.is_none() && creator.name.is_none() {
        None
    } else {
        Some(creator)
    }
}

fn parse_items_response(value: &serde_json::Value) -> AppResult<Vec<ZoteroReference>> {
    let entries = value
        .as_array()
        .ok_or_else(|| AppError::Other("Zotero returned an unexpected items response.".into()))?;
    let mut items = Vec::with_capacity(entries.len());
    for entry in entries {
        let key = entry
            .get("key")
            .and_then(serde_json::Value::as_str)
            .map(str::trim)
            .unwrap_or("");
        if key.is_empty() {
            continue;
        }
        let data = entry.get("data").unwrap_or(entry);
        let creators = data
            .get("creators")
            .and_then(serde_json::Value::as_array)
            .map(|creators| creators.iter().filter_map(parse_creator).collect())
            .unwrap_or_default();
        let tags = data
            .get("tags")
            .and_then(serde_json::Value::as_array)
            .map(|tags| {
                tags.iter()
                    .filter_map(|tag| {
                        tag.get("tag")
                            .and_then(serde_json::Value::as_str)
                            .or_else(|| tag.as_str())
                    })
                    .map(str::trim)
                    .filter(|tag| !tag.is_empty())
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();

        items.push(ZoteroReference {
            key: key.to_string(),
            version: entry.get("version").and_then(serde_json::Value::as_i64),
            item_type: optional_string(data, "itemType").unwrap_or_default(),
            title: optional_string(data, "title").unwrap_or_default(),
            creators,
            date: optional_string(data, "date"),
            url: optional_string(data, "url"),
            doi: optional_string(data, "DOI"),
            publication_title: optional_string(data, "publicationTitle"),
            abstract_note: optional_string(data, "abstractNote"),
            tags,
            date_modified: optional_string(data, "dateModified"),
        });
    }
    Ok(items)
}

fn group_id(value: &serde_json::Value) -> Option<i64> {
    let raw = value.get("id").or_else(|| value.pointer("/data/id"))?;
    raw.as_i64()
        .or_else(|| raw.as_str().and_then(|id| id.trim().parse::<i64>().ok()))
}

fn parse_groups(value: &serde_json::Value) -> Vec<(i64, String)> {
    let Some(entries) = value.as_array() else {
        return Vec::new();
    };
    let mut groups = Vec::new();
    for entry in entries {
        let Some(id) = group_id(entry).filter(|id| *id > 0) else {
            continue;
        };
        let name = entry
            .pointer("/data/name")
            .and_then(serde_json::Value::as_str)
            .or_else(|| entry.get("name").and_then(serde_json::Value::as_str))
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .unwrap_or("Zotero Group")
            .to_string();
        groups.push((id, name));
    }
    groups
}

// ---------------------------------------------------------------------------
// Network helpers
// ---------------------------------------------------------------------------

fn zotero_client() -> AppResult<reqwest::Client> {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(30))
        .user_agent(USER_AGENT)
        .build()
        .map_err(|error| AppError::Other(format!("cannot build the Zotero client: {error}")))
}

async fn ensure_success(response: reqwest::Response, action: &str) -> AppResult<reqwest::Response> {
    let status = response.status();
    if status.is_success() {
        return Ok(response);
    }
    let retry_after = response
        .headers()
        .get("retry-after")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.trim().parse::<u64>().ok());
    let body = response.text().await.unwrap_or_default();
    let detail: String = body.trim().chars().take(180).collect();
    let suffix = if detail.is_empty() {
        String::new()
    } else {
        format!(" — {detail}")
    };
    let message = match status.as_u16() {
        403 => format!(
            "Zotero rejected the API key or it lacks access to this library while {action} (HTTP 403){suffix}"
        ),
        404 => format!("Zotero could not find that library while {action} (HTTP 404){suffix}"),
        429 => match retry_after {
            Some(seconds) => format!(
                "Zotero rate-limited this request while {action}; try again in {seconds} seconds (HTTP 429)"
            ),
            None => format!(
                "Zotero rate-limited this request while {action}; wait a moment and try again (HTTP 429)"
            ),
        },
        _ => format!("Zotero returned HTTP {status} while {action}{suffix}"),
    };
    Err(AppError::Other(message))
}

async fn zotero_get(
    client: &reqwest::Client,
    url: reqwest::Url,
    api_key: &str,
    action: &str,
) -> AppResult<reqwest::Response> {
    let response = client
        .get(url)
        .headers(api_headers(api_key)?)
        .send()
        .await
        .map_err(|error| AppError::Other(format!("could not reach Zotero: {error}")))?;
    ensure_success(response, action).await
}

async fn fetch_key_info(client: &reqwest::Client, api_key: &str) -> AppResult<KeyInfo> {
    let url = reqwest::Url::parse(&format!("{API_BASE}/keys/current"))
        .map_err(|error| AppError::Other(format!("cannot build the Zotero request: {error}")))?;
    let response = zotero_get(client, url, api_key, "checking the API key").await?;
    let value: serde_json::Value = response.json().await.map_err(|error| {
        AppError::Other(format!("Zotero returned an unreadable key record: {error}"))
    })?;
    parse_key_info(&value)
}

/// Reads one item from the selected library to prove the key can actually read
/// it (and that a group ID exists and is accessible). Returns `Total-Results`.
async fn verify_library(
    client: &reqwest::Client,
    api_key: &str,
    library_type: &str,
    library_id: i64,
    action: &str,
) -> AppResult<Option<i64>> {
    let url = reqwest::Url::parse_with_params(
        &library_url(library_type, library_id, "items/top")?,
        &[("format", "json"), ("limit", "1")],
    )
    .map_err(|error| AppError::Other(format!("cannot build the Zotero request: {error}")))?;
    let response = zotero_get(client, url, api_key, action).await?;
    let total = header_i64(response.headers(), "total-results");
    let _ = response.bytes().await;
    Ok(total)
}

async fn load_stored_credential() -> AppResult<StoredCredential> {
    let raw = secrets::read_for_job(CONNECTOR_ID).await.map_err(|_| {
        AppError::Validation(
            "Zotero is not connected. Add an API key in Settings → Connectors.".into(),
        )
    })?;
    parse_stored_credential(&raw)
}

// ---------------------------------------------------------------------------
// Tauri commands
// ---------------------------------------------------------------------------

/// Returns the stored connection summary without ever exposing the API key.
#[tauri::command]
pub async fn connector_zotero_status(state: SharedState<'_>) -> AppResult<ZoteroStatus> {
    let secret_status = secrets::status(&state.pool, CONNECTOR_ID).await?;
    if !secret_status.has_credential {
        return Ok(ZoteroStatus::disconnected());
    }
    let raw = secrets::read_for_job(CONNECTOR_ID).await.map_err(|_| {
        AppError::Other("Saved Zotero credentials are unreadable; reconnect Zotero.".into())
    })?;
    let stored = parse_stored_credential(&raw)?;
    Ok(ZoteroStatus {
        connected: true,
        user_id: Some(stored.user_id),
        username: stored.username,
        library_type: Some(stored.library_type),
        library_id: Some(stored.library_id),
        updated_at: secret_status.updated_at,
    })
}

/// Validates an API key against `/keys/current`, checks library read access,
/// and stores the credential in the OS keyring. `user_id` is optional: when
/// omitted it is detected from the key. `library_type` defaults to "user";
/// pass "group" with a numeric `library_id` to point at a group library.
#[tauri::command]
pub async fn connector_zotero_connect(
    state: SharedState<'_>,
    api_key: String,
    user_id: Option<i64>,
    library_type: Option<String>,
    library_id: Option<i64>,
) -> AppResult<ZoteroStatus> {
    let api_key = validate_api_key(&api_key)?;
    let requested_user = validate_user_id(user_id)?;
    let library_type = normalize_library_type(library_type.as_deref())?;

    let group_id = if library_type == "group" {
        let id = library_id.ok_or_else(|| {
            AppError::Validation("A Zotero group library needs a numeric group ID.".into())
        })?;
        if id <= 0 {
            return Err(AppError::Validation(
                "The Zotero group ID must be a positive number.".into(),
            ));
        }
        Some(id)
    } else {
        if let Some(id) = library_id {
            if id <= 0 {
                return Err(AppError::Validation(
                    "The Zotero user ID must be a positive number.".into(),
                ));
            }
        }
        None
    };

    let client = zotero_client()?;
    let info = fetch_key_info(&client, &api_key).await?;
    if let Some(requested) = requested_user {
        if requested != info.user_id {
            return Err(AppError::Validation(format!(
                "The user ID you entered ({requested}) does not match this API key's user ID ({}). Leave the field blank to detect it automatically.",
                info.user_id
            )));
        }
    }

    let resolved_library_id = if let Some(group_id) = group_id {
        group_id
    } else {
        if let Some(id) = library_id {
            if id != info.user_id {
                return Err(AppError::Validation(format!(
                    "The user ID you entered ({id}) does not match this API key's user ID ({}). Leave the field blank to detect it automatically.",
                    info.user_id
                )));
            }
        }
        let has_library_access = info
            .access
            .user
            .as_ref()
            .and_then(|user| user.library)
            .unwrap_or(true);
        if !has_library_access {
            return Err(AppError::Validation(
                "This Zotero API key does not have library access. Create a key with 'Allow library access' enabled on zotero.org/settings/keys.".into(),
            ));
        }
        info.user_id
    };

    verify_library(
        &client,
        &api_key,
        &library_type,
        resolved_library_id,
        "verifying access to the selected library",
    )
    .await?;

    let username = info
        .username
        .map(|name| name.trim().to_string())
        .filter(|name| !name.is_empty());
    let stored = StoredCredential {
        api_key,
        user_id: info.user_id,
        username: username.clone(),
        library_type: library_type.clone(),
        library_id: resolved_library_id,
    };
    let serialized = serde_json::to_string(&stored)
        .map_err(|error| AppError::Other(format!("cannot save Zotero credentials: {error}")))?;
    let secret_status = secrets::set(&state.pool, CONNECTOR_ID, &serialized).await?;

    Ok(ZoteroStatus {
        connected: true,
        user_id: Some(stored.user_id),
        username,
        library_type: Some(library_type),
        library_id: Some(resolved_library_id),
        updated_at: secret_status.updated_at,
    })
}

#[tauri::command]
pub async fn connector_zotero_disconnect(state: SharedState<'_>) -> AppResult<()> {
    secrets::delete(&state.pool, CONNECTOR_ID).await
}

/// Re-validates the stored credential against Zotero without modifying it.
#[tauri::command]
pub async fn connector_zotero_test(_state: SharedState<'_>) -> AppResult<ZoteroTestResult> {
    let stored = load_stored_credential().await?;
    let client = zotero_client()?;
    let info = fetch_key_info(&client, &stored.api_key).await?;
    if info.user_id != stored.user_id {
        return Err(AppError::Validation(
            "This Zotero API key belongs to a different account than the saved connection. Reconnect Zotero.".into(),
        ));
    }
    let total = verify_library(
        &client,
        &stored.api_key,
        &stored.library_type,
        stored.library_id,
        "testing the Zotero connection",
    )
    .await?;
    let username = info
        .username
        .map(|name| name.trim().to_string())
        .filter(|name| !name.is_empty())
        .or_else(|| stored.username.clone());
    let who = match &username {
        Some(name) => name.clone(),
        None => format!("user {}", stored.user_id),
    };
    let library_label = if stored.library_type == "group" {
        "group library"
    } else {
        "personal library"
    };
    let message = match total {
        Some(count) => format!(
            "Connection OK · Zotero {library_label} for {who} · {count} top-level items available"
        ),
        None => format!("Connection OK · Zotero {library_label} for {who}"),
    };
    Ok(ZoteroTestResult {
        ok: true,
        message,
        user_id: stored.user_id,
        username,
        library_type: stored.library_type,
        library_id: stored.library_id,
        item_count: total,
    })
}

/// Lists top-level references in the connected library (paginated).
#[tauri::command]
pub async fn connector_zotero_items(
    _state: SharedState<'_>,
    limit: Option<u32>,
    start: Option<u32>,
    query: Option<String>,
) -> AppResult<ZoteroItemsPage> {
    let stored = load_stored_credential().await?;
    let (limit, start) = pagination(limit, start);
    let client = zotero_client()?;
    let url = items_url(&stored, limit, start, query.as_deref())?;
    let response = zotero_get(&client, url, &stored.api_key, "reading library items").await?;
    let total_results = header_i64(response.headers(), "total-results");
    let library_version = header_i64(response.headers(), "last-modified-version");
    let value: serde_json::Value = response.json().await.map_err(|error| {
        AppError::Other(format!(
            "Zotero returned an unreadable items response: {error}"
        ))
    })?;
    let items = parse_items_response(&value)?;
    Ok(ZoteroItemsPage {
        items,
        total_results,
        start,
        limit,
        library_version,
    })
}

/// Lists the personal library and any group libraries visible to the key.
#[tauri::command]
pub async fn connector_zotero_libraries(_state: SharedState<'_>) -> AppResult<Vec<ZoteroLibrary>> {
    let stored = load_stored_credential().await?;
    let client = zotero_client()?;
    let url = reqwest::Url::parse_with_params(
        &format!("{API_BASE}/users/{}/groups", stored.user_id),
        &[("format", "json"), ("limit", "100")],
    )
    .map_err(|error| AppError::Other(format!("cannot build the Zotero request: {error}")))?;
    let response = zotero_get(&client, url, &stored.api_key, "reading group libraries").await?;
    let value: serde_json::Value = response.json().await.map_err(|error| {
        AppError::Other(format!("Zotero returned an unreadable group list: {error}"))
    })?;
    let groups = parse_groups(&value);

    let personal_name = stored
        .username
        .as_ref()
        .map(|name| format!("{name}'s Library"))
        .unwrap_or_else(|| "Personal Library".into());
    let mut libraries = vec![ZoteroLibrary {
        kind: "user".into(),
        id: stored.user_id,
        name: personal_name,
        selected: stored.library_type == "user",
    }];
    for (id, name) in groups {
        libraries.push(ZoteroLibrary {
            kind: "group".into(),
            id,
            name,
            selected: stored.library_type == "group" && stored.library_id == id,
        });
    }
    Ok(libraries)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn api_headers_carry_version_and_key() {
        let headers = api_headers("P9NiFoyLeZu2bZNvvuQPDWsd").expect("headers");
        assert_eq!(
            headers
                .get("zotero-api-version")
                .and_then(|value| value.to_str().ok()),
            Some("3")
        );
        assert_eq!(
            headers
                .get("zotero-api-key")
                .and_then(|value| value.to_str().ok()),
            Some("P9NiFoyLeZu2bZNvvuQPDWsd")
        );
    }

    #[test]
    fn api_key_validation_trims_and_rejects_unsafe_values() {
        assert_eq!(
            validate_api_key("  P9NiFoyLeZu2bZNvvuQPDWsd  ").unwrap(),
            "P9NiFoyLeZu2bZNvvuQPDWsd"
        );
        for bad in [
            "",
            "   ",
            "key with spaces",
            "bad\r\nX-Injected: 1",
            "clé",
            &"A".repeat(129),
        ] {
            assert!(validate_api_key(bad).is_err(), "should reject {bad:?}");
        }
    }

    #[test]
    fn user_id_validation_requires_positive_numbers() {
        assert_eq!(validate_user_id(None).unwrap(), None);
        assert_eq!(validate_user_id(Some(475425)).unwrap(), Some(475425));
        assert!(validate_user_id(Some(0)).is_err());
        assert!(validate_user_id(Some(-1)).is_err());
    }

    #[test]
    fn library_prefixes_match_zotero_library_urls() {
        assert_eq!(library_prefix("user", 475425).unwrap(), "users/475425");
        assert_eq!(library_prefix("group", 42).unwrap(), "groups/42");
        assert!(library_prefix("team", 42).is_err());
        assert!(library_prefix("user", 0).is_err());
        assert_eq!(
            library_url("user", 475425, "items/top").unwrap(),
            "https://api.zotero.org/users/475425/items/top"
        );
    }

    #[test]
    fn key_info_parses_zotero_keys_current_fixture() {
        let fixture = json!({
            "userID": 123456,
            "username": "zuser",
            "access": {
                "user": { "library": true, "files": true, "notes": true, "write": false },
                "groups": { "all": { "library": true, "write": false } }
            }
        });
        let info = parse_key_info(&fixture).expect("key info");
        assert_eq!(info.user_id, 123456);
        assert_eq!(info.username.as_deref(), Some("zuser"));
        assert_eq!(
            info.access.user.as_ref().and_then(|user| user.library),
            Some(true)
        );
    }

    #[test]
    fn key_info_rejects_missing_user_id() {
        assert!(parse_key_info(&json!({ "username": "zuser" })).is_err());
        assert!(parse_key_info(&json!({ "userID": 0 })).is_err());
    }

    #[test]
    fn stored_credential_roundtrips_without_exposing_key_in_status() {
        let credential = StoredCredential {
            api_key: "SECRETKEY123".into(),
            user_id: 123456,
            username: Some("zuser".into()),
            library_type: "user".into(),
            library_id: 123456,
        };
        let raw = serde_json::to_string(&credential).unwrap();
        assert_eq!(parse_stored_credential(&raw).unwrap(), credential);

        let status = ZoteroStatus {
            connected: true,
            user_id: Some(credential.user_id),
            username: credential.username.clone(),
            library_type: Some(credential.library_type.clone()),
            library_id: Some(credential.library_id),
            updated_at: Some("2026-01-01T00:00:00Z".into()),
        };
        let json = serde_json::to_string(&status).unwrap();
        assert!(!json.contains("SECRETKEY123"));
        assert!(json.contains("\"userID\":123456"));
        assert!(json.contains("\"updatedAt\""));
    }

    #[test]
    fn stored_credential_rejects_corrupt_json_and_old_user_library_id() {
        assert!(parse_stored_credential("not json").is_err());
        let raw = json!({
            "apiKey": "ABC123",
            "userID": 77,
            "libraryType": "user",
            "libraryID": 0
        })
        .to_string();
        let parsed = parse_stored_credential(&raw).unwrap();
        assert_eq!(parsed.library_id, 77, "user library falls back to userID");
    }

    #[test]
    fn pagination_clamps_to_zotero_limits() {
        assert_eq!(pagination(None, None), (25, 0));
        assert_eq!(pagination(Some(0), Some(10)), (1, 10));
        assert_eq!(pagination(Some(500), Some(3)), (100, 3));
    }

    #[test]
    fn items_url_uses_top_level_items_and_search_query() {
        let credential = StoredCredential {
            api_key: "ABC123".into(),
            user_id: 123,
            username: None,
            library_type: "group".into(),
            library_id: 456,
        };
        let url = items_url(&credential, 50, 100, Some("writing systems")).unwrap();
        assert_eq!(url.path(), "/groups/456/items/top");
        let query: std::collections::HashMap<_, _> = url.query_pairs().into_owned().collect();
        assert_eq!(query.get("limit").map(String::as_str), Some("50"));
        assert_eq!(query.get("start").map(String::as_str), Some("100"));
        assert_eq!(query.get("q").map(String::as_str), Some("writing systems"));
        assert_eq!(query.get("format").map(String::as_str), Some("json"));
    }

    #[test]
    fn items_response_is_reduced_to_reference_fields() {
        let fixture = json!([
            {
                "key": "X42A7DEE",
                "version": 7,
                "data": {
                    "itemType": "journalArticle",
                    "title": "A Study",
                    "creators": [
                        { "creatorType": "author", "firstName": "Ada", "lastName": "Lovelace" },
                        { "creatorType": "editor", "name": "Editor Org" }
                    ],
                    "date": "1843",
                    "url": "https://example.org/a",
                    "DOI": "10.1000/xyz",
                    "publicationTitle": "Notes",
                    "abstractNote": "About engines.",
                    "tags": [{ "tag": "math" }, { "tag": "  " }],
                    "dateModified": "2026-01-01T00:00:00Z"
                }
            }
        ]);
        let items = parse_items_response(&fixture).unwrap();
        assert_eq!(items.len(), 1);
        let item = &items[0];
        assert_eq!(item.key, "X42A7DEE");
        assert_eq!(item.version, Some(7));
        assert_eq!(item.item_type, "journalArticle");
        assert_eq!(item.title, "A Study");
        assert_eq!(item.creators.len(), 2);
        assert_eq!(item.creators[0].last_name.as_deref(), Some("Lovelace"));
        assert_eq!(item.creators[1].name.as_deref(), Some("Editor Org"));
        assert_eq!(item.doi.as_deref(), Some("10.1000/xyz"));
        assert_eq!(item.tags, vec!["math".to_string()]);
    }

    #[test]
    fn groups_parse_both_flat_and_data_wrapped_shapes() {
        let fixture = json!([
            { "id": 10, "name": "Flat Group" },
            { "id": 11, "data": { "id": 11, "name": "Wrapped Group" } },
            { "id": 0, "name": "Invalid" }
        ]);
        let groups = parse_groups(&fixture);
        assert_eq!(
            groups,
            vec![
                (10, "Flat Group".to_string()),
                (11, "Wrapped Group".to_string())
            ]
        );
    }

    #[test]
    fn total_results_header_parses_or_returns_none() {
        let mut headers = HeaderMap::new();
        headers.insert("total-results", HeaderValue::from_static("5040"));
        assert_eq!(header_i64(&headers, "total-results"), Some(5040));
        assert_eq!(header_i64(&headers, "missing"), None);
    }
}
