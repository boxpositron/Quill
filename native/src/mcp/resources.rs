//! The MCP resources: every document as Markdown at `kahku://documents/{id}`, and the active
//! writing style's instructions at `kahku://styles/active`.

use quill_core::{documents, workspace};
use rmcp::ErrorData as McpError;
use rmcp::model::{
    ListResourceTemplatesResult, ListResourcesResult, ReadResourceResult, Resource, ResourceContents, ResourceTemplate,
};
use serde_json::json;
use sqlx::SqlitePool;

use super::body;

const DOCUMENT_PREFIX: &str = "kahku://documents/";
const ACTIVE_STYLE: &str = "kahku://styles/active";

pub async fn list(pool: &SqlitePool) -> Result<ListResourcesResult, McpError> {
    let docs = documents::list(pool, false).await.map_err(internal)?;
    let mut resources = vec![
        Resource::new(ACTIVE_STYLE, "Active writing style")
            .with_description("How the writer wants new text to sound; follow it when drafting for them.")
            .with_mime_type("text/plain"),
    ];
    resources.extend(docs.iter().map(|doc| {
        Resource::new(format!("{DOCUMENT_PREFIX}{}", doc.id), doc.title.clone()).with_mime_type("text/markdown")
    }));
    Ok(ListResourcesResult { resources, ..Default::default() })
}

pub fn templates() -> ListResourceTemplatesResult {
    ListResourceTemplatesResult {
        resource_templates: vec![
            ResourceTemplate::new(format!("{DOCUMENT_PREFIX}{{id}}"), "document").with_mime_type("text/markdown"),
        ],
        ..Default::default()
    }
}

pub async fn read(pool: &SqlitePool, uri: &str) -> Result<ReadResourceResult, McpError> {
    let (text, mime) = if uri == ACTIVE_STYLE {
        let text = match workspace::active_style(pool).await.map_err(internal)? {
            Some(style) => workspace::style_instructions(&style),
            None => "No writing style is active.".to_string(),
        };
        (text, "text/plain")
    } else if let Some(id) = uri.strip_prefix(DOCUMENT_PREFIX) {
        let text = body::markdown_of(pool, id).await.map_err(|e| missing(uri, e.to_string()))?;
        (text, "text/markdown")
    } else {
        return Err(missing(uri, "unknown resource".into()));
    };
    Ok(ReadResourceResult::new(vec![ResourceContents::text(text, uri).with_mime_type(mime)]))
}

fn internal(error: quill_core::error::AppError) -> McpError {
    McpError::internal_error(error.to_string(), None)
}

fn missing(uri: &str, reason: String) -> McpError {
    McpError::resource_not_found(reason, Some(json!({ "uri": uri })))
}
