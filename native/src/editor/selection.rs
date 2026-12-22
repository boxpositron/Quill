//! A selection that runs past one editable run: across the tables, pictures, rules
//! and formulas between runs, or the whole body (ProseMirror's text selection and
//! `selectAll`). Each run is its own field, so the selection is kept here as two
//! points (a run and a byte in it), drawn over the runs and blocks it covers, and
//! copied, cut, deleted and typed over as TipTap does it: the slice is cut from the
//! body as ProseMirror JSON, and a deletion joins the text after the selection onto
//! the block the selection starts in, in one undo step.

use rune::ClipboardContent;
use serde_json::json;

use super::*;

/// Both ends of the selection, each a flow piece and a byte in its run. `head` moves
/// with Shift and the arrows; `all` is `selectAll`, the whole body whatever the points.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DocSelection {
    pub anchor: (usize, usize),
    pub head: (usize, usize),
    pub all: bool,
}

impl DocSelection {
    fn ordered(&self) -> ((usize, usize), (usize, usize)) {
        if self.anchor <= self.head { (self.anchor, self.head) } else { (self.head, self.anchor) }
    }

    /// The bytes of flow piece `i` the selection covers, when it covers any.
    pub fn in_run(&self, i: usize, len: usize) -> Option<std::ops::Range<usize>> {
        let ((a, x), (b, y)) = self.ordered();
        match () {
            _ if self.all || (a < i && i < b) => Some(0..len),
            _ if i == a && i == b => Some(x..y),
            _ if i == a => Some(x..len),
            _ if i == b => Some(0..y),
            _ => None,
        }
    }

    /// Whether the block at piece `i` (a table or a read-only node) lies inside it.
    pub fn covers(&self, i: usize) -> bool {
        let ((a, _), (b, _)) = self.ordered();
        self.all || (a < i && i < b)
    }
}

/// A pointer drag that may run past the run it started in: armed by a primary press,
/// started by the first move over the run holding focus (its field anchored where the
/// press landed), then followed piece by piece until the button comes up.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Drag {
    #[default]
    Idle,
    Armed,
    Dragging {
        anchor: (usize, usize),
    },
}

/// A press anywhere in the page: a primary mouse press arms a drag.
pub(super) fn pressed(app: &mut App, button: rune::PointerButton, p: rune::PointerEvent) {
    if let Some(ed) = app.editor.as_mut() {
        ed.drag = if button == rune::PointerButton::Primary && !p.touch() { Drag::Armed } else { Drag::Idle };
    }
}

/// The pointer over piece `i` while a drag may be running. Over another run the head
/// goes where the pointer is in it; over a table or block, to the near edge of the run
/// past it; back in the run the drag started in, that run's own selection is all.
/// When the button comes up, the head's run takes focus so keys act on the selection.
pub(super) fn dragged(app: &mut App, i: usize, p: rune::PointerEvent, tx: &mut Tx) {
    let Some(ed) = app.editor.as_mut() else { return };
    let Body::Editable { pieces, .. } = &mut ed.body else { return };
    if !p.pressing {
        if let (Drag::Dragging { anchor }, Some(sel)) = (ed.drag, ed.doc_selection) {
            let len = flow_len(pieces, sel.head.0).unwrap_or_default();
            let entered = if sel.head.0 > anchor.0 { 0 } else { len };
            focus_run(pieces, sel.head.0, entered, sel.head.1);
        }
        ed.drag = Drag::Idle;
        return;
    }
    let anchor = match ed.drag {
        Drag::Idle => return,
        Drag::Armed => match pieces.get(i) {
            Some(PieceView::Flow { edit, .. }) if edit.focused => {
                let anchor = (i, edit.anchor);
                ed.drag = Drag::Dragging { anchor };
                anchor
            }
            _ => {
                ed.drag = Drag::Idle;
                return;
            }
        },
        Drag::Dragging { anchor } => anchor,
    };
    if i == anchor.0 {
        ed.doc_selection = None;
        return;
    }
    if flow_len(pieces, i).is_some() {
        tx.text_offset_at(format!("seg-{i}"), p.window_x, p.window_y, move |app: &mut App, at, _| {
            if let (Some(at), Some(ed)) = (at, app.editor.as_mut())
                && ed.drag == (Drag::Dragging { anchor })
            {
                ed.doc_selection = Some(DocSelection { anchor, head: (i, at), all: false });
            }
        });
        return;
    }
    let runs = (0..pieces.len()).filter(|&j| flow_len(pieces, j).is_some());
    let head = if i > anchor.0 {
        runs.clone().find(|&j| j > i).map(|j| (j, 0))
    } else {
        runs.clone().rfind(|&j| j < i).map(|j| (j, flow_len(pieces, j).unwrap_or_default()))
    };
    ed.doc_selection = head.filter(|h| h.0 != anchor.0).map(|head| DocSelection { anchor, head, all: false });
}

