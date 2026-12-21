//! The keys at the edges of quotes, lists and code blocks, as TipTap's keymap takes
//! them on the web (held to `qa/edge-key-cases.mjs`): Backspace at the start of a
//! quoted line or list item lifts it out a level, Enter on an empty one does too,
//! Delete at the end of a quote or list draws the paragraph after it in, Tab and
//! Shift+Tab move a list item (and the items under it) in and out, and Enter at the
//! end of a code block ending in two empty lines leaves it. Each is a change of the
//! lines' kinds in the run, written back as any edit is, so it is one undo step.

use rune::{Block, Key, KeyEvent, TextEdit, Tx};
use serde_json::json;

use super::{Body, Editor, Mode, PieceView, after_edit};
use crate::app::App;
use crate::doc::flow::{self, Kind, Segment};

/// Handles `ev` in run `index` when it falls on such an edge; `false` leaves it to the field.
pub fn key(app: &mut App, index: usize, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if let Some(change) = quote_change(app, index, ev)
        .or_else(|| item_change(app, index, ev))
        .or_else(|| join_into_list(app, index, ev))
        .or_else(|| lift_empty_nested(app, index, ev))
        .or_else(|| join_code_lines(app, index, ev))
    {
        return restructure(app, change, tx);
    }
    let shift_only = ev.mods.shift && !ev.mods.cmd && !ev.mods.ctrl && !ev.mods.alt;
    let bare = !ev.mods.shift && !ev.mods.cmd && !ev.mods.ctrl && !ev.mods.alt;
    let Some(Editor { body: Body::Editable { pieces, .. }, mode, .. }) = app.editor.as_mut() else { return false };
    if *mode == Mode::Viewing {
        return false;
    }
    let Some(PieceView::Flow { seg, edit, .. }) = pieces.get_mut(index) else { return false };
    let (a, b) = edit.range();
    let Some((line, span)) = flow::line_at(&seg.lines, a) else { return false };
    let kind = seg.lines[line].kind;
    let changed = match ev.key {
        Key::Tab if bare || shift_only => {
            let Some(level) = list_level(kind) else { return false };
            if shift_only {
                outdent(seg, edit, line, level);
            } else if line > 0 && list_level(seg.lines[line - 1].kind).is_some_and(|l| l >= level) && level < 3 {
                indent(seg, edit, line, level);
            }
            true
        }
        _ if !bare || a != b => return false,
        Key::Backspace if a == span.start => match kind {
            Kind::Paragraph
                if line > 0
                    && seg.lines[line - 1].kind == Kind::Quote
                    && seg.top_of(line).is_some_and(|(_, l)| l.start == line) =>
            {
                // ProseMirror's join into the quote's last paragraph leaves the caret
                // after the text it moved.
                let end = flow::line_spans(&seg.lines)[line].end;
                edit.set_selection(span.start - 1, span.start);
                edit.insert("");
                edit.set_caret(end - 1);
                true
            }
            Kind::Quote => set_kind(seg, edit, line, Block::Paragraph),
            Kind::Bullet(_) | Kind::Numbered(_) => {
                outdent(seg, edit, line, list_level(kind).unwrap_or_default());
                true
            }
            Kind::Code if span.is_empty() && code_lines(seg, line).len() == 1 => {
                set_kind(seg, edit, line, Block::Paragraph)
            }
            _ => false,
        },
        Key::Enter if span.is_empty() => match kind {
            Kind::Quote if last_of_node(seg, line) => set_kind(seg, edit, line, Block::Paragraph),
            Kind::Bullet(_) | Kind::Numbered(_) => {
                let level = list_level(kind).unwrap_or_default();
                let ends_nested = level > 0
                    && !seg.lines.get(line + 1).is_some_and(|n| list_level(n.kind).is_some_and(|l| l >= level));
                outdent(seg, edit, line, level);
                // TipTap's `splitListItem` lifting the last item of a nested list leaves
                // its selection at the start of what follows the lifted item.
                if ends_nested && let Some(next) = flow::line_spans(&seg.lines).get(line + 1) {
                    edit.set_caret(next.start);
                }
                true
            }
            Kind::Code => leave_code(seg, edit, line),
            _ => false,
        },
        Key::Delete if a == span.end && line + 1 < seg.lines.len() => {
            let next = seg.lines[line + 1].kind;
            let same_node = seg.top_of(line).map(|(n, _)| n) == seg.top_of(line + 1).map(|(n, _)| n);
            match (kind, next) {
                (Kind::Quote, Kind::Paragraph) if !same_node => set_kind(seg, edit, line + 1, Block::Quote),
                (Kind::Bullet(_) | Kind::Numbered(_), Kind::Paragraph) if !same_node => {
                    set_kind(seg, edit, line + 1, kind.block())
                }
                (Kind::Paragraph | Kind::Heading(_), Kind::Quote | Kind::Bullet(0) | Kind::Numbered(0)) => {
                    set_kind(seg, edit, line + 1, Block::Paragraph)
                }
                _ => false,
            }
        }
        _ => return false,
    };
    if changed {
        after_edit(app, index, tx);
    }
    changed
}

