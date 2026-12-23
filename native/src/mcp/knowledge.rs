//! The knowledge tools: notes, sources and quotes kept for a document or shared globally.

use quill_core::workspace::{self, Knowledge, Scope};
use rmcp::handler::server::wrapper::Parameters;
use rmcp::{schemars, tool, tool_router};
use serde::Deserialize;

use super::{Failure, Kahku, Reply, pretty};

const CONTEXT_ENTRIES: usize = 8;
const CONTEXT_CHARACTERS: usize = 4000;

#[derive(Deserialize, schemars::JsonSchema)]
struct SearchKnowledge {
    /// Where to look: a document id (that document's entries plus the global pool), "global" (only the global pool) or
    /// "all" (everything). Defaults to "all".
    scope: Option<String>,
    /// Words that must all appear in an entry's title, text, source or tags. Leave out to list everything in scope.
    query: Option<String>,
}

#[derive(Deserialize, schemars::JsonSchema)]
struct AddKnowledge {
    /// The document it belongs to. Leave out for a global entry.
    document_id: Option<String>,
    /// Share it with every document, not just its own.
    global: Option<bool>,
    /// "note", "source" or "quote". Defaults to "note".
    kind: Option<String>,
    /// A short title.
    title: Option<String>,
    /// The text: the note, the quotation or the summary of the source.
    body: Option<String>,
    /// Where it came from: a link, a citation, a page.
    source: Option<String>,
    /// Labels for the entry.
    tags: Option<Vec<String>>,
}

#[derive(Deserialize, schemars::JsonSchema)]
struct UpdateKnowledge {
    /// The entry's id, from search_knowledge.
    id: String,
    /// Move it to this document.
    document_id: Option<String>,
    /// "note", "source" or "quote".
    kind: Option<String>,
    /// A new title.
    title: Option<String>,
    /// New text.
    body: Option<String>,
    /// A new source.
    source: Option<String>,
    /// The complete new list of labels.
    tags: Option<Vec<String>>,
}

#[derive(Deserialize, schemars::JsonSchema)]
struct ShareKnowledge {
    /// The entry's id.
    id: String,
    /// True (the default) to share it with every document, false to keep it to its own document.
    global: Option<bool>,
}

#[derive(Deserialize, schemars::JsonSchema)]
struct KnowledgeId {
    /// The entry's id.
    id: String,
}

#[derive(Deserialize, schemars::JsonSchema)]
struct KnowledgeContext {
    /// The document being written.
    document_id: String,
    /// What the next piece of writing is about; entries that match it come first.
    query: Option<String>,
    /// The most entries to include. Defaults to 8.
    limit: Option<usize>,
}

fn scope_of(scope: &str) -> Scope<'_> {
    match scope.trim() {
        "" | "all" => Scope::All,
        "global" => Scope::Global,
        document => Scope::Document(document),
    }
}

impl Kahku {
    async fn entry(&self, id: &str) -> Result<Knowledge, Failure> {
        workspace::list_knowledge(&self.pool, Scope::All, "")
            .await?
            .into_iter()
            .find(|k| k.id == id)
            .ok_or_else(|| format!("no knowledge entry has id {id}").into())
    }
}

#[tool_router(router = knowledge_tools, vis = "pub(super)")]
impl Kahku {
    #[tool(
        description = "Search the knowledge bank (notes, sources, quotes) as JSON, newest first. scope is a document \
                       id, \"global\" or \"all\" (the default)."
    )]
    async fn search_knowledge(&self, Parameters(p): Parameters<SearchKnowledge>) -> Reply {
        let scope = p.scope.unwrap_or_default();
        pretty(&workspace::list_knowledge(&self.pool, scope_of(&scope), p.query.as_deref().unwrap_or_default()).await?)
    }

    #[tool(description = "Keep a note, source or quote for a document, or for everyone when global is true or no \
                       document is given. Needs a title or some text. Returns the saved entry as JSON.")]
    async fn add_knowledge(&self, Parameters(p): Parameters<AddKnowledge>) -> Reply {
        let entry = Knowledge {
            document_id: p.document_id,
            global: p.global.unwrap_or_default(),
            kind: p.kind.unwrap_or_else(|| "note".into()),
            title: p.title.unwrap_or_default(),
            body: p.body.unwrap_or_default(),
            source: p.source.unwrap_or_default(),
            tags: p.tags.unwrap_or_default(),
            ..Default::default()
        };
        pretty(&workspace::save_knowledge(&self.pool, entry).await?)
    }

    #[tool(
        description = "Change a knowledge entry; fields left out keep their value. Returns the saved entry as JSON."
    )]
    async fn update_knowledge(&self, Parameters(p): Parameters<UpdateKnowledge>) -> Reply {
        let existing = self.entry(&p.id).await?;
        let entry = Knowledge {
            document_id: p.document_id.or(existing.document_id),
            kind: p.kind.unwrap_or(existing.kind),
            title: p.title.unwrap_or(existing.title),
            body: p.body.unwrap_or(existing.body),
            source: p.source.unwrap_or(existing.source),
            tags: p.tags.unwrap_or(existing.tags),
            ..existing
        };
        pretty(&workspace::save_knowledge(&self.pool, entry).await?)
    }

    #[tool(
        description = "Share a knowledge entry with every document (the default), or keep it to its own document again."
    )]
    async fn share_knowledge(&self, Parameters(p): Parameters<ShareKnowledge>) -> Reply {
        let global = p.global.unwrap_or(true);
        workspace::set_knowledge_global(&self.pool, &p.id, global).await?;
        Ok(format!(
            "Entry {} is now {}.",
            p.id,
            if global { "shared with every document" } else { "kept to its document" }
        ))
    }

    #[tool(description = "Delete a knowledge entry.")]
    async fn delete_knowledge(&self, Parameters(p): Parameters<KnowledgeId>) -> Reply {
        workspace::delete_knowledge(&self.pool, &p.id).await?;
        Ok(format!("Deleted entry {}.", p.id))
    }

    #[tool(description = "The knowledge worth having in mind while writing a document, as one block of text: its own \
                       entries and the global pool, those matching the query first.")]
    async fn knowledge_context(&self, Parameters(p): Parameters<KnowledgeContext>) -> Reply {
        let limit = p.limit.unwrap_or(CONTEXT_ENTRIES);
        let text = workspace::context_for(
            &self.pool,
            &p.document_id,
            p.query.as_deref().unwrap_or_default(),
            limit,
            CONTEXT_CHARACTERS,
        )
        .await?;
        Ok(if text.is_empty() { "No knowledge is kept for this document yet.".into() } else { text })
    }
}