/// One end in the body: the top-level node, the path from it to the textblock holding
/// the end (child indices, empty for the node itself), the run's node holding it
/// (`owner`, the path from the body: the top-level node, or a node inside the quote
/// a run is in), the line of the run within that node, and characters into the
/// textblock and into the line.
#[derive(Clone, Debug, PartialEq)]
struct End {
    node: usize,
    owner: Vec<u32>,
    path: Vec<usize>,
    line: usize,
    chars: usize,
    line_chars: usize,
}

const INLINE: [&str; 4] = ["text", "hardBreak", "mention", "inlineMath"];

/// The textblocks of `node` in document order, each with its path and how many run
/// lines it shows: one, or a code block's lines.
fn textblocks(node: &Value, path: &mut Vec<usize>, out: &mut Vec<(Vec<usize>, usize)>) {
    match node["type"].as_str() {
        Some("paragraph" | "heading") => out.push((path.clone(), 1)),
        Some("codeBlock") => {
            let text: String =
                node["content"].as_array().into_iter().flatten().filter_map(|t| t["text"].as_str()).collect();
            out.push((path.clone(), text.split('\n').count()));
        }
        _ => {
            for (k, child) in node["content"].as_array().into_iter().flatten().enumerate() {
                path.push(k);
                textblocks(child, path, out);
                path.pop();
            }
        }
    }
}

/// Where byte `byte` of flow piece `piece` falls in `body`. Inside an atom (a mention
/// or inline formula), the end moves outward so the atom is taken whole.
fn end_at(pieces: &[PieceView], body: &Value, (piece, byte): (usize, usize), start: bool) -> Option<End> {
    let Some(PieceView::Flow { seg, edit, .. }) = pieces.get(piece) else { return None };
    let mut byte = byte.min(edit.text.len());
    let mut at = 0usize;
    for (i, line) in seg.lines.iter().enumerate() {
        at += usize::from(i > 0);
        for run in &line.runs {
            let end = at + run.text.len();
            if run.attrs.contains_key(flow::ATOM) && at < byte && byte < end {
                byte = if start { at } else { end };
            }
            at = end;
        }
    }
    let spans = flow::line_spans(&seg.lines);
    let (line, span) = flow::line_at(&seg.lines, byte)?;
    let (node, lines) = seg.top_of(line)?;
    let owner: Vec<u32> = seg.parent.iter().copied().chain([node]).collect();
    let mut holder = body;
    for &k in &owner {
        holder = holder["content"].get(k as usize)?;
    }
    let mut blocks = Vec::new();
    textblocks(holder, &mut owner[1..].iter().map(|&k| k as usize).collect(), &mut blocks);
    if blocks.iter().map(|b| b.1).sum::<usize>() != lines.len() {
        return None;
    }
    let chars_of = |r: &std::ops::Range<usize>| edit.text[r.clone()].chars().count();
    let line_chars = edit.text[span.start..byte].chars().count();
    let mut first = lines.start;
    for (path, count) in blocks {
        if line < first + count {
            let before: usize = (first..line).map(|l| chars_of(&spans[l]) + 1).sum();
            return Some(End {
                node: owner[0] as usize,
                owner,
                path,
                line: line - lines.start,
                chars: before + line_chars,
                line_chars,
            });
        }
        first += count;
    }
    None
}

fn with_content(mut node: Value, content: Vec<Value>) -> Value {
    if content.is_empty() {
        if let Some(o) = node.as_object_mut() {
            o.remove("content");
        }
    } else {
        node["content"] = Value::from(content);
    }
    node
}

