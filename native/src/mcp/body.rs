//! A document's body as Markdown for the agent, and the agent's Markdown written back the
//! way the editor stores a body: a Yjs update appended to the document's log (so the update
//! history and Yjs merging behave as for any edit), the HTML mirror kept in step, and the
//! draft before the change kept as a version. Every update is stored under the writing
//! agent's client id, so the window can tell who made it.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use quill_core::collab;
use quill_core::documents::{self, Document, UpdateDocument};
use quill_core::ydoc::{self, YdocState};
use serde_json::Value;
use sqlx::SqlitePool;

use super::edit;
use super::{Failure, Kahku};
use crate::doc::{QuillDoc, html, markdown, mirror};
use crate::{import, local, ui, versions};

/// How many updates a document may accumulate before they are folded into a snapshot.
const COMPACT_AT: i64 = 250;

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
    /// A short passage of the body where the change landed, for the agent's presence.
    near: String,
}

/// The stored body as loaded, and what it looked like before anything changes it.
struct Stored {
    doc: QuillDoc,
    /// The editor never opened the document, so its text exists only as the HTML mirror.
    unopened: bool,
    before_html: String,
    before: Option<Value>,
}

impl Stored {
    fn read(doc: &Document, state: &YdocState) -> Result<Self, Failure> {
        let stored = QuillDoc::from_state(state)?;
        let unopened = stored.is_empty() && !doc.content.trim().is_empty();
        let (before_html, before) = if unopened {
            (doc.content.clone(), html::to_prosemirror(&doc.content))
        } else {
            let before = stored.to_prosemirror();
            (mirror::to_html(&before), Some(before))
        };
        Ok(Stored { doc: stored, unopened, before_html, before })
    }

    /// Brings an unopened document's text into the Yjs body, so a change builds on it.
    fn seed(&self) -> Result<(), Failure> {
        if self.unopened {
            let existing = self.before.as_ref().ok_or(
                "The document's existing text has formatting that cannot be extended here, so nothing was written. Use write_document to replace it.",
            )?;
            self.doc.insert_body(existing);
        }
        Ok(())
    }

    fn finish(self, near: String) -> Edit {
        Edit {
            update: self.doc.take_update(),
            html: mirror::to_html(&self.doc.to_prosemirror()),
            snapshot: self.doc.snapshot(),
            before_html: self.before_html,
            before: self.before,
            near,
        }
    }
}

fn edit(doc: &Document, state: &YdocState, body: &Value, mode: Mode) -> Result<Edit, Failure> {
    let stored = Stored::read(doc, state)?;
    let near = match mode {
        Mode::Replace => {
            stored.doc.replace_body(body);
            first_changed(stored.before.as_ref(), body)
        }
        Mode::Append => {
            stored.seed()?;
            stored.doc.insert_body(body);
            first_changed(None, body)
        }
    };
    Ok(stored.finish(near))
}

fn edit_text(doc: &Document, state: &YdocState, find: &str, replace: &str) -> Result<Edit, Failure> {
    let stored = Stored::read(doc, state)?;
    stored.seed()?;
    let near = edit::replace_once(&stored.doc, find, replace)?;
    Ok(stored.finish(near))
}

/// The text of each block that holds text directly, in document order.
fn block_texts(node: &Value, out: &mut Vec<String>) {
    let children = node["content"].as_array().map(Vec::as_slice).unwrap_or_default();
    let own: String = children.iter().filter(|c| c["type"] == "text").filter_map(|c| c["text"].as_str()).collect();
    if !own.is_empty() {
        out.push(own);
    }
    for child in children.iter().filter(|c| c["type"] != "text") {
        block_texts(child, out);
    }
}

/// The opening words of the first block of `after` that differs from the same block of
/// `before` (the first block at all when there is no `before`).
fn first_changed(before: Option<&Value>, after: &Value) -> String {
    let (mut old, mut new) = (Vec::new(), Vec::new());
    if let Some(before) = before {
        block_texts(before, &mut old);
    }
    block_texts(after, &mut new);
    let at = new.iter().zip(&old).position(|(n, o)| n != o).unwrap_or(old.len().min(new.len()));
    new.get(at).or(new.last()).map(|text| edit::opening(text)).unwrap_or_default()
}

impl Kahku {
    /// Writes Markdown into a document's body as `agent`, refusing text the editor could not
    /// store without losing part of it. Returns a short passage of the body where the change
    /// landed.
    pub(super) async fn write_body(
        &self,
        id: &str,
        agent: &str,
        markdown: &str,
        mode: Mode,
    ) -> Result<String, Failure> {
        let doc = self.editable(id).await?;
        let body = html::to_prosemirror(&import::markdown_to_html(markdown)).ok_or(
            "This Markdown has formatting the editor cannot store without losing part of it, so nothing was written. \
             Use headings, paragraphs, lists, quotes, code blocks, links, bold and italic.",
        )?;
        let state = ydoc::load(&self.pool, id).await?;
        let edit = edit(&doc, &state, &body, mode)?;
        self.persist(id, agent, state, edit).await
    }

    /// Replaces the one occurrence of `find` in a document's plain text with `replace`, as `agent`.
    /// Returns a short passage of the body where the change landed.
    pub(super) async fn edit_body(&self, id: &str, agent: &str, find: &str, replace: &str) -> Result<String, Failure> {
        let doc = self.editable(id).await?;
        let state = ydoc::load(&self.pool, id).await?;
        let edit = edit_text(&doc, &state, find, replace)?;
        self.persist(id, agent, state, edit).await
    }

    /// Says what `agent` is doing in a document and where, for a window showing it.
    /// Presence is a courtesy, so a failure to record it is logged rather than failing the tool.
    pub(super) async fn present(&self, id: &str, agent: &str, status: &str, near: &str) {
        if let Err(e) = collab::set_presence(&self.pool, id, agent, status, near).await {
            eprintln!("quill-native mcp: presence in document {id} could not be saved: {e}");
        }
    }

    async fn editable(&self, id: &str) -> Result<Document, Failure> {
        let doc = documents::get(&self.pool, id).await?;
        if doc.deleted_at.is_some() {
            return Err(format!("document {id} is in the trash; restore it in kahku before editing it").into());
        }
        Ok(doc)
    }

    /// Stores an edit: the draft before it as a version, its update under `agent`'s client id,
    /// the HTML mirror, and a snapshot when the update log has grown long.
    async fn persist(&self, id: &str, agent: &str, state: YdocState, edit: Edit) -> Result<String, Failure> {
        let mut history = versions::load(&self.data_dir, id);
        if versions::record(&mut history, &edit.before_html, edit.before.as_ref(), local::now_ms(), true)
            && let Err(e) = local::store(&self.data_dir, "versions", id, &history)
        {
            eprintln!("quill-native mcp: the version before this change could not be saved: {e}");
        }

        let appended = match &edit.update {
            Some(bytes) => {
                Some(ydoc::append_update(&self.pool, id, &BASE64.encode(bytes), &collab::agent_client_id(agent)).await?)
            }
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
        Ok(edit.near)
    }
}
