//! A document's body as Markdown for the agent, and the agent's Markdown written back the
//! way the editor stores a body: a Yjs update appended to the document's log (so the update
//! history and Yjs merging behave as for any edit), the HTML mirror kept in step, and the
//! draft before the change kept as a version.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use quill_core::documents::{self, Document, UpdateDocument};
use quill_core::ydoc::{self, YdocState};
use serde_json::Value;
use sqlx::SqlitePool;

use super::{Failure, Kahku};
use crate::doc::{QuillDoc, html, markdown, mirror};
use crate::{import, local, ui, versions};

/// How many updates a document may accumulate before they are folded into a snapshot.
const COMPACT_AT: i64 = 250;
const WRITER: &str = "mcp";

#[derive(Clone, Copy)]
pub enum Mode {
    /// The new text becomes the whole body.
    Replace,
    /// The new text goes after what is there.
    Append,
}

/// The body as Markdown. A document the editor never opened has no Yjs state yet, so its HTML
/// mirror is read instead, as the editor does when it first opens it.
pub async fn markdown_of(pool: &SqlitePool, id: &str) -> Result<String, Failure> {
    let doc = documents::get(pool, id).await?;
    let stored = QuillDoc::from_state(&ydoc::load(pool, id).await?)?;
    if stored.is_empty() && !doc.content.trim().is_empty() {
        return Ok(html::to_prosemirror(&doc.content)
            .map_or_else(|| ui::strip_html(&doc.content), |body| markdown::to_markdown(&body)));
    }
    Ok(markdown::to_markdown(&stored.to_prosemirror()))
}

/// What editing the stored body produced, ready to persist.
struct Edit {
    update: Option<Vec<u8>>,
    html: String,
    snapshot: (Vec<u8>, Vec<u8>),
    before_html: String,
    before: Option<Value>,
}

fn edit(doc: &Document, state: &YdocState, body: &Value, mode: Mode) -> Result<Edit, Failure> {
    let stored = QuillDoc::from_state(state)?;
    let unopened = stored.is_empty() && !doc.content.trim().is_empty();
    let (before_html, before) = if unopened {
        (doc.content.clone(), html::to_prosemirror(&doc.content))
    } else {
        let before = stored.to_prosemirror();
        (mirror::to_html(&before), Some(before))
    };
    match mode {
        Mode::Replace => stored.replace_body(body),
        Mode::Append => {
            if unopened {
                let existing = before.as_ref().ok_or(
                    "The document's existing text has formatting that cannot be extended here, so nothing was written. Use write_document to replace it.",
                )?;
                stored.insert_body(existing);
            }
            stored.insert_body(body);
        }
    }
    Ok(Edit {
        update: stored.take_update(),
        html: mirror::to_html(&stored.to_prosemirror()),
        snapshot: stored.snapshot(),
        before_html,
        before,
    })
}

impl Kahku {
    /// Writes Markdown into a document's body, refusing text the editor could not store
    /// without losing part of it.
    pub(super) async fn write_body(&self, id: &str, markdown: &str, mode: Mode) -> Result<(), Failure> {
        let doc = documents::get(&self.pool, id).await?;
        if doc.deleted_at.is_some() {
            return Err(format!("document {id} is in the trash; restore it in kahku before editing it").into());
        }
        let body = html::to_prosemirror(&import::markdown_to_html(markdown)).ok_or(
            "This Markdown has formatting the editor cannot store without losing part of it, so nothing was written. \
             Use headings, paragraphs, lists, quotes, code blocks, links, bold and italic.",
        )?;
        let state = ydoc::load(&self.pool, id).await?;
        let edit = edit(&doc, &state, &body, mode)?;

        let mut history = versions::load(&self.data_dir, id);
        if versions::record(&mut history, &edit.before_html, edit.before.as_ref(), local::now_ms(), true)
            && let Err(e) = local::store(&self.data_dir, "versions", id, &history)
        {
            eprintln!("quill-native mcp: the version before this change could not be saved: {e}");
        }

        let appended = match &edit.update {
            Some(bytes) => Some(ydoc::append_update(&self.pool, id, &BASE64.encode(bytes), WRITER).await?),
            None => None,
        };
        let mirror = UpdateDocument {
            id: id.to_string(),
            content: Some(edit.html.clone()),
            content_format: Some("html".into()),
            ..Default::default()
        };
        documents::update(&self.pool, mirror).await?;
        if ydoc::pending_count(&self.pool, id).await? >= COMPACT_AT {
            let covered: Vec<String> = state.updates.into_iter().map(|u| u.update_id).chain(appended).collect();
            let (snapshot, vector) = edit.snapshot;
            ydoc::compact(&self.pool, id, &BASE64.encode(snapshot), &BASE64.encode(vector), &covered).await?;
        }
        Ok(())
    }
}