/// `node` cut at `chars` into the textblock at `path`: what lies before the cut when
/// `before`, else what lies after it, as ProseMirror's slice keeps the open nodes.
fn cut(node: &Value, path: &[usize], chars: usize, before: bool) -> Value {
    let content = node["content"].as_array().cloned().unwrap_or_default();
    let Some((&k, rest)) = path.split_first() else {
        let (left, right) = split_inline(&content, chars);
        return with_content(node.clone(), if before { left } else { right });
    };
    let inner = cut(&content[k], rest, chars, before);
    let kept = if before {
        content[..k].iter().cloned().chain([inner]).collect()
    } else {
        [inner].into_iter().chain(content[k + 1..].iter().cloned()).collect()
    };
    with_content(node.clone(), kept)
}

/// `node` between two cuts inside it (a selection that starts and ends in one quote):
/// down the levels both paths share, then the start's child cut after its end, the
/// children between whole, and the end's child cut before it, as ProseMirror's slice.
fn between(node: &Value, from: &[usize], from_chars: usize, to: &[usize], to_chars: usize) -> Value {
    let content = children(node);
    let (Some((&a, from_rest)), Some((&b, to_rest))) = (from.split_first(), to.split_first()) else {
        let (_, right) = split_inline(&content, from_chars);
        let (kept, _) = split_inline(&right, to_chars.saturating_sub(from_chars));
        return with_content(node.clone(), kept);
    };
    if a == b {
        return with_content(node.clone(), vec![between(&content[a], from_rest, from_chars, to_rest, to_chars)]);
    }
    let kept = [cut(&content[a], from_rest, from_chars, false)]
        .into_iter()
        .chain(content[a + 1..b].iter().cloned())
        .chain([cut(&content[b], to_rest, to_chars, true)])
        .collect();
    with_content(node.clone(), kept)
}

/// The selection's two ends in `body`, start first; `None` for `selectAll`.
fn ends(pieces: &[PieceView], body: &Value, sel: &DocSelection) -> Option<Option<(End, End)>> {
    if sel.all {
        return Some(None);
    }
    let (lo, hi) = sel.ordered();
    Some(Some((end_at(pieces, body, lo, true)?, end_at(pieces, body, hi, false)?)))
}

/// What the selection copies, as ProseMirror's `selection.content()` gives it, and how
/// deep its open start goes (the blocks the selection starts inside).
fn slice(body: &Value, ends: &Option<(End, End)>) -> (Vec<Value>, usize) {
    let nodes = body["content"].as_array().cloned().unwrap_or_default();
    let Some((s, e)) = ends else { return (nodes, 1) };
    if s.node == e.node {
        return (vec![between(&nodes[s.node], &s.path, s.chars, &e.path, e.chars)], s.path.len() + 1);
    }
    let mut out = vec![cut(&nodes[s.node], &s.path, s.chars, false)];
    out.extend(nodes[s.node + 1..e.node].iter().cloned());
    out.push(cut(&nodes[e.node], &e.path, e.chars, true));
    (out, s.path.len() + 1)
}

/// The text the web's clipboard serializer writes for `nodes` (TipTap's
/// `getTextBetween` with a blank line between blocks): every block that starts after
/// the selection does adds one, the `open` blocks it starts inside do not; a mention
/// is its `@Label`, a hard break a newline, any other inline atom nothing.
pub fn clip_text(nodes: &[Value], open: usize) -> String {
    fn walk(node: &Value, chain: bool, depth: usize, open: usize, out: &mut String) {
        let kind = node["type"].as_str().unwrap_or_default();
        if INLINE.contains(&kind) {
            match kind {
                "text" => out.push_str(node["text"].as_str().unwrap_or_default()),
                "hardBreak" => out.push('\n'),
                _ => out.push_str(&flow::atom_text(node).filter(|_| kind == "mention").unwrap_or_default()),
            }
            return;
        }
        if !(chain && depth < open) {
            out.push_str("\n\n");
        }
        for (k, child) in node["content"].as_array().into_iter().flatten().enumerate() {
            walk(child, chain && k == 0, depth + 1, open, out);
        }
    }
    let mut out = String::new();
    for (k, node) in nodes.iter().enumerate() {
        walk(node, k == 0, 0, open, &mut out);
    }
    out
}

/// The nodes from `node` down `path`: the node itself, then each child on the way.
fn along<'a>(node: &'a Value, path: &[usize]) -> Vec<&'a Value> {
    let mut out = vec![node];
    for &k in path {
        out.push(&out[out.len() - 1]["content"][k]);
    }
    out
}

