//! The MCP server driven the way an agent drives it: through the SDK's own client, over an
//! in-memory pipe, against a library in a temporary folder.

use std::time::Duration;

use quill_core::ydoc;
use rmcp::model::{CallToolRequestParams, ClientCapabilities, ClientConfig, Implementation, ReadResourceRequestParams};
use rmcp::service::RunningService;
use rmcp::{RoleClient, ServiceExt};
use serde_json::{Value, json};
use sqlx::SqlitePool;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

mod collab;
mod workspace;

use super::{Kahku, client_config_json, http_url, start_http};
use crate::doc::QuillDoc;
use crate::versions;

/// Long enough for a slow machine, short enough that a hung server fails the test.
const BOUND: Duration = Duration::from_secs(30);

struct Harness {
    client: RunningService<RoleClient, ClientConfig>,
    pool: SqlitePool,
    dir: tempfile::TempDir,
}

async fn open() -> (SqlitePool, tempfile::TempDir) {
    let dir = tempfile::tempdir().expect("temp dir");
    let pool = quill_core::db::init_pool_at(&dir.path().join("quill.db")).await.expect("pool");
    quill_core::workspace::ensure_schema(&pool).await.expect("schema");
    (pool, dir)
}

async fn harness() -> Harness {
    harness_as(Implementation::new("test-agent", "1")).await
}

/// A server and a client that introduces itself as `client_info` in the handshake.
async fn harness_as(client_info: Implementation) -> Harness {
    let (pool, dir) = open().await;
    let (server_end, client_end) = tokio::io::duplex(1 << 16);
    let server = Kahku::new(pool.clone(), dir.path().to_path_buf());
    tokio::spawn(async move {
        if let Ok(running) = server.serve(server_end).await {
            let _ = running.waiting().await;
        }
    });
    let client = ClientConfig::new(ClientCapabilities::default(), client_info);
    let client =
        tokio::time::timeout(BOUND, client.serve(client_end)).await.expect("handshake in time").expect("client");
    Harness { client, pool, dir }
}

impl Harness {
    /// Calls a tool and returns (it failed, its text).
    async fn call(&self, tool: &str, arguments: Value) -> (bool, String) {
        let Value::Object(arguments) = arguments else { panic!("arguments are an object") };
        let request = CallToolRequestParams::new(tool.to_string()).with_arguments(arguments);
        let result = tokio::time::timeout(BOUND, self.client.call_tool(request)).await.expect("in time").expect("call");
        let result = serde_json::to_value(&result).expect("result");
        let text = result["content"][0]["text"].as_str().unwrap_or_default().to_string();
        (result["isError"].as_bool().unwrap_or(false), text)
    }

    /// Calls a tool that must succeed.
    async fn ok(&self, tool: &str, arguments: Value) -> String {
        let (failed, text) = self.call(tool, arguments).await;
        assert!(!failed, "{tool} failed: {text}");
        text
    }

    async fn json(&self, tool: &str, arguments: Value) -> Value {
        serde_json::from_str(&self.ok(tool, arguments).await).expect("JSON result")
    }

    async fn resource(&self, uri: &str) -> String {
        let read = self.client.read_resource(ReadResourceRequestParams::new(uri)).await.expect("resource");
        serde_json::to_value(&read).expect("resource")["contents"][0]["text"].as_str().unwrap_or_default().to_string()
    }

    async fn new_document(&self, title: &str, markdown: Option<&str>) -> String {
        let made = self.json("create_document", json!({ "title": title, "markdown": markdown })).await;
        made["id"].as_str().expect("id").to_string()
    }

    /// The body the editor would open: the stored Yjs state, loaded as the editor loads it.
    async fn editor_body(&self, id: &str) -> Value {
        QuillDoc::from_state(&ydoc::load(&self.pool, id).await.expect("state")).expect("loads").to_prosemirror()
    }

