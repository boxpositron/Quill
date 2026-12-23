//! The mind map tools: a central idea with ideas branching from it.

use quill_core::workspace::{self, MindMap};
use rmcp::handler::server::wrapper::Parameters;
use rmcp::{schemars, tool, tool_router};
use serde::{Deserialize, Serialize};

use super::{Failure, Kahku, Reply, pretty};

#[derive(Deserialize, schemars::JsonSchema)]
struct ListMaps {
    /// Only the maps of this document.
    document_id: Option<String>,
}

#[derive(Deserialize, schemars::JsonSchema)]
struct MapId {
    /// The map's id, from list_maps.
    id: String,
}

#[derive(Deserialize, schemars::JsonSchema)]
struct CreateMap {
    /// The map's title, which is also its central idea.
    title: String,
    /// The document the map is for.
    document_id: Option<String>,
}

#[derive(Deserialize, schemars::JsonSchema)]
struct AddIdea {
    /// The map's id.
    map_id: String,
    /// The idea to branch from, by id (from get_map). Defaults to the central idea.
    parent_id: Option<String>,
    /// The new idea.
    text: String,
}

#[derive(Deserialize, schemars::JsonSchema)]
struct IdeaId {
    /// The map's id.
    map_id: String,
    /// The idea's id, from get_map.
    idea_id: String,
}

#[derive(Deserialize, schemars::JsonSchema)]
struct RenameIdea {
    /// The map's id.
    map_id: String,
    /// The idea's id, from get_map.
    idea_id: String,
    /// What the idea says now.
    text: String,
}

#[derive(Serialize)]
struct Summary<'a> {
    id: &'a str,
    title: &'a str,
    document_id: Option<&'a str>,
    ideas: usize,
}

#[derive(Serialize)]
struct Idea<'a> {
    id: &'a str,
    text: &'a str,
    parent: Option<&'a str>,
}

impl Kahku {
    /// Changes a map and saves it, returning what the change reports.
    async fn edit_map<T>(
        &self,
        id: &str,
        change: impl FnOnce(&mut MindMap) -> Result<T, Failure>,
    ) -> Result<T, Failure> {
        let mut map = workspace::get_map(&self.pool, id).await?;
        let result = change(&mut map)?;
        workspace::save_map(&self.pool, map).await?;
        Ok(result)
    }
}

fn has_idea(map: &MindMap, id: &str) -> Result<(), Failure> {
    match map.nodes.iter().any(|n| n.id == id) {
        true => Ok(()),
        false => Err(format!("the map has no idea with id {id}").into()),
    }
}

#[tool_router(router = map_tools, vis = "pub(super)")]
impl Kahku {
    #[tool(description = "List mind maps as JSON (id, title, document, number of ideas), most recently changed first.")]
    async fn list_maps(&self, Parameters(p): Parameters<ListMaps>) -> Reply {
        let maps = workspace::list_maps(&self.pool, p.document_id.as_deref()).await?;
        let rows: Vec<Summary> = maps
            .iter()
            .map(|m| Summary {
                id: &m.id,
                title: &m.title,
                document_id: m.document_id.as_deref(),
                ideas: m.nodes.len(),
            })
            .collect();
        pretty(&rows)
    }

    #[tool(
        description = "Read a mind map: an indented outline, then every idea as JSON with its id and parent id, which \
                       the other map tools take."
    )]
    async fn get_map(&self, Parameters(p): Parameters<MapId>) -> Reply {
        let map = workspace::get_map(&self.pool, &p.id).await?;
        let ideas: Vec<Idea> =
            map.nodes.iter().map(|n| Idea { id: &n.id, text: &n.text, parent: n.parent.as_deref() }).collect();
        Ok(format!("{}\n{}\n{}", map.title, map.outline(), pretty(&ideas)?))
    }

    #[tool(description = "Create a mind map holding only its central idea. Returns its id and the central idea's id.")]
    async fn create_map(&self, Parameters(p): Parameters<CreateMap>) -> Reply {
        let map = workspace::save_map(&self.pool, MindMap::starter(&p.title, p.document_id)).await?;
        let root = map.nodes.first().map(|n| n.id.as_str()).unwrap_or_default();
        Ok(format!("Created map {} with central idea {root}.", map.id))
    }

    #[tool(
        description = "Add an idea branching from another idea (the central one by default). Returns the new idea's id."
    )]
    async fn add_idea(&self, Parameters(p): Parameters<AddIdea>) -> Reply {
        let id = self
            .edit_map(&p.map_id, |map| {
                let parent = match p.parent_id.as_deref() {
                    Some(parent) => parent.to_string(),
                    None => map.nodes.first().map(|n| n.id.clone()).ok_or("the map is empty")?,
                };
                has_idea(map, &parent)?;
                map.branch(&parent, &p.text).ok_or_else(|| "the parent idea was not found".into())
            })
            .await?;
        Ok(format!("Added idea {id}."))
    }

    #[tool(description = "Remove an idea and every idea branching from it. The central idea cannot be removed.")]
    async fn remove_idea(&self, Parameters(p): Parameters<IdeaId>) -> Reply {
        self.edit_map(&p.map_id, |map| {
            has_idea(map, &p.idea_id)?;
            if map.nodes.first().is_some_and(|root| root.id == p.idea_id) {
                return Err("the central idea cannot be removed; delete the map from kahku instead".into());
            }
            map.prune(&p.idea_id);
            Ok(())
        })
        .await?;
        Ok(format!("Removed idea {} and its branches.", p.idea_id))
    }

    #[tool(description = "Change the text of an idea.")]
    async fn rename_idea(&self, Parameters(p): Parameters<RenameIdea>) -> Reply {
        self.edit_map(&p.map_id, |map| {
            has_idea(map, &p.idea_id)?;
            for node in map.nodes.iter_mut().filter(|n| n.id == p.idea_id) {
                node.text = p.text.trim().to_string();
            }
            Ok(())
        })
        .await?;
        Ok(format!("Renamed idea {}.", p.idea_id))
    }
}