fn children(node: &Value) -> Vec<Value> {
    node["content"].as_array().cloned().unwrap_or_default()
}

/// Whether ProseMirror joins these two open nodes when a deletion closes the gap
/// between them: the same type, or two lists, whose items fit either.
fn joins_with(a: &Value, b: &Value) -> bool {
    let list = |v: &Value| matches!(v["type"].as_str(), Some("bulletList" | "orderedList"));
    a["type"] == b["type"] || (list(a) && list(b))
}

/// The body after the selection is deleted, as ProseMirror's `deleteSelection` leaves
/// it, and where the caret goes: the run's node (as `End::owner`), the run line in it
/// and characters into that line. The text after the selection joins the textblock it starts in; going
/// outward, each level of the end's lists and quotes joins the start's level beside it
/// while the two join (`joins_with`), its remaining children following the joined one;
/// the end's levels past that keep their remaining children in a copy of themselves,
/// placed after the start's top-level node.
/// Where the caret goes after a deletion: the run's node (as `End::owner`), the run
/// line in it and characters into that line.
type Caret = (Vec<u32>, usize, usize);

fn deleted(body: &Value, ends: &Option<(End, End)>) -> Option<(Vec<Value>, Caret)> {
    let nodes = body["content"].as_array().cloned().unwrap_or_default();
    let Some((s, e)) = ends else { return Some((vec![json!({"type": "paragraph"})], (vec![0], 0, 0))) };
    let left = cut(&nodes[s.node], &s.path, s.chars, true);
    let right = cut(&nodes[e.node], &e.path, e.chars, false);
    let (l, r) = (along(&left, &s.path), along(&right, &vec![0; e.path.len()]));
    let (m, n) = (s.path.len(), e.path.len());
    let mut joined = with_content(l[m].clone(), children(l[m]).into_iter().chain(children(r[n])).collect());
    let mut pairs = 0;
    while pairs < m.min(n) && joins_with(l[m - pairs - 1], r[n - pairs - 1]) {
        pairs += 1;
        let (outer, end) = (l[m - pairs], r[n - pairs]);
        let mut kids = children(outer);
        kids.pop();
        kids.push(joined);
        kids.extend(children(end).into_iter().skip(1));
        joined = with_content(outer.clone(), kids);
    }
    for outer in l[..m - pairs].iter().rev() {
        let mut kids = children(outer);
        kids.pop();
        kids.push(joined);
        joined = with_content((*outer).clone(), kids);
    }
    let mut rest: Option<Value> = None;
    for outer in r[..n - pairs].iter().rev() {
        let kids: Vec<Value> = rest.take().into_iter().chain(children(outer).into_iter().skip(1)).collect();
        rest = (!kids.is_empty()).then(|| with_content((*outer).clone(), kids));
    }
    let out = nodes[..s.node]
        .iter()
        .cloned()
        .chain([joined])
        .chain(rest)
        .chain(nodes[e.node + 1..].iter().cloned())
        .collect();
    Some((out, (s.owner.clone(), s.line, s.line_chars)))
}

/// The selection's slice, its HTML (the body's own mirror) and its text, for the
/// clipboard. `None` without a selection or when an end cannot be placed.
pub fn copied(app: &App) -> Option<(Vec<Value>, String, String)> {
    let ed = app.editor.as_ref()?;
    let sel = ed.doc_selection?;
    let Body::Editable { ydoc, pieces } = &ed.body else { return None };
    let body = ydoc.to_prosemirror();
    let (nodes, open) = slice(&body, &ends(pieces, &body, &sel)?);
    let html = crate::doc::mirror::to_html(&json!({"type": "doc", "content": nodes}));
    let text = clip_text(&nodes, open);
    Some((nodes, html, text))
}

fn copy(app: &App, tx: &mut Tx) {
    if let Some((_, html, text)) = copied(app) {
        tx.copy_rich(ClipboardContent::new(text).with_html(html));
    }
}