fn list_level(kind: Kind) -> Option<u8> {
    match kind {
        Kind::Bullet(l) | Kind::Numbered(l) => Some(l),
        _ => None,
    }
}

fn with_level(kind: Kind, level: u8) -> Block {
    match kind {
        Kind::Numbered(_) => Block::Numbered(level),
        _ => Block::Bullet(level),
    }
}

/// Gives line `line` the block `block`, keeping the caret where it was.
fn set_kind(seg: &Segment, edit: &mut TextEdit, line: usize, block: Block) -> bool {
    let (a, b) = edit.range();
    let span = flow::line_spans(&seg.lines)[line].clone();
    edit.set_selection(span.start, span.end);
    edit.set_block(block);
    edit.set_selection(a, b);
    true
}

/// The lines under list item `line` (deeper than `level`, straight after it).
fn subtree(seg: &Segment, line: usize, level: u8) -> std::ops::Range<usize> {
    let end = (line + 1..seg.lines.len())
        .find(|&l| list_level(seg.lines[l].kind).is_none_or(|d| d <= level))
        .unwrap_or(seg.lines.len());
    line..end
}

/// `sinkListItem`: the item and the items under it one level deeper.
fn indent(seg: &Segment, edit: &mut TextEdit, line: usize, level: u8) {
    for l in subtree(seg, line, level) {
        let kind = seg.lines[l].kind;
        let deeper = list_level(kind).unwrap_or(level) + 1;
        set_kind(seg, edit, l, with_level(kind, deeper.min(3)));
    }
}

/// `liftListItem`: the item and the items under it one level out; at the top level the
/// item becomes a paragraph.
fn outdent(seg: &Segment, edit: &mut TextEdit, line: usize, level: u8) {
    for l in subtree(seg, line, level) {
        let kind = seg.lines[l].kind;
        let block = match list_level(kind) {
            Some(0) => Block::Paragraph,
            Some(d) => with_level(kind, d - 1),
            None => continue,
        };
        set_kind(seg, edit, l, block);
    }
}

fn last_of_node(seg: &Segment, line: usize) -> bool {
    seg.top_of(line).is_some_and(|(_, lines)| lines.end == line + 1)
}

fn code_lines(seg: &Segment, line: usize) -> std::ops::Range<usize> {
    seg.top_of(line).map_or(line..line + 1, |(_, lines)| lines)
}

/// CodeBlock's `exitOnTripleEnter`: Enter on the last line of a code block whose last
/// two lines are empty takes those two lines away, the caret at the end of the code.
fn leave_code(seg: &Segment, edit: &mut TextEdit, line: usize) -> bool {
    let lines = code_lines(seg, line);
    if line + 1 != lines.end || line == lines.start || !seg.lines[line - 1].text().is_empty() {
        return false;
    }
    let spans = flow::line_spans(&seg.lines);
    let end = spans[line - 1].start - 1;
    edit.set_selection(end, spans[line].end);
    edit.insert("");
    edit.set_caret(end);
    true
}

