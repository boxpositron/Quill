//! The document tools: list, read, create, retitle and relabel, write, append, edit in place, say
//! where the agent is, and trash.

use quill_core::collab;
use quill_core::documents::{self, Document, NewDocument, UpdateDocument};
use rmcp::handler::server::wrapper::Parameters;
use rmcp::service::RequestContext;
use rmcp::{RoleServer, schemars, tool, tool_router};
use serde::{Deserialize, Serialize};

use super::body::{self, Mode};
use super::{Kahku, Reply, agent_name, pretty};
use crate::ui;

#[derive(Deserialize, schemars::JsonSchema)]
struct ListDocuments {
    /// Keep only documents with this status, for example "Drafts" or "Published".
    status: Option<String>,
    /// Keep only documents carrying this label.
    label: Option<String>,
    /// Keep only documents whose title or text contains this, ignoring case.
    query: Option<String>,
}

#[derive(Deserialize, schemars::JsonSchema)]
struct DocumentId {
    /// The document's id, from list_documents.
    id: String,
}

#[derive(Deserialize, schemars::JsonSchema)]
struct CreateDocument {
    /// The document's title.
    title: String,
    /// What it is, for example "Draft", "Essay" or "Notes". Defaults to "Draft".
    kind: Option<String>,
    /// Where it stands, for example "Drafts" or "Published". Defaults to "Drafts".
    status: Option<String>,
    /// Labels to file it under.
    labels: Option<Vec<String>>,
    /// The body, in Markdown.
    markdown: Option<String>,
}

#[derive(Deserialize, schemars::JsonSchema)]
struct UpdateDocumentParams {
    /// The document's id.
    id: String,
    /// A new title.
    title: Option<String>,
    /// A new kind.
    kind: Option<String>,
    /// A new status.
    status: Option<String>,
    /// The complete new list of labels; it replaces the old one.
    labels: Option<Vec<String>>,
}

#[derive(Deserialize, schemars::JsonSchema)]
struct MarkdownBody {
    /// The document's id.
    id: String,
    /// The text, in Markdown.
    markdown: String,
    /// What you are doing, in a few words, shown to the writer. Defaults to "Editing".
    status: Option<String>,
}

#[derive(Deserialize, schemars::JsonSchema)]
struct EditDocument {
    /// The document's id.
    document_id: String,
    /// The exact text to replace, as plain text without Markdown markers. It must occur exactly once in the
    /// document and sit within one paragraph.
    find: String,
    /// The text to put in its place, as plain text. Empty deletes `find`.
    replace: String,
    /// What you are doing, in a few words, shown to the writer. Defaults to "Editing".
    status: Option<String>,
}

#[derive(Deserialize, schemars::JsonSchema)]
struct SetPresence {
    /// The document's id.
    document_id: String,
    /// What you are doing, in a few words, for example "Reading" or "Rewriting the conclusion".
    status: String,
    /// A short exact passage of the document where you are working; the writer sees you there.
    near: Option<String>,
}

#[derive(Deserialize, schemars::JsonSchema)]
struct LeaveDocument {
    /// The document's id.
    document_id: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Summary<'a> {
    id: &'a str,
    title: &'a str,
    kind: &'a str,
    status: &'a str,
    labels: &'a [String],
    updated_at: &'a str,
}

impl<'a> From<&'a Document> for Summary<'a> {
    fn from(doc: &'a Document) -> Self {
        Summary {
            id: &doc.id,
            title: &doc.title,
            kind: &doc.kind,
            status: &doc.status,
            labels: &doc.collections,
            updated_at: &doc.updated_at,
        }
    }
}

fn lacks(text: &str, query: &str) -> bool {
    !text.to_lowercase().contains(query)
}