/// Deletes the selection in one undo step (closed after it unless `open_step`, so
/// what is typed over it joins the same step) and returns the run and byte the caret
/// lands on. `None`, with the selection kept, when nothing may be deleted. Suggesting
/// deletes as Editing does: the web's suggestion mode marks only what is typed.
fn delete(app: &mut App, tx: &mut Tx, open_step: bool) -> Option<(usize, usize)> {
    let ed = app.editor.as_mut()?;
    let sel = ed.doc_selection?;
    if ed.mode == Mode::Viewing {
        return None;
    }
    let Body::Editable { ydoc, pieces } = &mut ed.body else { return None };
    let body = ydoc.to_prosemirror();
    let result = ends(pieces, &body, &sel).and_then(|ends| deleted(&body, &ends));
    let (nodes, (owner, line, chars)) = result?;
    let (&node, parent) = owner.split_last()?;
    let count = body["content"].as_array().map_or(0, Vec::len) as u32;
    ydoc.new_undo_step();
    {
        use yrs::XmlFragment;
        let mut txn = ydoc.doc().transact_mut();
        ydoc.fragment().remove_range(&mut txn, 0, count);
        for (k, n) in nodes.iter().enumerate() {
            crate::doc::table::insert_node(&mut txn, ydoc.fragment(), k as u32, n);
        }
        crate::doc::table::ensure_trailing_paragraph(&mut txn, ydoc.fragment());
    }
    if !open_step {
        ydoc.new_undo_step();
    }
    let old = std::mem::take(pieces);
    *pieces = project(ydoc, old);
    let mut caret = None;
    // A quote the deletion left holding only paragraphs is no longer opened: its children
    // are the quote's own lines, one each, in the run that holds the quote.
    let closed = parent.split_last().map(|(&quote, outer)| (outer.to_vec(), quote));
    for (i, piece) in pieces.iter_mut().enumerate() {
        if let PieceView::Flow { seg, edit, .. } = piece {
            edit.focused = false;
            let at = seg.first_line_of(node).filter(|_| seg.parent == parent).or_else(|| {
                let (outer, quote) = closed.as_ref()?;
                seg.first_line_of(*quote).filter(|_| seg.parent == *outer).map(|first| first + node as usize)
            });
            if let Some(first) = at {
                let start = flow::line_spans(&seg.lines)[first + line].start;
                let byte = edit.text[start..].char_indices().nth(chars).map_or(edit.text.len(), |(b, _)| start + b);
                edit.set_caret(byte);
                edit.focused = true;
                caret = Some((i, byte));
            }
        }
    }
    ed.doc_selection = None;
    ed.ghost = None;
    ed.mention = None;
    ed.words = count_words(ydoc);
    ed.mark_dirty(tx);
    caret
}

fn flow_len(pieces: &[PieceView], i: usize) -> Option<usize> {
    match pieces.get(i) {
        Some(PieceView::Flow { edit, .. }) => Some(edit.text.len()),
        _ => None,
    }
}

/// Focuses run `i` with the field selection `anchor..focus`, every other run blurred.
fn focus_run(pieces: &mut [PieceView], i: usize, anchor: usize, focus: usize) {
    for (k, piece) in pieces.iter_mut().enumerate() {
        if let PieceView::Flow { edit, .. } = piece {
            edit.focused = k == i;
            if k == i {
                edit.set_selection(anchor, focus);
            }
        }
    }
}

/// Moves the selection's head into the next run (`forward`) or the previous one,
/// past the blocks between. Back into the anchor's run, the run's own selection takes over.
fn step_head(app: &mut App, from: (usize, usize), anchor: (usize, usize), forward: bool) {
    let Some(ed) = app.editor.as_mut() else { return };
    let Body::Editable { pieces, .. } = &mut ed.body else { return };
    let mut next = (0..pieces.len()).filter(|&j| flow_len(pieces, j).is_some());
    let target = if forward { next.find(|&j| j > from.0) } else { next.rfind(|&j| j < from.0) };
    let Some(j) = target else { return };
    let len = flow_len(pieces, j).unwrap_or_default();
    let head = if forward { 0 } else { len };
    if j == anchor.0 {
        focus_run(pieces, j, anchor.1, if forward { 0 } else { len });
        ed.doc_selection = None;
        return;
    }
    let field_anchor = if j > anchor.0 { 0 } else { len };
    focus_run(pieces, j, field_anchor, head);
    ed.doc_selection = Some(DocSelection { anchor, head: (j, head), all: false });
}

