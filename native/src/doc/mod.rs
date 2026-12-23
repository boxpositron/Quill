//! A Quill document body, natively.
//!
//! The web editor binds TipTap to the Yjs fragment `quill-body` through
//! y-prosemirror, and stores the update log through `quill_core::ydoc`. This
//! module reads and edits that same fragment with yrs, in the same encoding:
//! an `XmlElement` per ProseMirror node named by its type, its non-null attrs
//! as element attributes, and each run of text as one `XmlText` whose format
//! attributes map a mark name (with a `--hash` suffix for overlapping marks)
//! to the mark's attrs. Offsets are UTF-16 units, as in Yjs.

pub mod flow;
pub mod html;
pub(crate) mod json;
pub mod markdown;
pub mod mirror;
mod pm;
pub mod table;
#[cfg(test)]
mod tests;

use std::sync::{Arc, Mutex};

use yrs::updates::decoder::Decode;
use yrs::{Doc, OffsetKind, Options, ReadTxn, StateVector, Transact, Update, XmlFragmentRef};

/// Pinned by the web editor (`useCollaborativeDocument.js`); every stored
/// document is written under it.
pub const FRAGMENT: &str = "quill-body";

/// The transaction origin of updates applied from someone else.
const REMOTE: &str = "remote";

pub struct QuillDoc {
    doc: Doc,
    fragment: XmlFragmentRef,
    pending: Arc<Mutex<Vec<Vec<u8>>>>,
    /// The body's undo history, as y-prosemirror's undo plugin keeps it: local
    /// changes, grouped within 500 ms. None until `start_history`.
    history: std::cell::RefCell<Option<yrs::UndoManager>>,
    /// Other writers' changes, so they can be undone without touching this writer's.
    theirs: std::cell::RefCell<Option<yrs::UndoManager>>,
}

impl QuillDoc {
    /// Builds the document from its stored snapshot and update tail, in the
    /// order `ydoc::load` returns them. Only edits made after loading are
    /// reported by [`QuillDoc::take_update`].
    /// The document a stored Yjs state describes: its snapshot with the updates after it.
    pub fn from_state(state: &quill_core::ydoc::YdocState) -> Result<Self, String> {
        use base64::Engine as _;
        use base64::engine::general_purpose::STANDARD as BASE64;
        let snapshot = state.snapshot.as_deref().map(|s| BASE64.decode(s)).transpose().map_err(|e| e.to_string())?;
        let updates: Vec<Vec<u8>> = state
            .updates
            .iter()
            .map(|u| BASE64.decode(&u.update))
            .collect::<Result<_, _>>()
            .map_err(|e| e.to_string())?;
        Self::load(snapshot.as_deref(), updates.iter().map(Vec::as_slice))
    }