/// A change to a quote as a whole: the node at `at` (child indices from the body)
/// replaced by `nodes`, and the caret then `chars` characters into the textblock at
/// `caret`.
pub struct QuoteChange {
    at: Vec<u32>,
    nodes: Vec<serde_json::Value>,
    caret: Vec<u32>,
    chars: usize,
}

fn node_at<'a>(body: &'a serde_json::Value, path: &[u32]) -> &'a serde_json::Value {
    path.iter().fold(body, |n, &k| &n["content"][k as usize])
}

fn children(node: &serde_json::Value) -> Vec<serde_json::Value> {
    node["content"].as_array().cloned().unwrap_or_default()
}

fn with_children(node: &serde_json::Value, kids: &[serde_json::Value]) -> serde_json::Value {
    let mut node = node.clone();
    node["content"] = serde_json::Value::from(kids.to_vec());
    node
}

/// ProseMirror's `lift` of a quote's child `k` out of it: the children before it stay
/// quoted, it follows, and the children after it are quoted again after it.
fn lift(quote_at: &[u32], quote: &serde_json::Value, k: usize, chars: usize) -> QuoteChange {
    let kids = children(quote);
    let mut nodes = Vec::new();
    if k > 0 {
        nodes.push(with_children(quote, &kids[..k]));
    }
    nodes.push(kids[k].clone());
    if k + 1 < kids.len() {
        nodes.push(with_children(quote, &kids[k + 1..]));
    }
    let (&qi, outer) = quote_at.split_last().unwrap_or((&0, &[]));
    let caret = outer.iter().copied().chain([qi + u32::from(k > 0)]).collect();
    QuoteChange { at: quote_at.to_vec(), nodes, caret, chars }
}

/// `splitBlock` on an empty line inside a quote: the quote ends before it, and a second
/// quote starts with it.
fn split(quote_at: &[u32], quote: &serde_json::Value, k: usize) -> QuoteChange {
    let kids = children(quote);
    let (&qi, outer) = quote_at.split_last().unwrap_or((&0, &[]));
    QuoteChange {
        at: quote_at.to_vec(),
        nodes: vec![with_children(quote, &kids[..k]), with_children(quote, &kids[k..])],
        caret: outer.iter().copied().chain([qi + 1, 0]).collect(),
        chars: 0,
    }
}

/// The quote-level changes TipTap makes at a quoted line's edges: lifting a line out
/// (Backspace at its start, Enter on it empty as the quote's last line), splitting the
/// quote (Enter on an empty line in its middle), and drawing the paragraph after it in
/// (Delete at the end of its last line), plus lifting the first line out of a quote
/// that follows (Delete at the end of the line before it). Lines of a quote the editor
/// shows as its own run (one holding a table) are the quote's children; lines of a
/// plain quote are only split here, the rest being kind changes.
fn quote_change(app: &App, index: usize, ev: &KeyEvent) -> Option<QuoteChange> {
    let bare = !ev.mods.shift && !ev.mods.cmd && !ev.mods.ctrl && !ev.mods.alt;
    let ed = app.editor.as_ref()?;
    let Body::Editable { ydoc, pieces } = &ed.body else { return None };
    let Some(PieceView::Flow { seg, edit, .. }) = pieces.get(index) else { return None };
    let (a, b) = edit.range();
    if !bare || a != b || ed.mode == Mode::Viewing {
        return None;
    }
    let (line, span) = flow::line_at(&seg.lines, a)?;
    let (node, lines) = seg.top_of(line)?;
    let kind = seg.lines[line].kind;
    let body = ydoc.to_prosemirror();
    let opened = seg.frames.last() == Some(&flow::Frame::Quote);
    let single = lines.len() == 1 && matches!(kind, Kind::Paragraph | Kind::Heading(_));
    match ev.key {
        Key::Enter if span.is_empty() && kind == Kind::Quote && !last_of_node(seg, line) => {
            let at: Vec<u32> = seg.parent.iter().copied().chain([node]).collect();
            Some(split(&at, node_at(&body, &at), line - lines.start))
        }
        Key::Backspace if opened && single && a == span.start => {
            Some(lift(&seg.parent, node_at(&body, &seg.parent), node as usize, 0))
        }
        Key::Enter if opened && single && span.is_empty() => {
            let quote = node_at(&body, &seg.parent);
            let k = node as usize;
            if k + 1 == children(quote).len() {
                Some(lift(&seg.parent, quote, k, 0))
            } else {
                Some(split(&seg.parent, quote, k))
            }
        }
        Key::Delete if opened && a == span.end && line + 1 == seg.lines.len() => {
            let quote = node_at(&body, &seg.parent);
            let (&qi, outer) = seg.parent.split_last()?;
            let container = node_at(&body, outer);
            let next = container["content"].get(qi as usize + 1)?;
            if node as usize + 1 != children(quote).len() || next["type"] != "paragraph" {
                return None;
            }
            let mut kids = children(quote);
            kids.push(next.clone());
            let chars = edit.text[span.start..a].chars().count();
            let caret = seg.parent.iter().copied().chain([node]).collect();
            Some(QuoteChange {
                at: seg.parent.clone(),
                nodes: vec![with_children(quote, &kids), serde_json::Value::Null],
                caret,
                chars,
            })
        }
        Key::Delete if !opened && a == span.end && line + 1 == seg.lines.len() => {
            let PieceView::Flow { seg: next, .. } = pieces.get(index + 1)? else { return None };
            let quote_at = [node + 1];
            if next.parent != quote_at || next.start != 0 || next.lines.first().map(|l| l.kind) != Some(Kind::Paragraph)
            {
                return None;
            }
            let mut change = lift(&quote_at, node_at(&body, &quote_at), 0, 0);
            change.caret = vec![node];
            change.chars = edit.text[span.start..a].chars().count();
            Some(change)
        }
        _ => None,
    }
}