    async fn count(&self, tool: &str, arguments: Value) -> usize {
        self.json(tool, arguments).await.as_array().expect("a list").len()
    }
}

#[tokio::test]
async fn the_server_names_itself_and_lists_every_tool() {
    let h = harness().await;
    let info = h.client.peer_info().expect("server info");
    assert_eq!(info.server_info.as_ref().expect("server name").name, "kahku");
    let tools = h.client.list_all_tools().await.expect("tools");
    let mut names: Vec<String> = tools.into_iter().map(|t| t.name.to_string()).collect();
    names.sort();
    let mut expected = [
        "list_documents",
        "get_document",
        "create_document",
        "update_document",
        "write_document",
        "append_to_document",
        "edit_document",
        "set_presence",
        "leave_document",
        "trash_document",
        "list_tags",
        "set_tag_color",
        "rename_tag",
        "delete_tag",
        "list_links",
        "save_link",
        "delete_link",
        "get_board",
        "add_card",
        "move_card",
        "remove_card",
        "rename_column",
        "add_column",
        "search_knowledge",
        "add_knowledge",
        "update_knowledge",
        "share_knowledge",
        "delete_knowledge",
        "knowledge_context",
        "list_maps",
        "get_map",
        "create_map",
        "add_idea",
        "remove_idea",
        "rename_idea",
        "list_styles",
        "get_style",
        "analyze_style_samples",
        "create_style",
        "update_style",
        "copy_style",
        "activate_style",
        "delete_style",
    ];
    expected.sort();
    assert_eq!(names, expected);
}

#[tokio::test]
async fn a_created_document_reads_back_as_markdown_and_filters_by_status_label_and_text() {
    let h = harness().await;
    let id = h.new_document("Field notes", Some("# Heading\n\nSome **bold** words.\n\n- one\n- two")).await;
    h.ok("update_document", json!({ "id": id, "status": "Published", "labels": ["Essays"] })).await;
    h.new_document("Other", None).await;

    let read = h.ok("get_document", json!({ "id": id })).await;
    assert!(read.starts_with(&format!("---\nid: {id}\ntitle: Field notes\n")), "{read}");
    assert!(read.contains("status: Published") && read.contains("labels: [\"Essays\"]"), "{read}");
    assert!(read.contains("# Heading") && read.contains("Some **bold** words.") && read.contains("- one"), "{read}");

    assert_eq!(h.count("list_documents", json!({})).await, 2);
    for filter in [json!({ "status": "published" }), json!({ "label": "essays" }), json!({ "query": "BOLD words" })] {
        let found = h.json("list_documents", filter).await;
        assert_eq!(found.as_array().expect("list").len(), 1);
        assert_eq!(found[0]["title"], "Field notes");
    }
    assert_eq!(h.count("list_documents", json!({ "query": "absent" })).await, 0);
}

#[tokio::test]
async fn write_and_append_store_a_body_the_editor_loads_and_keep_the_version_before() {
    let h = harness().await;
    let id = h.new_document("Draft", None).await;
    assert_eq!(ydoc::pending_count(&h.pool, &id).await.expect("count"), 0);

    h.ok("write_document", json!({ "id": id, "markdown": "First paragraph." })).await;
    assert_eq!(ydoc::pending_count(&h.pool, &id).await.expect("count"), 1, "one Yjs update, like an editor save");
    let body = h.editor_body(&id).await;
    assert_eq!(body["content"][0]["type"], "paragraph");
    assert_eq!(body["content"][0]["content"][0]["text"], "First paragraph.");
    let stored = quill_core::documents::get(&h.pool, &id).await.expect("document");
    assert_eq!((stored.content.as_str(), stored.content_format.as_str()), ("<p>First paragraph.</p>", "html"));

    h.ok("append_to_document", json!({ "id": id, "markdown": "Second paragraph." })).await;
    assert_eq!(ydoc::pending_count(&h.pool, &id).await.expect("count"), 2);
    let markdown = h.ok("get_document", json!({ "id": id })).await;
    assert!(markdown.ends_with("First paragraph.\n\nSecond paragraph."), "{markdown:?}");

    h.ok("write_document", json!({ "id": id, "markdown": "Replaced." })).await;
    assert!(h.ok("get_document", json!({ "id": id })).await.ends_with("Replaced."));
    let history = versions::load(h.dir.path(), &id);
    assert_eq!(history.len(), 2, "the drafts before the append and before the replacement");
    assert!(history[0].html.contains("First paragraph.") && history[0].html.contains("Second paragraph."));
    assert!(history[1].html.contains("First paragraph.") && !history[1].html.contains("Second paragraph."));
}

