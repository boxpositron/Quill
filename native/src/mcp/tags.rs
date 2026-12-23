//! The tag tools (labels and their colours) and the link tools (saved references).

use quill_core::workspace::{self, Link};
use rmcp::handler::server::wrapper::Parameters;
use rmcp::{schemars, tool, tool_router};
use serde::Deserialize;

use super::{Kahku, Reply, pretty};

#[derive(Deserialize, schemars::JsonSchema)]
struct TagColor {
    /// The label.
    name: String,
    /// A CSS colour such as "#cc5500". Leave out to clear the colour. Creates the tag when no document has it yet.
    color: Option<String>,
}

#[derive(Deserialize, schemars::JsonSchema)]
struct RenameTag {
    /// The label to rename.
    from: String,
    /// Its new name. When a label with this name exists, the two merge.
    to: String,
}

#[derive(Deserialize, schemars::JsonSchema)]
struct TagName {
    /// The label.
    name: String,
}

#[derive(Deserialize, schemars::JsonSchema)]
struct ListLinks {
    /// Only links saved for this document.
    document_id: Option<String>,
    /// Only links whose address, title, note or tags contain this, ignoring case.
    query: Option<String>,
}

#[derive(Deserialize, schemars::JsonSchema)]
struct SaveLink {
    /// The id of a saved link to change; leave out to save a new one.
    id: Option<String>,
    /// The address. Required for a new link.
    url: Option<String>,
    /// A title for it.
    title: Option<String>,
    /// Why it is worth keeping.
    note: Option<String>,
    /// Labels for the link; replaces the old ones.
    tags: Option<Vec<String>>,
    /// The document it was found for.
    document_id: Option<String>,
}

#[derive(Deserialize, schemars::JsonSchema)]
struct LinkId {
    /// The saved link's id, from list_links.
    id: String,
}

#[tool_router(router = tag_tools, vis = "pub(super)")]
impl Kahku {
    #[tool(
        description = "List every label as JSON (name, colour, number of documents that carry it), including labels \
                       that only have a colour."
    )]
    async fn list_tags(&self) -> Reply {
        pretty(&workspace::list_tags(&self.pool).await?)
    }

    #[tool(description = "Give a label a colour, or clear it. Creates the label if no document carries it yet.")]
    async fn set_tag_color(&self, Parameters(p): Parameters<TagColor>) -> Reply {
        workspace::save_tag(&self.pool, &p.name, p.color.as_deref()).await?;
        Ok(format!("Saved the colour of \"{}\".", p.name.trim()))
    }

    #[tool(description = "Rename a label on every document that carries it. When the new name already exists the two \
                       labels merge, each document keeping one copy.")]
    async fn rename_tag(&self, Parameters(p): Parameters<RenameTag>) -> Reply {
        let changed = workspace::rename_tag(&self.pool, &p.from, &p.to).await?;
        Ok(format!("Renamed \"{}\" to \"{}\" on {changed} document(s).", p.from, p.to.trim()))
    }

    #[tool(description = "Remove a label from every document and forget its colour. The documents stay.")]
    async fn delete_tag(&self, Parameters(p): Parameters<TagName>) -> Reply {
        let changed = workspace::delete_tag(&self.pool, &p.name).await?;
        Ok(format!("Removed \"{}\" from {changed} document(s).", p.name))
    }
}

#[tool_router(router = link_tools, vis = "pub(super)")]
impl Kahku {
    #[tool(
        description = "List the writer's saved links as JSON, newest first, optionally for one document or matching a search."
    )]
    async fn list_links(&self, Parameters(p): Parameters<ListLinks>) -> Reply {
        let links =
            workspace::list_links(&self.pool, p.document_id.as_deref(), p.query.as_deref().unwrap_or_default()).await?;
        pretty(&links)
    }

    #[tool(description = "Save a link (address, title, note, tags, document), or change one when id is given; fields \
                       left out keep their value. Returns the saved link as JSON.")]
    async fn save_link(&self, Parameters(p): Parameters<SaveLink>) -> Reply {
        let existing = match p.id.as_deref().filter(|id| !id.is_empty()) {
            Some(id) => workspace::list_links(&self.pool, None, "")
                .await?
                .into_iter()
                .find(|l| l.id == id)
                .ok_or_else(|| format!("no saved link has id {id}"))?,
            None => Link::default(),
        };
        let link = Link {
            url: p.url.unwrap_or(existing.url),
            title: p.title.unwrap_or(existing.title),
            note: p.note.unwrap_or(existing.note),
            tags: p.tags.unwrap_or(existing.tags),
            document_id: p.document_id.or(existing.document_id),
            ..existing
        };
        pretty(&workspace::save_link(&self.pool, link).await?)
    }

    #[tool(description = "Delete a saved link.")]
    async fn delete_link(&self, Parameters(p): Parameters<LinkId>) -> Reply {
        workspace::delete_link(&self.pool, &p.id).await?;
        Ok(format!("Deleted link {}.", p.id))
    }
}
