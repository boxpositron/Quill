//! The board tools: a document's columns of cards for arranging ideas and research.

use std::fmt::Write as _;

use quill_core::documents;
use quill_core::workspace::{self, Board};
use rmcp::handler::server::wrapper::Parameters;
use rmcp::{schemars, tool, tool_router};
use serde::Deserialize;

use super::{Failure, Kahku, Reply, pretty};

#[derive(Deserialize, schemars::JsonSchema)]
struct OnDocument {
    /// The document's id.
    document_id: String,
}

#[derive(Deserialize, schemars::JsonSchema)]
struct AddCard {
    /// The document's id.
    document_id: String,
    /// The column to add to: its id or its title (for example "Ideas").
    column: String,
    /// The card's title.
    title: String,
    /// A longer note on the card.
    note: Option<String>,
}

#[derive(Deserialize, schemars::JsonSchema)]
struct MoveCard {
    /// The document's id.
    document_id: String,
    /// The card's id, from get_board.
    card_id: String,
    /// The column to move it to: its id or its title.
    column: String,
    /// Its place in that column, counting from 0. Defaults to the end.
    index: Option<usize>,
}

#[derive(Deserialize, schemars::JsonSchema)]
struct RemoveCard {
    /// The document's id.
    document_id: String,
    /// The card's id, from get_board.
    card_id: String,
}

#[derive(Deserialize, schemars::JsonSchema)]
struct RenameColumn {
    /// The document's id.
    document_id: String,
    /// The column: its id or its current title.
    column: String,
    /// The new title.
    title: String,
}

#[derive(Deserialize, schemars::JsonSchema)]
struct AddColumn {
    /// The document's id.
    document_id: String,
    /// The new column's title.
    title: String,
    /// Where it goes, counting from 0. Defaults to the end.
    position: Option<usize>,
}

/// The column an agent named by id or by title (ignoring case).
fn column_index(board: &Board, name: &str) -> Result<usize, Failure> {
    let name = name.trim();
    board
        .columns
        .iter()
        .position(|c| c.id == name)
        .or_else(|| board.columns.iter().position(|c| c.title.eq_ignore_ascii_case(name)))
        .ok_or_else(|| {
            let titles: Vec<&str> = board.columns.iter().map(|c| c.title.as_str()).collect();
            format!("no column is called \"{name}\"; the columns are {}", titles.join(", ")).into()
        })
}

fn outline(title: &str, board: &Board) -> String {
    let mut out = format!("Board for \"{title}\"\n");
    for column in &board.columns {
        let _ = writeln!(out, "\n## {} (column {})", column.title, column.id);
        for card in &column.cards {
            let note = if card.note.is_empty() { String::new() } else { format!(": {}", card.note) };
            let _ = writeln!(out, "- {}{note} (card {})", card.title, card.id);
        }
    }
    out
}

impl Kahku {
    /// Changes a document's board and saves it, returning what the change reports.
    async fn edit_board<T>(
        &self,
        document_id: &str,
        change: impl FnOnce(&mut Board) -> Result<T, Failure>,
    ) -> Result<T, Failure> {
        documents::get(&self.pool, document_id).await?;
        let mut board = workspace::get_board(&self.pool, document_id).await?;
        let result = change(&mut board)?;
        workspace::save_board(&self.pool, document_id, &board).await?;
        Ok(result)
    }
}

#[tool_router(router = board_tools, vis = "pub(super)")]
impl Kahku {
    #[tool(
        description = "Read a document's board: first a readable outline with the id of every column and card, then \
                       the board as JSON. A document that has no board yet starts with Ideas, Research, Drafting and \
                       Done."
    )]
    async fn get_board(&self, Parameters(p): Parameters<OnDocument>) -> Reply {
        let doc = documents::get(&self.pool, &p.document_id).await?;
        let board = workspace::get_board(&self.pool, &p.document_id).await?;
        Ok(format!("{}\n{}", outline(&doc.title, &board), pretty(&board)?))
    }

    #[tool(description = "Add a card to a column of a document's board. Returns the new card's id.")]
    async fn add_card(&self, Parameters(p): Parameters<AddCard>) -> Reply {
        let id = self
            .edit_board(&p.document_id, |board| {
                let column = column_index(board, &p.column)?;
                board
                    .add_card(column, &p.title, p.note.as_deref().unwrap_or_default())
                    .ok_or_else(|| "A card needs a title".into())
            })
            .await?;
        Ok(format!("Added card {id}."))
    }

    #[tool(description = "Move a card to a column of the board, to a place in it (the end by default).")]
    async fn move_card(&self, Parameters(p): Parameters<MoveCard>) -> Reply {
        self.edit_board(&p.document_id, |board| {
            let column = column_index(board, &p.column)?;
            match board.move_card(&p.card_id, column, p.index.unwrap_or(usize::MAX)) {
                true => Ok(()),
                false => Err(format!("no card has id {}", p.card_id).into()),
            }
        })
        .await?;
        Ok(format!("Moved card {}.", p.card_id))
    }

    #[tool(description = "Remove a card from a document's board.")]
    async fn remove_card(&self, Parameters(p): Parameters<RemoveCard>) -> Reply {
        self.edit_board(&p.document_id, |board| match board.remove_card(&p.card_id) {
            true => Ok(()),
            false => Err(format!("no card has id {}", p.card_id).into()),
        })
        .await?;
        Ok(format!("Removed card {}.", p.card_id))
    }

    #[tool(description = "Rename a column of a document's board.")]
    async fn rename_column(&self, Parameters(p): Parameters<RenameColumn>) -> Reply {
        self.edit_board(&p.document_id, |board| {
            let id = board.columns[column_index(board, &p.column)?].id.clone();
            match board.rename_column(&id, &p.title) {
                true => Ok(()),
                false => Err("A column needs a title".into()),
            }
        })
        .await?;
        Ok(format!("Renamed the column to \"{}\".", p.title.trim()))
    }

    #[tool(
        description = "Add an empty column to a document's board, at a place in it (the end by default). Returns the new column's id."
    )]
    async fn add_column(&self, Parameters(p): Parameters<AddColumn>) -> Reply {
        let id = self
            .edit_board(&p.document_id, |board| {
                board
                    .add_column(&p.title, p.position.unwrap_or(usize::MAX))
                    .ok_or_else(|| "A column needs a title".into())
            })
            .await?;
        Ok(format!("Added column {id}."))
    }
}