#[tokio::test]
async fn formatting_the_editor_cannot_store_is_refused_and_nothing_is_written() {
    let h = harness().await;
    let id = h.new_document("Draft", Some("Keep me.")).await;
    let (failed, why) = h.call("write_document", json!({ "id": id, "markdown": "#### Too deep" })).await;
    assert!(failed && why.contains("nothing was written"), "{why}");
    assert!(h.ok("get_document", json!({ "id": id })).await.ends_with("Keep me."));

    let (failed, why) = h.call("trash_document", json!({ "id": "missing" })).await;
    assert!(failed && why.contains("not found"), "{why}");
}

#[tokio::test]
async fn a_trashed_document_leaves_the_list_and_cannot_be_written() {
    let h = harness().await;
    let id = h.new_document("Gone", None).await;
    h.ok("trash_document", json!({ "id": id })).await;
    assert_eq!(h.count("list_documents", json!({})).await, 0);
    let (failed, why) = h.call("write_document", json!({ "id": id, "markdown": "x" })).await;
    assert!(failed && why.contains("trash"), "{why}");
}

/// The status code answering an `initialize` request that carries `authorization`.
async fn http_status(port: u16, authorization: Option<&str>) -> u16 {
    let body = r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-03-26","capabilities":{},"clientInfo":{"name":"test","version":"0"}}}"#;
    let auth = authorization.map(|a| format!("Authorization: {a}\r\n")).unwrap_or_default();
    let request = format!(
        "POST /mcp HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: application/json\r\n\
         Accept: application/json, text/event-stream\r\n{auth}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let exchange = async {
        let mut stream = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.expect("connect");
        stream.write_all(request.as_bytes()).await.expect("send");
        let mut status_line = [0u8; 12];
        stream.read_exact(&mut status_line).await.expect("status line");
        String::from_utf8_lossy(&status_line[9..]).parse::<u16>().expect("status code")
    };
    tokio::time::timeout(BOUND, exchange).await.expect("an answer in time")
}

#[tokio::test]
async fn http_answers_only_requests_with_the_right_token() {
    let (pool, dir) = open().await;
    let server = start_http(pool, dir.path().to_path_buf(), 0, "s3cret".into()).expect("starts");
    let port = server.port();
    assert_eq!(http_status(port, None).await, 401);
    assert_eq!(http_status(port, Some("Bearer wrong")).await, 401);
    assert_eq!(http_status(port, Some("s3cret")).await, 401, "the Bearer scheme is required");
    assert_eq!(http_status(port, Some("Bearer s3cret")).await, 200);
    assert_eq!(http_url(port), format!("http://127.0.0.1:{port}/mcp"));
}

#[test]
fn the_client_config_starts_the_stdio_server_on_the_library() {
    let config: Value =
        serde_json::from_str(&client_config_json("/opt/kahku/quill-native", "/data/kahku")).expect("JSON");
    assert_eq!(
        config,
        json!({ "mcpServers": { "kahku": {
            "command": "/opt/kahku/quill-native", "args": ["mcp"], "env": { "QUILL_DATA_DIR": "/data/kahku" }
        } } })
    );
}
