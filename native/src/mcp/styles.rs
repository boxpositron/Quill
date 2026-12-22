//! The writing style tools: named styles, the active one, and a local analysis of samples.

use quill_core::style;
use quill_core::workspace::{self, WritingStyle};
use rmcp::handler::server::wrapper::Parameters;
use rmcp::{schemars, tool, tool_router};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{Kahku, Reply, pretty};

#[derive(Deserialize, schemars::JsonSchema)]
struct StyleId {
    /// The style's id, from list_styles.
    id: String,
}

#[derive(Deserialize, schemars::JsonSchema)]
struct AnalyzeSamples {
    /// Passages of the writer's own writing, a few paragraphs each.
    samples: Vec<String>,
}

#[derive(Deserialize, schemars::JsonSchema)]
struct CreateStyle {
    /// The style's name.
    name: String,
    /// One line on what it is for.
    description: Option<String>,
    /// The profile: {"voice": "one sentence", "rules": ["..."], "avoid": ["..."], "traits": {"formality": 0.4}}. Left
    /// out, it is worked out from the samples as analyze_style_samples does.
    profile: Option<Value>,
    /// Passages of writing in this style.
    samples: Option<Vec<String>>,
}

#[derive(Deserialize, schemars::JsonSchema)]
struct UpdateStyle {
    /// The style's id.
    id: String,
    /// A new name.
    name: Option<String>,
    /// A new description.
    description: Option<String>,
    /// The complete new profile, in the shape create_style takes.
    profile: Option<Value>,
    /// The complete new list of samples.
    samples: Option<Vec<String>>,
}

#[derive(Deserialize, schemars::JsonSchema)]
struct CopyStyle {
    /// The style to copy.
    id: String,
    /// The copy's name. Defaults to the original's name followed by "copy".
    name: Option<String>,
}

#[derive(Deserialize, schemars::JsonSchema)]
struct ActivateStyle {
    /// The style to make active. Leave out to turn styles off.
    id: Option<String>,
}

#[derive(Serialize)]
struct Summary<'a> {
    id: &'a str,
    name: &'a str,
    description: &'a str,
    active: bool,
}

#[tool_router(router = style_tools, vis = "pub(super)")]
impl Kahku {
    #[tool(description = "List the writing styles as JSON (id, name, description, active). At most one is active.")]
    async fn list_styles(&self) -> Reply {
        let styles = workspace::list_styles(&self.pool).await?;
        let rows: Vec<Summary> = styles
            .iter()
            .map(|s| Summary { id: &s.id, name: &s.name, description: &s.description, active: s.active })
            .collect();
        pretty(&rows)
    }

    #[tool(
        description = "Read a writing style: the instructions to follow when writing in it, then its full profile and \
                       samples as JSON."
    )]
    async fn get_style(&self, Parameters(p): Parameters<StyleId>) -> Reply {
        let style = workspace::get_style(&self.pool, &p.id).await?;
        Ok(format!("{}\n\n{}", workspace::style_instructions(&style), pretty(&style)?))
    }

    #[tool(description = "Measure a writer's samples on this machine, with no AI: sentence length, contractions, \
                       person, adverbs, passive voice, dashes, vocabulary, and a profile (voice, rules, avoid, \
                       traits) found from them. Saves nothing; pass the profile to create_style or update_style.")]
    async fn analyze_style_samples(&self, Parameters(p): Parameters<AnalyzeSamples>) -> Reply {
        pretty(&style::analyze(&p.samples))
    }

    #[tool(description = "Create a writing style. Without a profile, one is worked out from the samples. Returns the \
                       saved style as JSON; it is not active until activate_style.")]
    async fn create_style(&self, Parameters(p): Parameters<CreateStyle>) -> Reply {
        let samples = p.samples.unwrap_or_default();
        let profile = p.profile.unwrap_or_else(|| style::analyze(&samples));
        let saved = workspace::save_style(
            &self.pool,
            WritingStyle {
                name: p.name,
                description: p.description.unwrap_or_default(),
                profile,
                samples,
                ..Default::default()
            },
        )
        .await?;
        pretty(&saved)
    }

    #[tool(
        description = "Change a writing style's name, description, profile or samples; fields left out keep their value."
    )]
    async fn update_style(&self, Parameters(p): Parameters<UpdateStyle>) -> Reply {
        let existing = workspace::get_style(&self.pool, &p.id).await?;
        let style = WritingStyle {
            name: p.name.unwrap_or(existing.name),
            description: p.description.unwrap_or(existing.description),
            profile: p.profile.unwrap_or(existing.profile),
            samples: p.samples.unwrap_or(existing.samples),
            ..existing
        };
        pretty(&workspace::save_style(&self.pool, style).await?)
    }

    #[tool(description = "Copy a writing style under a new name, inactive, to adjust without losing the original.")]
    async fn copy_style(&self, Parameters(p): Parameters<CopyStyle>) -> Reply {
        pretty(&workspace::copy_style(&self.pool, &p.id, p.name.as_deref().unwrap_or_default()).await?)
    }

    #[tool(description = "Make a writing style the active one, or turn styles off when no id is given.")]
    async fn activate_style(&self, Parameters(p): Parameters<ActivateStyle>) -> Reply {
        workspace::set_active_style(&self.pool, p.id.as_deref()).await?;
        Ok(match p.id {
            Some(id) => format!("Style {id} is now active."),
            None => "No style is active.".into(),
        })
    }

    #[tool(description = "Delete a writing style.")]
    async fn delete_style(&self, Parameters(p): Parameters<StyleId>) -> Reply {
        workspace::delete_style(&self.pool, &p.id).await?;
        Ok(format!("Deleted style {}.", p.id))
    }
}
