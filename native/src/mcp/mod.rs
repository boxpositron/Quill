//! kahku as a Model Context Protocol server, so an outside agent (Claude Code, Claude
//! Desktop, Cursor) can read and write the library while kahku holds no AI keys of its own.
//!
//! `quill-native mcp` serves it over stdio against the app's database; [`start_http`] serves
//! the same tools over streamable HTTP on 127.0.0.1 behind a bearer token. Every tool goes
//! through `quill_core` (documents, Yjs updates, the workspace store), so the agent and the
//! window always see one library. The protocol owns stdout: everything else prints to stderr.

mod boards;
mod body;
mod docs;
pub(crate) mod edit;
mod http;
mod knowledge;
mod maps;
mod resources;
mod styles;
mod tags;
#[cfg(test)]
mod tests;

use std::path::PathBuf;

use quill_core::error::AppError;
use rmcp::handler::server::router::tool::ToolRouter;
use rmcp::model::{
    ContentBlock, Implementation, IntoContents, ListResourceTemplatesResult, ListResourcesResult,
    PaginatedRequestParams, ReadResourceRequestParams, ReadResourceResponse, ServerCapabilities, ServerConfig,
};
use rmcp::service::RequestContext;
use rmcp::transport::stdio;
use rmcp::{ErrorData as McpError, RoleServer, ServerHandler, ServiceExt, tool_handler};
use serde::Serialize;
use sqlx::SqlitePool;

pub use http::HttpHandle;
pub use http::start_http;

const INSTRUCTIONS: &str = "kahku is a local writing app. Documents are written in Markdown through \
    get_document, write_document and append_to_document, and carry a status and labels. Alongside them kahku keeps \
    saved links, a board per document, a knowledge bank (notes, sources and quotes, per document or shared \
    globally), mind maps and writing styles. Read the active style (resource kahku://styles/active, or \
    get_style) before drafting text for the writer, and prefer knowledge_context to gather what the writer has saved \
    for a document. Ids come from the list tools. For a small change prefer edit_document (replace one exact \
    passage in place) over write_document, so the writer can follow the change as it lands. Say what you are doing \
    with set_presence (a few words, and a passage of the document you are at) while you read or plan, and call \
    leave_document when you are done.";

/// The server: the library's database and the folder holding the per-document files beside it.
#[derive(Clone)]
pub struct Kahku {
    pool: SqlitePool,
    data_dir: PathBuf,
    tool_router: ToolRouter<Kahku>,
}

impl Kahku {
    pub fn new(pool: SqlitePool, data_dir: PathBuf) -> Self {
        let tool_router = Self::document_tools()
            + Self::tag_tools()
            + Self::link_tools()
            + Self::board_tools()
            + Self::knowledge_tools()
            + Self::map_tools()
            + Self::style_tools();
        Kahku { pool, data_dir, tool_router }
    }
}

/// Why a tool did not do what was asked, in words the agent can act on. It reaches the agent
/// as a tool result marked as an error, not as a protocol failure.
pub struct Failure(String);

impl From<AppError> for Failure {
    fn from(error: AppError) -> Self {
        Failure(error.to_string())
    }
}

impl From<String> for Failure {
    fn from(message: String) -> Self {
        Failure(message)
    }
}

impl From<&str> for Failure {
    fn from(message: &str) -> Self {
        Failure(message.to_string())
    }
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl IntoContents for Failure {
    fn into_contents(self) -> Vec<ContentBlock> {
        vec![ContentBlock::text(self.0)]
    }
}

/// The connected client's name from the MCP handshake, the identity its writes are stored under.
fn agent_name(context: &RequestContext<RoleServer>) -> String {
    context.client_info().map(|info| info.name).filter(|name| !name.trim().is_empty()).unwrap_or_else(|| "agent".into())
}

/// What a tool returns: text for the agent, or the reason it failed.
type Reply = Result<String, Failure>;

fn pretty<T: Serialize>(value: &T) -> Reply {
    serde_json::to_string_pretty(value).map_err(|e| Failure(format!("could not encode the result: {e}")))
}

#[tool_handler(router = self.tool_router)]
impl ServerHandler for Kahku {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().enable_resources().build())
            .with_server_info(Implementation::new("kahku", env!("CARGO_PKG_VERSION")))
            .with_instructions(INSTRUCTIONS)
    }

    async fn list_resources(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListResourcesResult, McpError> {
        resources::list(&self.pool).await
    }

    async fn list_resource_templates(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListResourceTemplatesResult, McpError> {
        Ok(resources::templates())
    }

    async fn read_resource(
        &self,
        request: ReadResourceRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<ReadResourceResponse, McpError> {
        resources::read(&self.pool, &request.uri).await.map(Into::into)
    }
}

/// The command-line step for `quill-native mcp` (or `--mcp`): serves MCP on stdin and stdout
/// against the app's database, opens no window, and exits when stdin closes. Does nothing
/// for any other command line.
pub fn handle_cli(args: &[String]) {
    if !args.iter().skip(1).any(|a| a == "mcp" || a == "--mcp") {
        return;
    }
    match serve_stdio(args) {
        Ok(()) => std::process::exit(0),
        Err(e) => {
            eprintln!("quill-native mcp: {e}");
            std::process::exit(1);
        }
    }
}

fn serve_stdio(args: &[String]) -> Result<(), String> {
    let dir = crate::backend::data_dir(args)?;
    let ctx = crate::backend::Ctx::open(&dir, false)?;
    let server = Kahku::new(ctx.pool.clone(), dir);
    ctx.block(async {
        let running = server.serve(stdio()).await.map_err(|e| format!("could not start the MCP server: {e}"))?;
        running.waiting().await.map(drop).map_err(|e| format!("the MCP server stopped: {e}"))
    })
}

/// A ready-to-paste `mcpServers` entry for Claude Desktop, Claude Code or Cursor that starts
/// `binary_path mcp` against the library in `data_dir`.
pub fn client_config_json(binary_path: &str, data_dir: &str) -> String {
    let config = serde_json::json!({
        "mcpServers": {
            "kahku": {
                "command": binary_path,
                "args": ["mcp"],
                "env": { "QUILL_DATA_DIR": data_dir },
            }
        }
    });
    format!("{config:#}")
}

/// Where [`start_http`] serves on `port`.
pub fn http_url(port: u16) -> String {
    format!("http://127.0.0.1:{port}/mcp")
}