/// TipTap's `selectAll`: the whole body, held by run `run` (the first run when `None`,
/// as from a table cell, which gives up focus so the keys that follow reach the run).
pub(super) fn select_all(app: &mut App, run: Option<usize>) -> bool {
    let Some(ed) = app.editor.as_mut() else { return false };
    let Body::Editable { pieces, .. } = &mut ed.body else { return false };
    let Some(i) = run.or_else(|| (0..pieces.len()).find(|&j| flow_len(pieces, j).is_some())) else { return false };
    let Some(len) = flow_len(pieces, i) else { return false };
    for piece in pieces.iter_mut() {
        if let PieceView::Table { rows, .. } = piece {
            rows.iter_mut().flatten().for_each(|cell| cell.edit.focused = false);
        }
    }
    focus_run(pieces, i, 0, len);
    ed.doc_selection = Some(DocSelection { anchor: (i, 0), head: (i, len), all: true });
    true
}

/// A key in run `index` while a selection spans runs, or one that starts one. `None`
/// leaves the key to the run.
pub(super) fn key(app: &mut App, index: usize, ev: &KeyEvent, tx: &mut Tx) -> Option<bool> {
    let ed = app.editor.as_mut()?;
    let Body::Editable { pieces, .. } = &ed.body else { return None };
    let (shift, plain) = (ev.mods.shift, !ev.mods.cmd && !ev.mods.ctrl && !ev.mods.alt);
    let edit = match pieces.get(index) {
        Some(PieceView::Flow { edit, .. }) => edit,
        _ => return None,
    };
    let (anchor, focus, len) = (edit.anchor, edit.focus, edit.text.len());
    let several = pieces.len() > 1;
    let current = ed.doc_selection.filter(|s| s.all || s.head.0 == index);
    if ed.doc_selection.is_some() && current.is_none() {
        ed.doc_selection = None;
    }
    if ev.key == Key::Command('a') && ev.mods.cmd && !shift && several {
        return Some(select_all(app, Some(index)));
    }
    let forward = matches!(ev.key, Key::Right | Key::Down);
    let backward = matches!(ev.key, Key::Left | Key::Up);
    let Some(sel) = current else {
        if shift && plain && ((forward && focus == len) || (backward && focus == 0)) && several {
            step_head(app, (index, focus), (index, anchor), forward);
            return Some(true);
        }
        return None;
    };
    match &ev.key {
        _ if shift && plain && (forward || backward) && !sel.all => {
            if (forward && focus == len) || (backward && focus == 0) {
                step_head(app, sel.head, sel.anchor, forward);
                return Some(true);
            }
            None
        }
        Key::Command('c') if ev.mods.cmd => {
            copy(app, tx);
            Some(true)
        }
        Key::Command('x') if ev.mods.cmd => {
            copy(app, tx);
            delete(app, tx, false);
            Some(true)
        }
        Key::Backspace | Key::Delete if plain => {
            delete(app, tx, false);
            Some(true)
        }
        Key::Text(typed) if plain || (ev.mods.alt && !ev.mods.cmd && !ev.mods.ctrl) => {
            let typed = typed.clone();
            if let Some((i, _)) = delete(app, tx, true) {
                if let Some(Editor { body: Body::Editable { pieces, .. }, .. }) = app.editor.as_mut()
                    && let Some(PieceView::Flow { edit, .. }) = pieces.get_mut(i)
                {
                    edit.insert(&typed);
                }
                after_edit(app, i, tx);
            }
            Some(true)
        }
        Key::Enter if plain => {
            if let Some((i, _)) = delete(app, tx, true) {
                seg_return(app, i, tx);
            }
            Some(true)
        }
        Key::Left | Key::Right | Key::Up | Key::Down | Key::Escape | Key::Home | Key::End => {
            let ((a, x), (b, y)) = sel.ordered();
            let (i, at) = if backward || ev.key == Key::Home { (a, x) } else { (b, y) };
            if let Some(Editor { body: Body::Editable { pieces, .. }, doc_selection, .. }) = app.editor.as_mut() {
                focus_run(pieces, i, at, at);
                *doc_selection = None;
            }
            Some(true)
        }
        _ => {
            if let Some(ed) = app.editor.as_mut() {
                ed.doc_selection = None;
            }
            None
        }
    }
}