/// The Quote button on a line of a quote shown as its own run: `toggleBlockquote`
/// lifts the line out of it.
pub fn lift_from_quote(app: &mut App, index: usize, tx: &mut Tx) -> bool {
    let change = (|| {
        let ed = app.editor.as_ref()?;
        let Body::Editable { ydoc, pieces } = &ed.body else { return None };
        let Some(PieceView::Flow { seg, edit, .. }) = pieces.get(index) else { return None };
        if seg.frames.last() != Some(&flow::Frame::Quote) {
            return None;
        }
        let a = edit.range().0;
        let (line, span) = flow::line_at(&seg.lines, a)?;
        let (node, _) = seg.top_of(line)?;
        let body = ydoc.to_prosemirror();
        Some(lift(&seg.parent, node_at(&body, &seg.parent), node as usize, edit.text[span.start..a].chars().count()))
    })();
    change.is_some_and(|change| restructure(app, change, tx))
}

/// Puts `change` into the body in one undo step and the caret where it says.
fn restructure(app: &mut App, change: QuoteChange, tx: &mut Tx) -> bool {
    use yrs::{Transact, XmlFragment};
    let Some(ed) = app.editor.as_mut() else { return false };
    let Body::Editable { ydoc, pieces } = &mut ed.body else { return false };
    let (&at, parent) = change.at.split_last().unwrap_or((&0, &[]));
    ydoc.new_undo_step();
    {
        let mut txn = ydoc.doc().transact_mut();
        let Some(holder) = ydoc.container(&txn, parent) else { return false };
        let drawn_in = change.nodes.last().is_some_and(serde_json::Value::is_null);
        holder.remove_range(&mut txn, at, if drawn_in { 2 } else { 1 });
        for (k, node) in change.nodes.iter().filter(|n| !n.is_null()).enumerate() {
            crate::doc::table::insert_node(&mut txn, &holder, at + k as u32, node);
        }
        crate::doc::table::ensure_trailing_paragraph(&mut txn, ydoc.fragment());
    }
    ydoc.new_undo_step();
    let old = std::mem::take(pieces);
    *pieces = super::project(ydoc, old);
    let body = ydoc.to_prosemirror();
    if let Some((i, byte)) = super::run_point(pieces, &body, &change.caret, change.chars) {
        for (j, piece) in pieces.iter_mut().enumerate() {
            if let PieceView::Flow { edit, .. } = piece {
                edit.focused = j == i;
                if j == i {
                    edit.set_caret(byte);
                }
            }
        }
    }
    ed.ghost = None;
    ed.words = super::count_words(ydoc);
    ed.mark_dirty(tx);
    true
}