    pub fn load<'a>(snapshot: Option<&'a [u8]>, updates: impl IntoIterator<Item = &'a [u8]>) -> Result<Self, String> {
        let doc = Doc::with_options(Options { offset_kind: OffsetKind::Utf16, ..Options::default() });
        let fragment = doc.get_or_insert_xml_fragment(FRAGMENT);
        {
            let mut txn = doc.transact_mut();
            for bytes in snapshot.into_iter().chain(updates) {
                let update = Update::decode_v1(bytes).map_err(|e| format!("stored update is unreadable: {e}"))?;
                txn.apply_update(update).map_err(|e| format!("stored update does not apply: {e}"))?;
            }
        }
        let pending = Arc::new(Mutex::new(Vec::new()));
        let sink = pending.clone();
        doc.observe_update_v1("quill-native-persist", move |_, event| {
            if let Ok(mut queue) = sink.lock() {
                queue.push(event.update.clone());
            }
        })
        .map_err(|e| format!("could not observe document updates: {e}"))?;
        Ok(QuillDoc {
            doc,
            fragment,
            pending,
            history: std::cell::RefCell::new(None),
            theirs: std::cell::RefCell::new(None),
        })
    }

    pub fn empty() -> Self {
        Self::load(None, []).expect("an empty document always loads")
    }

    /// Starts recording undo history from the body as it stands, so what was
    /// loaded or seeded is never undone.
    pub fn start_history(&self) {
        let mut history = yrs::UndoManager::with_options(yrs::undo::Options::default());
        history.expand_scope(&self.doc, &self.fragment);
        *self.history.borrow_mut() = Some(history);
        let mut theirs = yrs::UndoManager::with_options(yrs::undo::Options::default());
        theirs.expand_scope(&self.doc, &self.fragment);
        theirs.include_origin(REMOTE);
        *self.theirs.borrow_mut() = Some(theirs);
    }

    /// Undoes other writers' latest change (one `apply_remote` batch), leaving this writer's
    /// edits in place; false when there is none. The undo is this writer's own change, so it
    /// is stored like typing.
    pub fn undo_theirs(&self) -> bool {
        self.theirs.borrow_mut().as_mut().is_some_and(yrs::UndoManager::undo_blocking)
    }

    /// Ends the current group of other writers' changes, so `undo_theirs` steps back one batch.
    pub fn end_their_step(&self) {
        if let Some(theirs) = self.theirs.borrow_mut().as_mut() {
            theirs.reset();
        }
    }

    /// Ends the current undo group, so the next change is a step of its own however soon it comes.
    pub fn new_undo_step(&self) {
        if let Some(history) = self.history.borrow_mut().as_mut() {
            history.reset();
        }
    }

    /// Undoes the last group of local changes anywhere in the body; false when there was none.
    pub fn undo(&self) -> bool {
        self.history.borrow_mut().as_mut().is_some_and(yrs::UndoManager::undo_blocking)
    }

    pub fn redo(&self) -> bool {
        self.history.borrow_mut().as_mut().is_some_and(yrs::UndoManager::redo_blocking)
    }

    pub fn doc(&self) -> &Doc {
        &self.doc
    }

    pub fn fragment(&self) -> &XmlFragmentRef {
        &self.fragment
    }

    /// The element `path` leads to from the body, one child index per level.
    pub fn element(&self, txn: &impl ReadTxn, path: &[u32]) -> Option<yrs::XmlElementRef> {
        use yrs::XmlFragment;
        let (first, rest) = path.split_first()?;
        let mut element = self.fragment.get(txn, *first)?.into_xml_element()?;
        for &i in rest {
            element = element.get(txn, i)?.into_xml_element()?;
        }
        Some(element)
    }

    /// The body, or the element at `parent`, as the fragment whose children a run or
    /// block at that level is read from and written into.
    pub fn container(&self, txn: &impl ReadTxn, parent: &[u32]) -> Option<XmlFragmentRef> {
        if parent.is_empty() {
            return Some(self.fragment.clone());
        }
        let element = self.element(txn, parent)?;
        Some(XmlFragmentRef::from(yrs::branch::BranchPtr::from(AsRef::<yrs::branch::Branch>::as_ref(&element))))
    }

    pub fn is_empty(&self) -> bool {
        use yrs::XmlFragment;
        self.fragment.len(&self.doc.transact()) == 0
    }

    /// The local edits since the last call, merged into one update, as the web
    /// provider merges its queue before `ydoc_append_update`.
    pub fn take_update(&self) -> Option<Vec<u8>> {
        let batch = std::mem::take(&mut *self.pending.lock().ok()?);
        match batch.len() {
            0 => None,
            1 => batch.into_iter().next(),
            _ => yrs::merge_updates_v1(&batch).ok(),
        }
    }

    /// Applies an update someone else stored. It is kept out of the undo history (so Ctrl+Z
    /// undoes only this writer's changes) and is not queued to be stored again.
    pub fn apply_remote(&self, bytes: &[u8]) -> Result<(), String> {
        let update = Update::decode_v1(bytes).map_err(|e| format!("the update is unreadable: {e}"))?;
        let queued = self.pending.lock().map(|q| q.len()).unwrap_or(0);
        {
            let mut txn = self.doc.transact_mut_with(REMOTE);
            txn.apply_update(update).map_err(|e| format!("the update does not apply: {e}"))?;
        }
        if let Ok(mut q) = self.pending.lock() {
            q.truncate(queued);
        }
        Ok(())
    }

    /// Full state and state vector, for `ydoc::compact`.
    pub fn snapshot(&self) -> (Vec<u8>, Vec<u8>) {
        use yrs::updates::encoder::Encode;
        let txn = self.doc.transact();
        (txn.encode_state_as_update_v1(&StateVector::default()), txn.state_vector().encode_v1())
    }

    /// Appends ProseMirror nodes (`{"type":"doc","content":[...]}`) to the
    /// body, encoded as the web editor encodes them.
    pub fn insert_body(&self, body: &serde_json::Value) {
        use yrs::XmlFragment;
        self.new_undo_step();
        {
            let mut txn = self.doc.transact_mut();
            let at = self.fragment.len(&txn);
            let nodes = body["content"].as_array().map(Vec::as_slice).unwrap_or_default();
            pm::insert_nodes(&mut txn, &self.fragment, at, nodes, &pm::mark_type);
        }
        self.new_undo_step();
    }

    /// Replaces the whole body with ProseMirror nodes in one transaction, so
    /// the change is one update in the document's log like any other edit.
    pub fn replace_body(&self, body: &serde_json::Value) {
        use yrs::XmlFragment;
        self.new_undo_step();
        {
            let mut txn = self.doc.transact_mut();
            let len = self.fragment.len(&txn);
            if len > 0 {
                self.fragment.remove_range(&mut txn, 0, len);
            }
            let nodes = body["content"].as_array().map(Vec::as_slice).unwrap_or_default();
            pm::insert_nodes(&mut txn, &self.fragment, 0, nodes, &pm::mark_type);
        }
        self.new_undo_step();
    }

    /// The body as ProseMirror JSON (`{"type":"doc","content":[...]}`), the
    /// input `quill_core::export` renders.
    pub fn to_prosemirror(&self) -> serde_json::Value {
        pm::fragment_to_json(&self.doc.transact(), &self.fragment)
    }
}

/// TipTap's JSON as it reaches Yjs: y-prosemirror stores no null attributes.
#[cfg(test)]
pub fn as_stored(mut v: serde_json::Value) -> serde_json::Value {
    use serde_json::Value;
    match &mut v {
        Value::Object(map) => {
            if let Some(Value::Object(attrs)) = map.get_mut("attrs") {
                attrs.retain(|_, a| !a.is_null());
            }
            if map.get("attrs").is_some_and(|a| a.as_object().is_some_and(serde_json::Map::is_empty)) {
                map.remove("attrs");
            }
            for (_, child) in map.iter_mut() {
                *child = as_stored(child.take());
            }
        }
        Value::Array(items) => items.iter_mut().for_each(|i| *i = as_stored(i.take())),
        _ => {}
    }
    v
}