/// An edit that reached the head's run by a way no key handler sees (an input method's
/// commit, a context-menu or drop edit), while the selection spans runs: the run took it
/// over only its own part of the selection, so the run goes back to the document's text
/// and what it inserted (from where its part began to the caret) is typed over the whole
/// selection instead, as ProseMirror replaces its selection with a composition.
pub(super) fn replaced(app: &mut App, index: usize, tx: &mut Tx) -> bool {
    let Some(ed) = app.editor.as_mut() else { return false };
    let Some(sel) = ed.doc_selection.filter(|s| s.all || s.head.0 == index) else { return false };
    let Body::Editable { pieces, .. } = &mut ed.body else { return false };
    let Some(PieceView::Flow { seg, edit, .. }) = pieces.get_mut(index) else { return false };
    let start = if sel.all || index > sel.anchor.0 { 0 } else { sel.head.1 };
    let Some(inserted) = edit.text.get(start..edit.focus.max(start)).map(str::to_string) else { return false };
    **edit = flow::to_edit(&seg.lines);
    edit.focused = true;
    if let Some((i, _)) = delete(app, tx, !inserted.is_empty())
        && !inserted.is_empty()
    {
        if let Some(Editor { body: Body::Editable { pieces, .. }, .. }) = app.editor.as_mut()
            && let Some(PieceView::Flow { edit, .. }) = pieces.get_mut(i)
        {
            edit.insert(&inserted);
        }
        after_edit(app, i, tx);
    }
    true
}

/// A paste over the selection: the selection goes first, then the paste lands where
/// the caret does, as ProseMirror replaces a selection with what is pasted.
pub(super) fn paste(app: &mut App, content: &ClipboardContent, tx: &mut Tx) -> Option<bool> {
    app.editor.as_ref()?.doc_selection?;
    let Some((i, _)) = delete(app, tx, true) else { return Some(true) };
    if !seg_paste(app, i, content, tx) {
        if let Some(Editor { body: Body::Editable { pieces, .. }, .. }) = app.editor.as_mut()
            && let Some(PieceView::Flow { edit, .. }) = pieces.get_mut(i)
        {
            edit.insert(content.text());
        }
        after_edit(app, i, tx);
    }
    Some(true)
}

/// The caret or selection of run `index` moved by the reader's hand. A Shift+click
/// into another run than the anchor's selects from the anchor (the selection's, else
/// the caret last placed) to the click, as ProseMirror extends a selection. In the
/// head's run with the field still anchored where the selection entered it, the head
/// follows; anywhere else (a click, a drag) the selection is over.
pub(super) fn moved(app: &mut App, index: usize, shift: bool) {
    let Some(ed) = app.editor.as_mut() else { return };
    if matches!(ed.drag, Drag::Dragging { .. }) {
        return;
    }
    let Body::Editable { pieces, .. } = &mut ed.body else { return };
    let Some(PieceView::Flow { edit, .. }) = pieces.get_mut(index) else { return };
    let len = edit.text.len();
    let anchor = match ed.doc_selection {
        Some(sel) if !sel.all => Some(sel.anchor),
        _ => ed.caret,
    };
    if shift && let Some(anchor) = anchor.filter(|a| a.0 != index) {
        let entered = if index > anchor.0 { 0 } else { len };
        let head = edit.focus;
        edit.set_selection(entered, head);
        ed.doc_selection = Some(DocSelection { anchor, head: (index, head), all: false });
        return;
    }
    let entered = |sel: &DocSelection| if index > sel.anchor.0 { 0 } else { len };
    ed.doc_selection = ed
        .doc_selection
        .filter(|sel| !sel.all && index == sel.head.0 && edit.anchor == entered(sel))
        .map(|sel| DocSelection { head: (index, edit.focus), ..sel });
    if ed.doc_selection.is_none() {
        ed.caret = Some((index, edit.focus));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_copied_text_follows_tiptaps_serializer() {
        let cases: Vec<Value> =
            serde_json::from_str(include_str!("../doc/cross_select_cases.json")).expect("qa/cross-select-cases.mjs");
        for case in &cases {
            let slice = case["copied"]["slice"].as_array().cloned().unwrap_or_default();
            let open = if case["all"] == true {
                1
            } else {
                match &case["from"][0] {
                    Value::Object(inside) => inside["path"].as_array().map_or(1, Vec::len),
                    _ => case["from"].as_array().map_or(1, |f| f.get(2).and_then(Value::as_u64).unwrap_or(1) as usize),
                }
            };
            assert_eq!(
                clip_text(&slice, open),
                case["copied"]["text"].as_str().unwrap_or_default(),
                "{}",
                case["name"]
            );
        }
    }
}