/// The keys TipTap's list keymap takes in an item shown as more than a line (one holding
/// a table): Enter splits the item at the caret (`splitListItem`), everything after the
/// caret going into a new item after it, or, on the item's empty last paragraph, lifts
/// that paragraph out after the list; Backspace at the start of the item's first
/// paragraph lifts the whole item out of the list (`liftListItem`), the list split around
/// its blocks.
fn item_change(app: &App, index: usize, ev: &KeyEvent) -> Option<QuoteChange> {
    let bare = !ev.mods.shift && !ev.mods.cmd && !ev.mods.ctrl && !ev.mods.alt;
    let ed = app.editor.as_ref()?;
    let Body::Editable { ydoc, pieces } = &ed.body else { return None };
    let Some(PieceView::Flow { seg, edit, .. }) = pieces.get(index) else { return None };
    let (a, b) = edit.range();
    if !bare || a != b || ed.mode == Mode::Viewing || !matches!(seg.frames.last(), Some(flow::Frame::Item { .. })) {
        return None;
    }
    let (line, span) = flow::line_at(&seg.lines, a)?;
    let (node, lines) = seg.top_of(line)?;
    if lines.len() != 1 || seg.lines[line].kind != Kind::Paragraph {
        return None;
    }
    let (&i, list_path) = seg.parent.split_last()?;
    let (&list_at, outer) = list_path.split_last()?;
    let body = ydoc.to_prosemirror();
    let list = node_at(&body, list_path);
    let items = children(list);
    let item = items.get(i as usize)?;
    let kids = children(item);
    let (i, k) = (i as usize, node as usize);
    let caret_at = |path: Vec<u32>| QuoteChange { at: list_path.to_vec(), nodes: Vec::new(), caret: path, chars: 0 };
    match ev.key {
        Key::Backspace if a == span.start && k == 0 => {
            let mut change = caret_at(outer.iter().copied().chain([list_at + u32::from(i > 0)]).collect());
            if i > 0 {
                change.nodes.push(with_children(list, &items[..i]));
            }
            change.nodes.extend(kids);
            if i + 1 < items.len() {
                change.nodes.push(with_children(list, &items[i + 1..]));
            }
            Some(change)
        }
        Key::Enter if span.is_empty() && k > 0 && k + 1 == kids.len() => {
            let mut kept = items[..i].to_vec();
            kept.push(with_children(item, &kids[..k]));
            let mut change = caret_at(outer.iter().copied().chain([list_at + 1]).collect());
            change.nodes.push(with_children(list, &kept));
            change.nodes.push(kids[k].clone());
            if i + 1 < items.len() {
                change.nodes.push(with_children(list, &items[i + 1..]));
            }
            Some(change)
        }
        Key::Enter => {
            let chars = edit.text[span.start..a].chars().count();
            let paragraph = &kids[k];
            let (left, right) =
                super::split_inline(paragraph["content"].as_array().map(Vec::as_slice).unwrap_or_default(), chars);
            let first: Vec<_> =
                kids[..k].iter().cloned().chain([super::with_content(paragraph.clone(), left)]).collect();
            let second: Vec<_> = [super::with_content(paragraph.clone(), right)]
                .into_iter()
                .chain(kids[k + 1..].iter().cloned())
                .collect();
            let mut all = items[..i].to_vec();
            all.push(with_children(item, &first));
            all.push(with_children(item, &second));
            all.extend(items[i + 1..].iter().cloned());
            let mut change = caret_at(list_path.iter().copied().chain([i as u32 + 1, 0]).collect());
            change.nodes.push(with_children(list, &all));
            Some(change)
        }
        _ => None,
    }
}

