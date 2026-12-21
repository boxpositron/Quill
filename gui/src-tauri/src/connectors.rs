//! The connector commands the web panel invokes. The connectors themselves live in
//! `quill_core`, shared with the native app; these only hand them the database
//! pool and, for the OAuth sign-ins, the system browser.

use quill_core::connectors_dropbox::{self as dropbox, DropboxStatus, DropboxTestResult};
use quill_core::connectors_orcid::{self as orcid, ConnectorStatus, ConnectorTestResult};
use quill_core::connectors_zotero::{
    self as zotero, ZoteroItemsPage, ZoteroLibrary, ZoteroStatus, ZoteroTestResult,
};
use quill_core::error::AppResult;
use tauri::State;

pub(crate) fn open_in_browser(url: &str) -> Result<(), String> {
    tauri_plugin_opener::open_url(url, None::<&str>).map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn connector_dropbox_status(
    state: State<'_, crate::AppState>,
) -> AppResult<DropboxStatus> {
    dropbox::status(&state.pool).await
}

#[tauri::command]
pub async fn connector_dropbox_connect(
    state: State<'_, crate::AppState>,
) -> AppResult<DropboxStatus> {
    dropbox::connect(&state.pool, open_in_browser).await
}

#[tauri::command]
pub async fn connector_dropbox_disconnect(state: State<'_, crate::AppState>) -> AppResult<()> {
    dropbox::disconnect(&state.pool).await
}

#[tauri::command]
pub async fn connector_dropbox_test(
    state: State<'_, crate::AppState>,
) -> AppResult<DropboxTestResult> {
    dropbox::test_connection(&state.pool).await
}

/// Public status: whether connected and the non-secret profile summary.
#[tauri::command]
pub async fn connector_orcid_status(
    state: State<'_, crate::AppState>,
) -> AppResult<ConnectorStatus> {
    orcid::status(&state.pool).await
}

/// Runs the ORCID OAuth authorization-code flow in the system browser.
#[tauri::command]
pub async fn connector_orcid_connect(
    state: State<'_, crate::AppState>,
) -> AppResult<ConnectorStatus> {
    orcid::connect(&state.pool, open_in_browser).await
}

#[tauri::command]
pub async fn connector_orcid_disconnect(state: State<'_, crate::AppState>) -> AppResult<()> {
    orcid::disconnect(&state.pool).await
}

#[tauri::command]
pub async fn connector_orcid_test(
    state: State<'_, crate::AppState>,
) -> AppResult<ConnectorTestResult> {
    orcid::test_connection(&state.pool).await
}

/// The stored connection summary, never the API key.
#[tauri::command]
pub async fn connector_zotero_status(state: State<'_, crate::AppState>) -> AppResult<ZoteroStatus> {
    zotero::status(&state.pool).await
}

/// Validates an API key and stores it in the OS keyring.
#[tauri::command]
pub async fn connector_zotero_connect(
    state: State<'_, crate::AppState>,
    api_key: String,
    user_id: Option<i64>,
    library_type: Option<String>,
    library_id: Option<i64>,
) -> AppResult<ZoteroStatus> {
    zotero::connect(&state.pool, api_key, user_id, library_type, library_id).await
}

#[tauri::command]
pub async fn connector_zotero_disconnect(state: State<'_, crate::AppState>) -> AppResult<()> {
    zotero::disconnect(&state.pool).await
}

#[tauri::command]
pub async fn connector_zotero_test() -> AppResult<ZoteroTestResult> {
    zotero::test_connection().await
}

#[tauri::command]
pub async fn connector_zotero_items(
    limit: Option<u32>,
    start: Option<u32>,
    query: Option<String>,
) -> AppResult<ZoteroItemsPage> {
    zotero::items(limit, start, query).await
}

#[tauri::command]
pub async fn connector_zotero_libraries() -> AppResult<Vec<ZoteroLibrary>> {
    zotero::libraries().await
}
