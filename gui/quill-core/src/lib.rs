//! Quill's local core: SQLite persistence, the Yjs update store, credentials,
//! settings, providers, export, import and legacy migration.
//!
//! Nothing here depends on a UI toolkit. The Tauri app (`gui/src-tauri`) and
//! the native Rune app (`native/`) both call these modules directly, so the
//! two front ends share one source of truth for every stored byte.

pub mod account;
pub mod assist;
pub mod backup;
pub mod chat;
pub mod cli_tools;
pub mod collab;
pub mod connectors_dropbox;
pub mod connectors_orcid;
pub mod connectors_zotero;
pub mod convert;
pub mod db;
pub mod doctype;
pub mod documents;
pub mod embed;
pub mod error;
pub mod export;
pub mod images;
pub mod import;
pub mod legacy;
pub mod llm;
pub mod model_catalog;
pub mod openrouter;
pub mod pipeline;
pub mod pocketbase;
pub mod prose;
pub mod providers;
pub mod search;
pub mod secrets;
pub mod settings;
pub mod sidecar;
pub mod style;
pub mod verify;
pub mod websearch;
pub mod workspace;
pub mod ydoc;