/// Backspace at the start of a paragraph after a list: ProseMirror's `joinBackward`
/// moves the paragraph whole into the list's deepest last item, as that item's last
/// paragraph. The caret follows the moved text to its end, or, for an empty paragraph,
/// goes to the start of the block after it.
fn join_into_list(app: &App, index: usize, ev: &KeyEvent) -> Option<QuoteChange> {
    let bare = !ev.mods.shift && !ev.mods.cmd && !ev.mods.ctrl && !ev.mods.alt;
    let ed = app.editor.as_ref()?;
    let Body::Editable { ydoc, pieces } = &ed.body else { return None };
    let Some(PieceView::Flow { seg, edit, .. }) = pieces.get(index) else { return None };
    let (a, b) = edit.range();
    if !bare || ev.key != Key::Backspace || a != b || ed.mode == Mode::Viewing {
        return None;
    }
    let (line, span) = flow::line_at(&seg.lines, a)?;
    let (node, lines) = seg.top_of(line)?;
    let code = seg.lines[line].kind == Kind::Code;
    let paragraph = lines.len() == 1 && seg.lines[line].kind == Kind::Paragraph;
    if a != span.start || lines.start != line || !(paragraph || code) || node == 0 {
        return None;
    }
    let body = ydoc.to_prosemirror();
    let container = node_at(&body, &seg.parent);
    let list_at: Vec<u32> = seg.parent.iter().copied().chain([node - 1]).collect();
    let list = node_at(&body, &list_at);
    if !matches!(list["type"].as_str(), Some("bulletList" | "orderedList")) {
        return None;
    }
    let paragraph = container["content"].get(node as usize)?.clone();
    let mut item_path = Vec::new();
    let mut at = list;
    loop {
        let kids = children(at);
        let last = kids.len().checked_sub(1)?;
        item_path.push(last as u32);
        let item = &at["content"][last];
        let inner = children(item);
        match inner.last() {
            Some(nested) if matches!(nested["type"].as_str(), Some("bulletList" | "orderedList")) => {
                item_path.push(inner.len() as u32 - 1);
                at = &item["content"][inner.len() - 1];
            }
            _ => break,
        }
    }
    let moved_index = children(node_at(list, &item_path)).len() as u32;
    let mut new_list = list.clone();
    let mut target = &mut new_list;
    for &k in &item_path {
        target = &mut target["content"][k as usize];
    }
    let mut kids = children(target);
    kids.push(paragraph.clone());
    *target = with_children(target, &kids);
    let text: usize = edit.text[span.start..span.end].chars().count();
    let (caret, chars) = if code || (text == 0 && container["content"].get(node as usize + 1).is_some()) {
        (seg.parent.iter().copied().chain([node]).collect(), 0)
    } else {
        (list_at.iter().copied().chain(item_path).chain([moved_index]).collect(), text)
    };
    Some(QuoteChange { at: list_at, nodes: vec![new_list, serde_json::Value::Null], caret, chars })
}