#[tool_router(router = document_tools, vis = "pub(super)")]
impl Kahku {
    #[tool(description = "List the writer's documents, newest edit first, as JSON (id, title, kind, status, labels, \
                       updatedAt). Filter by status, label or a search word. Trashed documents are left out.")]
    async fn list_documents(&self, Parameters(p): Parameters<ListDocuments>) -> Reply {
        let query = p.query.as_deref().map(str::trim).filter(|q| !q.is_empty()).map(str::to_lowercase);
        let docs: Vec<Document> = documents::list(&self.pool, false)
            .await?
            .into_iter()
            .filter(|d| p.status.as_ref().is_none_or(|s| d.status.eq_ignore_ascii_case(s)))
            .filter(|d| p.label.as_ref().is_none_or(|l| d.collections.iter().any(|c| c.eq_ignore_ascii_case(l))))
            .filter(|d| query.as_ref().is_none_or(|q| !(lacks(&d.title, q) && lacks(&ui::strip_html(&d.content), q))))
            .collect();
        pretty(&docs.iter().map(Summary::from).collect::<Vec<_>>())
    }

    #[tool(description = "Read one document: its metadata as a front matter block, then its body as Markdown. \
                       Use this before editing so changes build on what is there.")]
    async fn get_document(&self, Parameters(p): Parameters<DocumentId>) -> Reply {
        let doc = documents::get(&self.pool, &p.id).await?;
        let markdown = body::markdown_of(&self.pool, &p.id).await?;
        let labels = serde_json::to_string(&doc.collections).map_err(|e| e.to_string())?;
        Ok(format!(
            "---\nid: {}\ntitle: {}\nkind: {}\nstatus: {}\nlabels: {labels}\nupdated: {}\ntrashed: {}\n---\n\n{markdown}",
            doc.id,
            doc.title,
            doc.kind,
            doc.status,
            doc.updated_at,
            doc.deleted_at.is_some()
        ))
    }

    #[tool(
        description = "Create a document, optionally with a Markdown body. Returns its metadata as JSON, including \
                       the id to use in later calls."
    )]
    async fn create_document(
        &self,
        Parameters(p): Parameters<CreateDocument>,
        context: RequestContext<RoleServer>,
    ) -> Reply {
        let doc = documents::create(
            &self.pool,
            NewDocument { title: p.title, kind: p.kind, status: p.status, collections: p.labels, ..Default::default() },
        )
        .await?;
        if let Some(markdown) = p.markdown.filter(|m| !m.trim().is_empty()) {
            self.write_body(&doc.id, &agent_name(&context), &markdown, Mode::Replace).await?;
        }
        pretty(&Summary::from(&doc))
    }

    #[tool(description = "Change a document's title, kind, status or labels. Only the fields given change; labels \
                       replaces the whole list. The body is not touched: use write_document for that.")]
    async fn update_document(&self, Parameters(p): Parameters<UpdateDocumentParams>) -> Reply {
        let doc = documents::update(
            &self.pool,
            UpdateDocument {
                id: p.id,
                title: p.title,
                kind: p.kind,
                status: p.status,
                collections: p.labels,
                ..Default::default()
            },
        )
        .await?;
        pretty(&Summary::from(&doc))
    }

    #[tool(description = "Replace a document's whole body with Markdown. The previous text is kept in the document's \
                       version history. Refused, with nothing written, when the Markdown has formatting the editor \
                       cannot store faithfully.")]
    async fn write_document(
        &self,
        Parameters(p): Parameters<MarkdownBody>,
        context: RequestContext<RoleServer>,
    ) -> Reply {
        let agent = agent_name(&context);
        let near = self.write_body(&p.id, &agent, &p.markdown, Mode::Replace).await?;
        self.present(&p.id, &agent, p.status.as_deref().unwrap_or("Editing"), &near).await;
        Ok(format!("Replaced the body of document {}.", p.id))
    }

    #[tool(
        description = "Add Markdown (paragraphs, lists, headings) at the end of a document, keeping what is there. \
                       The previous text is kept in the document's version history."
    )]
    async fn append_to_document(
        &self,
        Parameters(p): Parameters<MarkdownBody>,
        context: RequestContext<RoleServer>,
    ) -> Reply {
        let agent = agent_name(&context);
        let near = self.write_body(&p.id, &agent, &p.markdown, Mode::Append).await?;
        self.present(&p.id, &agent, p.status.as_deref().unwrap_or("Editing"), &near).await;
        Ok(format!("Added the text to the end of document {}.", p.id))
    }

    #[tool(description = "Replace one exact passage of a document in place, leaving the rest of the body and its \
                       formatting alone, so the writer can follow the change as it lands. Prefer this to \
                       write_document for small changes. `find` is plain text (no Markdown markers) that must \
                       occur exactly once in the document and sit within one paragraph; `replace` is plain text \
                       and may be empty to delete. Refused, with nothing written, when `find` is missing, \
                       ambiguous or spans paragraphs. The previous text is kept in the version history.")]
    async fn edit_document(
        &self,
        Parameters(p): Parameters<EditDocument>,
        context: RequestContext<RoleServer>,
    ) -> Reply {
        let agent = agent_name(&context);
        let near = self.edit_body(&p.document_id, &agent, &p.find, &p.replace).await?;
        self.present(&p.document_id, &agent, p.status.as_deref().unwrap_or("Editing"), &near).await;
        Ok(format!("Replaced the text in document {}.", p.document_id))
    }

    #[tool(description = "Tell the writer what you are doing in a document and where, before or while you edit it \
                       (for example \"Reading\" or \"Rewriting the conclusion\"). `near` is a short exact passage of \
                       the document where you are working. It lapses after a few seconds, and write_document, \
                       append_to_document and edit_document refresh it.")]
    async fn set_presence(&self, Parameters(p): Parameters<SetPresence>, context: RequestContext<RoleServer>) -> Reply {
        documents::get(&self.pool, &p.document_id).await?;
        collab::set_presence(
            &self.pool,
            &p.document_id,
            &agent_name(&context),
            &p.status,
            p.near.as_deref().unwrap_or_default(),
        )
        .await?;
        Ok(format!("Showing the writer that you are in document {}.", p.document_id))
    }

    #[tool(description = "Tell the writer you are done with a document, clearing what set_presence or an edit showed.")]
    async fn leave_document(
        &self,
        Parameters(p): Parameters<LeaveDocument>,
        context: RequestContext<RoleServer>,
    ) -> Reply {
        collab::clear_presence(&self.pool, &p.document_id, &agent_name(&context)).await?;
        Ok(format!("Left document {}.", p.document_id))
    }

    #[tool(description = "Move a document to the trash. The writer can restore it from kahku.")]
    async fn trash_document(&self, Parameters(p): Parameters<DocumentId>) -> Reply {
        documents::soft_delete(&self.pool, &p.id).await?;
        Ok(format!("Moved document {} to the trash.", p.id))
    }
}