/// Enter on an empty nested list item with items after it in its list. TipTap's
/// `splitListItem` declines (it only splits the outer item for the last one), so
/// ProseMirror's `liftEmptyBlock` lifts the empty paragraph out of the nested list into
/// the item holding it, splitting the nested list around it.
fn lift_empty_nested(app: &App, index: usize, ev: &KeyEvent) -> Option<QuoteChange> {
    let bare = !ev.mods.shift && !ev.mods.cmd && !ev.mods.ctrl && !ev.mods.alt;
    let ed = app.editor.as_ref()?;
    let Body::Editable { ydoc, pieces } = &ed.body else { return None };
    let Some(PieceView::Flow { seg, edit, .. }) = pieces.get(index) else { return None };
    let (a, b) = edit.range();
    if !bare || ev.key != Key::Enter || a != b || ed.mode == Mode::Viewing {
        return None;
    }
    let (line, span) = flow::line_at(&seg.lines, a)?;
    let level = list_level(seg.lines[line].kind).filter(|&l| l > 0)?;
    if !span.is_empty() {
        return None;
    }
    let sibling_after = seg.lines[line + 1..]
        .iter()
        .map(|l| list_level(l.kind))
        .take_while(|l| l.is_some_and(|l| l >= level))
        .any(|l| l == Some(level));
    if !sibling_after || seg.lines.get(line + 1).is_some_and(|n| list_level(n.kind).is_some_and(|l| l > level)) {
        return None;
    }
    let (node, lines) = seg.top_of(line)?;
    let top: Vec<u32> = seg.parent.iter().copied().chain([node]).collect();
    let body = ydoc.to_prosemirror();
    let list = node_at(&body, &top);
    // Each line of a list run is one item's paragraph, in document order.
    let mut paragraphs = Vec::new();
    textblock_paths(list, &mut Vec::new(), &mut paragraphs);
    let path = paragraphs.get(line - lines.start)?;
    let (&item_index, rest) = path[..path.len() - 1].split_last()?;
    let (&nested_index, outer_item) = rest.split_last()?;
    let nested = node_at(list, rest);
    let items = children(nested);
    let i = item_index as usize;
    let mut lifted = children(node_at(list, outer_item));
    let mut replacement = Vec::new();
    if i > 0 {
        replacement.push(with_children(nested, &items[..i]));
    }
    replacement.push(node_at(list, path).clone());
    replacement.push(with_children(nested, &items[i + 1..]));
    let at = nested_index as usize;
    let caret_index = nested_index + u32::from(i > 0);
    lifted.splice(at..=at, replacement);
    let mut new_list = list.clone();
    let mut target = &mut new_list;
    for &k in outer_item {
        target = &mut target["content"][k as usize];
    }
    *target = with_children(target, &lifted);
    let caret = top.iter().copied().chain(outer_item.iter().copied()).chain([caret_index]).collect();
    Some(QuoteChange { at: top, nodes: vec![new_list], caret, chars: 0 })
}

fn textblock_paths(node: &serde_json::Value, at: &mut Vec<u32>, out: &mut Vec<Vec<u32>>) {
    for (k, kid) in children(node).iter().enumerate() {
        at.push(k as u32);
        if matches!(kid["type"].as_str(), Some("paragraph" | "heading")) {
            out.push(at.clone());
        } else {
            textblock_paths(kid, at, out);
        }
        at.pop();
    }
}

/// Backspace at the start of a code block of several lines after a paragraph or heading
/// with text: TipTap joins the block's whole text into it behind a hard break, its
/// newlines kept as text, and the caret lands after the break. A single line joins as
/// plain text, which the run's own join already does.
fn join_code_lines(app: &App, index: usize, ev: &KeyEvent) -> Option<QuoteChange> {
    let bare = !ev.mods.shift && !ev.mods.cmd && !ev.mods.ctrl && !ev.mods.alt;
    let ed = app.editor.as_ref()?;
    let Body::Editable { ydoc, pieces } = &ed.body else { return None };
    let Some(PieceView::Flow { seg, edit, .. }) = pieces.get(index) else { return None };
    let (a, b) = edit.range();
    if !bare || ev.key != Key::Backspace || a != b || ed.mode == Mode::Viewing {
        return None;
    }
    let (line, span) = flow::line_at(&seg.lines, a)?;
    let (node, lines) = seg.top_of(line)?;
    if a != span.start || lines.start != line || lines.len() < 2 || seg.lines[line].kind != Kind::Code || node == 0 {
        return None;
    }
    let body = ydoc.to_prosemirror();
    let container = node_at(&body, &seg.parent);
    let before = container["content"].get(node as usize - 1)?;
    let inline = children(before);
    if !matches!(before["type"].as_str(), Some("paragraph" | "heading")) || inline.is_empty() {
        return None;
    }
    let text: String =
        children(&container["content"][node as usize]).iter().filter_map(|t| t["text"].as_str()).collect();
    let chars = inline.iter().map(|n| n["text"].as_str().map_or(1, |t| t.chars().count())).sum::<usize>() + 1;
    let joined: Vec<_> =
        inline.into_iter().chain([json!({ "type": "hardBreak" }), json!({ "type": "text", "text": text })]).collect();
    let at: Vec<u32> = seg.parent.iter().copied().chain([node - 1]).collect();
    Some(QuoteChange {
        at: at.clone(),
        nodes: vec![with_children(before, &joined), serde_json::Value::Null],
        caret: at,
        chars,
    })
}
