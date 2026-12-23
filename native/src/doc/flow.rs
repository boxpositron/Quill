//! The editable view of a body: runs of "flow" nodes (paragraphs, headings,
//! single-paragraph list items, quotes, code lines) become one rich
//! `TextEdit` each; every other node is shown read-only between them.
//!
//! An edit is written back as the smallest Yjs change that explains it. When
//! the shape of the lines is unchanged, each changed line's `XmlText` is
//! patched in place (a text splice, then format calls for the marks the editor
//! shows). Otherwise the top-level nodes around the change are rebuilt, and a
//! character diff carries every attribute the editor does not show (highlight,
//! text style, comment and suggestion marks, alignment) onto the text that
//! survived. Nothing the editor cannot display is dropped by an edit it did
//! not touch.

use std::collections::BTreeMap;
use std::ops::Range;

use rune::{Block, Mark, MarkRange, TextEdit};
use serde_json::{Value, json};
use yrs::types::text::YChange;
use yrs::types::xml::{XmlDeltaPrelim, XmlIn};
use yrs::types::{Attrs, Delta};
use yrs::{
    Any, In, Out, ReadTxn, Text, TransactionMut, Xml, XmlElementPrelim, XmlElementRef, XmlFragment, XmlFragmentRef,
    XmlOut, XmlTextRef,
};

use super::json::{any_to_json, json_to_any};
use super::pm::{element_attrs, element_to_json};

pub type AttrMap = BTreeMap<String, Value>;

const VISIBLE: [&str; 6] = ["bold", "italic", "underline", "strike", "code", "link"];

/// The run attribute holding an inline atom (a mention or inline math) as
/// `{"type": tag, "attrs": stored attributes}`. Never written to Yjs: a run that
/// still shows the atom's text becomes the element again.
pub const ATOM: &str = "quill:atom";
const ATOM_TAGS: [&str; 2] = ["mention", "inlineMath"];

/// What an inline atom shows in the editor, as `renderText` gives it: `@Label`
/// for a mention, the LaTeX source for math. `None` for an atom with nothing to show.
pub fn atom_text(node: &Value) -> Option<String> {
    let attr = |key: &str| node["attrs"][key].as_str().filter(|s| !s.is_empty());
    match node["type"].as_str()? {
        "mention" => attr("label").map(|label| format!("@{label}")),
        "inlineMath" => attr("latex").map(str::to_string),
        _ => None,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Paragraph,
    Heading(u8),
    Bullet(u8),
    Numbered(u8),
    Quote,
    Code,
}

impl Kind {
    pub fn block(self) -> Block {
        match self {
            Kind::Paragraph | Kind::Heading(_) => Block::Paragraph,
            Kind::Bullet(l) => Block::Bullet(l),
            Kind::Numbered(l) => Block::Numbered(l),
            Kind::Quote => Block::Quote,
            Kind::Code => Block::Code,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Run {
    pub text: String,
    /// Every Yjs format attribute on the run, by its stored key.
    pub attrs: AttrMap,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub kind: Kind,
    pub runs: Vec<Run>,
    /// Attributes of the paragraph, heading or code block holding the line.
    pub node_attrs: AttrMap,
    /// Attributes of the top-level node the line belongs to (list, quote, code block).
    pub top_attrs: AttrMap,
    loc: Option<Loc>,
}

#[derive(Clone, Debug, PartialEq)]
struct Loc {
    /// Child indices from the fragment to the element holding the line's text.
    path: Vec<u32>,
    /// Where the line starts inside that element's text, in UTF-16 units.
    offset: u32,
}

impl Line {
    pub fn text(&self) -> String {
        self.runs.iter().map(|r| r.text.as_str()).collect()
    }

    fn empty(kind: Kind) -> Line {
        Line { kind, runs: Vec::new(), node_attrs: AttrMap::new(), top_attrs: AttrMap::new(), loc: None }
    }
}

/// Each line's bytes in the run `to_edit` builds from `lines`. A hard break is a newline
/// inside its line, so one line can be several of the field's paragraphs: index lines by
/// these, never by `TextEdit::paragraphs`.
pub fn line_spans(lines: &[Line]) -> Vec<std::ops::Range<usize>> {
    let mut start = 0usize;
    lines
        .iter()
        .map(|line| {
            let end = start + line.runs.iter().map(|r| r.text.len()).sum::<usize>();
            let span = start..end;
            start = end + 1;
            span
        })
        .collect()
}

/// The line holding byte `at` of the run, and that line's bytes.
pub fn line_at(lines: &[Line], at: usize) -> Option<(usize, std::ops::Range<usize>)> {
    line_spans(lines).into_iter().enumerate().find(|(_, s)| s.start <= at && at <= s.end)
}

/// The bytes of the atom (a mention or inline formula) that ends at `caret` when
/// `backward`, or starts there otherwise, in the field text `to_edit` builds from `lines`:
/// Backspace and Delete take an atom whole, as ProseMirror does.
pub fn atom_beside(lines: &[Line], caret: usize, backward: bool) -> Option<std::ops::Range<usize>> {
    let mut at = 0usize;
    for (i, line) in lines.iter().enumerate() {
        if i > 0 {
            at += 1;
        }
        for run in &line.runs {
            let end = at + run.text.len();
            if run.attrs.contains_key(ATOM) && end > at && (if backward { end } else { at }) == caret {
                return Some(at..end);
            }
            at = end;
        }
    }
    None
}

#[derive(Clone, Debug, PartialEq)]
pub struct Segment {
    /// Child indices from the body to the element holding the segment's nodes: empty
    /// for the body itself, the quote's index for a run inside a quote that also holds
    /// a node the editor does not edit, such as a table.
    pub parent: Vec<u32>,
    /// The quotes and list items around the segment, outermost first.
    pub frames: Vec<Frame>,
    /// The segment's nodes are items of the list at `parent` (a list opened around an
    /// item it cannot show as a line), not blocks.
    items: bool,
    /// Index of the segment's first node in its parent.
    pub start: u32,
    /// Line ranges of each top-level node, in order. Empty when the segment
    /// is the placeholder line of an empty body or after a read-only node.
    nodes: Vec<Range<usize>>,
    node_groups: Vec<Group>,
    pub lines: Vec<Line>,
}

impl Segment {
    /// The fragment index of the top-level node holding `line`, and that node's lines.
    /// The fragment index after the segment's last node.
    pub fn end(&self) -> u32 {
        self.start + self.nodes.len() as u32
    }

    /// The number each numbered list in the segment starts at, as `(line, start)` pairs by
    /// the field's newline-delimited line (a hard break counts as a line), for
    /// `El::list_starts`: a list's own `start`, and for the items of a list opened around an
    /// item it cannot show as a line, the number of the segment's first item.
    pub fn list_starts(&self) -> Vec<(u32, u32)> {
        let mut out = Vec::new();
        let mut at = 0u32;
        for (k, line) in self.lines.iter().enumerate() {
            let first = if self.items { k == 0 } else { self.nodes.iter().any(|r| r.start == k) };
            if first && line.kind == Kind::Numbered(0) {
                // Yjs keeps a number set from Rust as a float, one from the web as an integer.
                let start = line
                    .top_attrs
                    .get("start")
                    .and_then(|v| v.as_u64().or_else(|| v.as_f64().map(|f| f as u64)))
                    .unwrap_or(1);
                let skipped = if self.items { u64::from(self.start) } else { 0 };
                out.push((at, u32::try_from(start + skipped).unwrap_or(u32::MAX)));
            }
            at += 1 + line.text().matches('\n').count() as u32;
        }
        out
    }

    /// Each newline-delimited line's `textAlign` (a hard break's lines share their paragraph's),
    /// for the field's per-line alignment.
    pub fn aligns(&self) -> Vec<Option<&str>> {
        let mut out = Vec::new();
        for line in &self.lines {
            let align = line.node_attrs.get("textAlign").and_then(Value::as_str);
            out.extend(std::iter::repeat_n(align, 1 + line.text().matches('\n').count()));
        }
        out
    }

    /// The first line of the top-level node at fragment index `at`.
    pub fn first_line_of(&self, at: u32) -> Option<usize> {
        self.nodes.get(at.checked_sub(self.start)? as usize).map(|r| r.start)
    }

    pub fn top_of(&self, line: usize) -> Option<(u32, Range<usize>)> {
        let k = self.nodes.iter().position(|r| r.contains(&line))?;
        Some((self.start + k as u32, self.nodes[k].clone()))
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Piece {
    Flow(Segment),
    /// A node the native editor shows but does not edit, as ProseMirror JSON, at
    /// `path` from the body, inside `frames`.
    ReadOnly {
        path: Vec<u32>,
        node: Value,
        frames: Vec<Frame>,
    },
}

/// What holds a run or block besides the body: a quote, or a list item, whose first
/// paragraph shows the item's marker.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Frame {
    Quote,
    Item { ordered: bool, number: u64 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Group {
    Plain,
    Bullet,
    Ordered,
    Quote,
    Code,
}

impl Group {
    fn merges(self) -> bool {
        self != Group::Plain
    }
}

pub fn project<T: ReadTxn>(txn: &T, fragment: &impl XmlFragment) -> Vec<Piece> {
    let mut pieces = Vec::new();
    project_into(txn, fragment, &[], &[], &mut pieces);
    if !matches!(pieces.last(), Some(Piece::Flow(seg)) if seg.parent.is_empty()) {
        let start = fragment.len(txn);
        pieces.push(Piece::Flow(Segment {
            parent: vec![],
            frames: vec![],
            items: false,
            start,
            nodes: vec![],
            node_groups: vec![],
            lines: vec![Line::empty(Kind::Paragraph)],
        }));
    }
    pieces
}

/// A quote holding blocks the editor cannot edit (a table, a picture) is opened: its
/// children are projected as the body's are, so the text around such a block is edited
/// in place and the block shown, instead of the whole quote being read-only.
fn opens<T: ReadTxn>(txn: &T, element: &XmlElementRef) -> bool {
    match element.tag().as_ref() {
        "blockquote" => element.len(txn) > 0,
        "bulletList" | "orderedList" => {
            element.len(txn) > 0
                && element.children(txn).all(|item| {
                    matches!(&item, XmlOut::Element(item) if item.tag().as_ref() == "listItem"
                        && matches!(item.get(txn, 0), Some(XmlOut::Element(p)) if p.tag().as_ref() == "paragraph"))
                })
        }
        _ => false,
    }
}

/// A list holding an item a line cannot show (a table, a picture, a second paragraph):
/// runs of the items that are lines, as items of the list, and each other item opened
/// as a quote is, its marker on its first paragraph.
fn project_list<T: ReadTxn>(txn: &T, list: &XmlElementRef, path: &[u32], frames: &[Frame], pieces: &mut Vec<Piece>) {
    let ordered = list.tag().as_ref() == "orderedList";
    let top_attrs = attr_map(element_attrs(txn, list));
    let first = top_attrs.get("start").and_then(Value::as_u64).unwrap_or(1);
    let mut current: Option<Segment> = None;
    for (i, item) in list.children(txn).enumerate() {
        let i = i as u32;
        let XmlOut::Element(item) = item else { continue };
        match read_item(txn, &item, ordered, 0, vec![i]) {
            Some(mut lines) => {
                for line in &mut lines {
                    line.top_attrs = top_attrs.clone();
                }
                let seg = current.get_or_insert_with(|| Segment {
                    parent: path.to_vec(),
                    frames: frames.to_vec(),
                    items: true,
                    start: i,
                    nodes: vec![],
                    node_groups: vec![],
                    lines: vec![],
                });
                let from = seg.lines.len();
                seg.lines.append(&mut lines);
                seg.nodes.push(from..seg.lines.len());
                seg.node_groups.push(Group::Plain);
            }
            None => {
                if let Some(seg) = current.take() {
                    pieces.push(Piece::Flow(seg));
                }
                let mut item_path = path.to_vec();
                item_path.push(i);
                let mut inner = frames.to_vec();
                inner.push(Frame::Item { ordered, number: first + u64::from(i) });
                project_into(txn, &item, &item_path, &inner, pieces);
            }
        }
    }
    if let Some(seg) = current.take() {
        pieces.push(Piece::Flow(seg));
    }
}

fn project_into<T: ReadTxn>(
    txn: &T,
    fragment: &impl XmlFragment,
    parent: &[u32],
    frames: &[Frame],
    pieces: &mut Vec<Piece>,
) {
    let mut current: Option<Segment> = None;
    let fresh = |start: u32| Segment {
        parent: parent.to_vec(),
        frames: frames.to_vec(),
        items: false,
        start,
        nodes: vec![],
        node_groups: vec![],
        lines: vec![],
    };
    for (index, child) in fragment.children(txn).enumerate() {
        let index = index as u32;
        let XmlOut::Element(element) = child else { continue };
        match read_top(txn, &element, index) {
            Some((group, mut lines)) => {
                let seg = current.get_or_insert_with(|| fresh(index));
                if group.merges() && seg.node_groups.last() == Some(&group) {
                    pieces.push(Piece::Flow(current.take().unwrap_or_else(|| unreachable!())));
                    current = Some(fresh(index));
                }
                let seg = current.as_mut().unwrap_or_else(|| unreachable!());
                let from = seg.lines.len();
                seg.lines.append(&mut lines);
                seg.nodes.push(from..seg.lines.len());
                seg.node_groups.push(group);
            }
            None => {
                if let Some(seg) = current.take() {
                    pieces.push(Piece::Flow(seg));
                }
                let mut path = parent.to_vec();
                path.push(index);
                if opens(txn, &element) && element.tag().as_ref() == "blockquote" {
                    let mut inner = frames.to_vec();
                    inner.push(Frame::Quote);
                    project_into(txn, &element, &path, &inner, pieces);
                } else if opens(txn, &element) {
                    project_list(txn, &element, &path, frames, pieces);
                } else {
                    pieces.push(Piece::ReadOnly {
                        path,
                        node: element_to_json(txn, &element),
                        frames: frames.to_vec(),
                    });
                }
            }
        }
    }
    if let Some(seg) = current.take() {
        pieces.push(Piece::Flow(seg));
    }
}

fn read_top<T: ReadTxn>(txn: &T, element: &XmlElementRef, index: u32) -> Option<(Group, Vec<Line>)> {
    let top_attrs = attr_map(element_attrs(txn, element));
    let path = vec![index];
    let mut lines = match element.tag().as_ref() {
        "paragraph" => (Group::Plain, vec![read_line(txn, element, Kind::Paragraph, path)?]),
        "heading" => {
            let level = top_attrs.get("level").and_then(Value::as_u64).unwrap_or(1).clamp(1, 6) as u8;
            (Group::Plain, vec![read_line(txn, element, Kind::Heading(level), path)?])
        }
        "blockquote" => {
            let mut lines = Vec::new();
            for (i, child) in element.children(txn).enumerate() {
                let XmlOut::Element(p) = child else { return None };
                if p.tag().as_ref() != "paragraph" {
                    return None;
                }
                lines.push(read_line(txn, &p, Kind::Quote, vec![index, i as u32])?);
            }
            if lines.is_empty() {
                return None;
            }
            (Group::Quote, lines)
        }
        "codeBlock" => (Group::Code, read_code(txn, element, path)?),
        "bulletList" => (Group::Bullet, read_list(txn, element, false, 0, path)?),
        "orderedList" => (Group::Ordered, read_list(txn, element, true, 0, path)?),
        _ => return None,
    };
    for line in &mut lines.1 {
        line.top_attrs = top_attrs.clone();
    }
    Some(lines)
}

/// A paragraph-like element is editable when it holds only text, hard breaks,
/// mentions and inline math. A hard break is a `\n` in the line's text, an
/// atom its `atom_text` carrying `ATOM`. Only a line that is one text can be patched in place;
/// others are rebuilt when they change.
fn read_line<T: ReadTxn>(txn: &T, element: &XmlElementRef, kind: Kind, path: Vec<u32>) -> Option<Line> {
    let simple = only_text(txn, element);
    let mut runs = Vec::new();
    for child in element.children(txn) {
        match child {
            XmlOut::Text(text) => runs.extend(read_runs(txn, &text)),
            XmlOut::Element(e) if e.tag().as_ref() == "hardBreak" && e.attributes(txn).next().is_none() => {
                runs.push(Run { text: "\n".into(), attrs: AttrMap::new() })
            }
            XmlOut::Element(e) if ATOM_TAGS.contains(&e.tag().as_ref()) && e.children(txn).next().is_none() => {
                let node = json!({ "type": e.tag().as_ref(), "attrs": Value::Object(element_attrs(txn, &e)) });
                runs.push(Run { text: atom_text(&node)?, attrs: AttrMap::from([(ATOM.to_string(), node)]) });
            }
            _ => return None,
        }
    }
    Some(Line {
        kind,
        runs,
        node_attrs: attr_map(element_attrs(txn, element)),
        top_attrs: AttrMap::new(),
        loc: simple.map(|_| Loc { path, offset: 0 }),
    })
}

fn only_text<T: ReadTxn>(txn: &T, element: &XmlElementRef) -> Option<Option<XmlTextRef>> {
    let mut children = element.children(txn);
    let first = children.next();
    if children.next().is_some() {
        return None;
    }
    match first {
        None => Some(None),
        Some(XmlOut::Text(text)) => Some(Some(text)),
        Some(_) => None,
    }
}

fn read_runs<T: ReadTxn>(txn: &T, text: &XmlTextRef) -> Vec<Run> {
    text.diff(txn, YChange::identity)
        .into_iter()
        .filter_map(|d| {
            let Out::Any(Any::String(s)) = d.insert else { return None };
            let attrs = d
                .attributes
                .map(|a| a.iter().map(|(k, v)| (k.to_string(), any_to_json(v))).collect())
                .unwrap_or_default();
            Some(Run { text: s.to_string(), attrs })
        })
        .collect()
}

fn read_code<T: ReadTxn>(txn: &T, element: &XmlElementRef, path: Vec<u32>) -> Option<Vec<Line>> {
    let node_attrs = attr_map(element_attrs(txn, element));
    let runs = match only_text(txn, element)? {
        Some(text) => read_runs(txn, &text),
        None => Vec::new(),
    };
    let mut lines = vec![Line {
        kind: Kind::Code,
        runs: vec![],
        node_attrs: node_attrs.clone(),
        top_attrs: AttrMap::new(),
        loc: Some(Loc { path: path.clone(), offset: 0 }),
    }];
    let mut offset = 0u32;
    for run in runs {
        let mut parts = run.text.split('\n').peekable();
        while let Some(part) = parts.next() {
            if !part.is_empty() {
                lines
                    .last_mut()
                    .unwrap_or_else(|| unreachable!())
                    .runs
                    .push(Run { text: part.into(), attrs: run.attrs.clone() });
            }
            offset += utf16(part);
            if parts.peek().is_some() {
                offset += 1;
                lines.push(Line {
                    kind: Kind::Code,
                    runs: vec![],
                    node_attrs: node_attrs.clone(),
                    top_attrs: AttrMap::new(),
                    loc: Some(Loc { path: path.clone(), offset }),
                });
            }
        }
    }
    Some(lines)
}

fn read_list<T: ReadTxn>(txn: &T, list: &XmlElementRef, ordered: bool, level: u8, path: Vec<u32>) -> Option<Vec<Line>> {
    if level > 3 {
        return None;
    }
    let mut lines = Vec::new();
    for (i, item) in list.children(txn).enumerate() {
        let XmlOut::Element(item) = item else { return None };
        let mut item_path = path.clone();
        item_path.push(i as u32);
        lines.extend(read_item(txn, &item, ordered, level, item_path)?);
    }
    if lines.is_empty() { None } else { Some(lines) }
}

/// The lines of one list item at `path`: its paragraph, then the items of a list nested
/// in it. `None` for an item holding anything else.
fn read_item<T: ReadTxn>(txn: &T, item: &XmlElementRef, ordered: bool, level: u8, path: Vec<u32>) -> Option<Vec<Line>> {
    if level > 3 || item.tag().as_ref() != "listItem" {
        return None;
    }
    let kind = if ordered { Kind::Numbered(level) } else { Kind::Bullet(level) };
    let mut parts = item.children(txn);
    let Some(XmlOut::Element(p)) = parts.next() else { return None };
    if p.tag().as_ref() != "paragraph" {
        return None;
    }
    let mut lines = vec![read_line(txn, &p, kind, path.iter().copied().chain([0]).collect())?];
    if let Some(nested) = parts.next() {
        let XmlOut::Element(nested) = nested else { return None };
        let nested_ordered = match nested.tag().as_ref() {
            "bulletList" => false,
            "orderedList" => true,
            _ => return None,
        };
        lines.extend(read_list(txn, &nested, nested_ordered, level + 1, path.iter().copied().chain([1]).collect())?);
    }
    if parts.next().is_some() {
        return None;
    }
    Some(lines)
}

fn attr_map(map: serde_json::Map<String, Value>) -> AttrMap {
    map.into_iter().collect()
}

pub fn utf16(s: &str) -> u32 {
    s.encode_utf16().count() as u32
}

/// What a line looks like in the editor: its block, text and the marks the
/// editor draws. Two lines that agree here differ only in what it hides.
#[derive(Clone, Debug, PartialEq)]
pub struct Visible {
    pub block: Block,
    pub text: String,
    /// Per character, the visible marks as stored attributes.
    pub marks: Vec<AttrMap>,
}

fn visible_attrs(attrs: &AttrMap) -> AttrMap {
    attrs.iter().filter(|(k, _)| VISIBLE.contains(&k.as_str())).map(|(k, v)| (k.clone(), v.clone())).collect()
}

fn hidden_attrs(attrs: &AttrMap) -> AttrMap {
    attrs.iter().filter(|(k, _)| !VISIBLE.contains(&k.as_str())).map(|(k, v)| (k.clone(), v.clone())).collect()
}

/// Visible marks compare by kind, and links by their address only.
fn same_visible(a: &AttrMap, b: &AttrMap) -> bool {
    a.len() == b.len()
        && a.iter().all(|(k, v)| b.get(k).is_some_and(|w| if k == "link" { href(v) == href(w) } else { true }))
}

fn href(v: &Value) -> Option<&str> {
    v.get("href").and_then(Value::as_str)
}

impl Line {
    pub fn visible(&self) -> Visible {
        let mut marks = Vec::new();
        for run in &self.runs {
            let vis = if self.kind == Kind::Code || run.attrs.contains_key(ATOM) {
                AttrMap::new()
            } else {
                visible_attrs(&run.attrs)
            };
            marks.extend(run.text.chars().map(|c| if c == '\n' { AttrMap::new() } else { vis.clone() }));
        }
        Visible { block: self.kind.block(), text: self.text(), marks }
    }
}

impl Visible {
    fn same(&self, other: &Visible) -> bool {
        self.block == other.block
            && self.text == other.text
            && self.marks.len() == other.marks.len()
            && self.marks.iter().zip(&other.marks).all(|(a, b)| same_visible(a, b))
    }
}

fn mark_attr(mark: &Mark) -> Option<(&'static str, Value)> {
    Some(match mark {
        Mark::Bold => ("bold", json!({})),
        Mark::Italic => ("italic", json!({})),
        Mark::Underline => ("underline", json!({})),
        Mark::Strike => ("strike", json!({})),
        Mark::Code => ("code", json!({})),
        Mark::Link(url) => ("link", link_attrs(url)),
        _ => return None,
    })
}

/// TipTap's Link mark with its default attributes, as the web editor writes it.
fn link_attrs(url: &str) -> Value {
    json!({ "href": url, "target": "_blank", "rel": "noopener noreferrer nofollow", "class": null })
}

fn attr_mark(key: &str, value: &Value) -> Option<Mark> {
    Some(match key {
        "bold" => Mark::Bold,
        "italic" => Mark::Italic,
        "underline" => Mark::Underline,
        "strike" => Mark::Strike,
        "code" => Mark::Code,
        "link" => Mark::Link(href(value)?.to_string()),
        _ => return None,
    })
}

pub fn allowed_marks() -> [Mark; 6] {
    [Mark::Bold, Mark::Italic, Mark::Underline, Mark::Strike, Mark::Code, Mark::Link(String::new())]
}

/// The id prefix of an inline formula's pill: the field draws the pill as the formula
/// typeset, keeps it whole, and keeps its LaTeX as the pill's text.
pub const MATH_PILL: &str = "math:";
/// The id prefix of a mention's pill, before its `kind` (`file`, `section`…).
pub const MENTION_PILL: &str = "mention:";

/// An atom's pill in the field, which keeps it whole as ProseMirror keeps an atom: the
/// caret steps over it and deleting takes it all.
fn pill_id(atom: &Value) -> Option<String> {
    match atom["type"].as_str()? {
        "inlineMath" => Some(format!("{MATH_PILL}{}", atom["attrs"]["latex"].as_str().unwrap_or_default())),
        "mention" => Some(format!("{MENTION_PILL}{}", atom["attrs"]["kind"].as_str().unwrap_or_default())),
        _ => None,
    }
}

pub fn to_edit(lines: &[Line]) -> TextEdit {
    let mut text = String::new();
    let mut marks: Vec<MarkRange> = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        if i > 0 {
            text.push('\n');
        }
        for run in &line.runs {
            let start = text.len();
            text.push_str(&run.text);
            if let Some(id) = run.attrs.get(ATOM).and_then(pill_id) {
                marks.push(MarkRange::new(start..text.len(), Mark::Pill(id)));
            }
            if line.kind == Kind::Code || run.attrs.contains_key(ATOM) {
                continue;
            }
            for (key, value) in &run.attrs {
                if let Some(mark) = attr_mark(key, value) {
                    match marks.iter_mut().rev().find(|m| m.mark == mark && m.end == start) {
                        Some(prev) => prev.end = text.len(),
                        None => marks.push(MarkRange::new(start..text.len(), mark)),
                    }
                }
            }
        }
    }
    let mut blocks = Vec::new();
    let mut soft = Vec::new();
    for line in lines {
        blocks.push(line.kind.block());
        for _ in line.text().matches('\n') {
            soft.push(blocks.len() as u32);
            blocks.push(line.kind.block());
        }
    }
    TextEdit::from_parts(text, marks, blocks).with_soft_breaks(soft).rich().allow_marks(allowed_marks()).allow_blocks([
        Block::Bullet(0),
        Block::Numbered(0),
        Block::Quote,
        Block::Code,
    ])
}

pub fn read_edit(edit: &TextEdit) -> Vec<Visible> {
    edit.paragraphs()
        .into_iter()
        .map(|p| {
            let text = edit.text[p.range.clone()].to_string();
            let mut marks = Vec::with_capacity(text.chars().count());
            for (offset, _) in text.char_indices() {
                let at = p.range.start + offset;
                let mut vis = AttrMap::new();
                if p.block != Block::Code {
                    for m in edit.marks().iter().filter(|m| m.start <= at && at < m.end) {
                        if let Some((key, value)) = mark_attr(&m.mark) {
                            vis.insert(key.to_string(), value);
                        }
                    }
                }
                marks.push(vis);
            }
            (p.soft_break, Visible { block: p.block, text, marks })
        })
        .fold(Vec::new(), |mut out: Vec<Visible>, (soft, line)| {
            match out.last_mut() {
                Some(prev) if soft => {
                    prev.text.push('\n');
                    prev.text.push_str(&line.text);
                    prev.marks.push(AttrMap::new());
                    prev.marks.extend(line.marks);
                }
                _ => out.push(line),
            }
            out
        })
}

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Unchanged,
    Patched,
    Rebuilt,
}

/// Writes the editor's state of `segment` into the body, inside `txn`. Text the edit inserts
/// also takes `inserted` (the `suggestion` mark while Suggesting).
pub fn write_back(
    txn: &mut TransactionMut,
    fragment: &impl XmlFragment,
    segment: &Segment,
    edit: &TextEdit,
    inserted: &AttrMap,
) -> Outcome {
    let old: Vec<Visible> = segment.lines.iter().map(Line::visible).collect();
    let new = read_edit(edit);
    let prefix = old.iter().zip(&new).take_while(|(a, b)| a.same(b)).count();
    if old.len() == new.len() && prefix == old.len() {
        return Outcome::Unchanged;
    }
    let max_suffix = old.len().min(new.len()) - prefix;
    let suffix = old.iter().rev().zip(new.iter().rev()).take(max_suffix).take_while(|(a, b)| a.same(b)).count();

    let in_place = old.len() == new.len()
        && (prefix..old.len() - suffix).all(|i| {
            old[i].block == new[i].block
                && segment.lines[i].loc.is_some()
                && !old[i].text.contains('\n')
                && !new[i].text.contains('\n')
        });
    if in_place {
        for i in (prefix..old.len() - suffix).rev() {
            patch_line(txn, fragment, &segment.lines[i], &new[i], inserted);
        }
        return Outcome::Patched;
    }
    let mut target = segment.lines[..prefix].to_vec();
    target.extend(carry(&segment.lines[prefix..old.len() - suffix], &new[prefix..new.len() - suffix], inserted));
    target.extend(segment.lines[old.len() - suffix..].iter().cloned());
    rebuild(txn, fragment, segment, &target);
    Outcome::Rebuilt
}

/// Changes one line's kind (a heading level from the toolbar, say), keeping
/// its text and every attribute.
pub fn set_kind(
    txn: &mut TransactionMut,
    fragment: &impl XmlFragment,
    segment: &Segment,
    line: usize,
    kind: Kind,
) -> Outcome {
    let Some(current) = segment.lines.get(line) else { return Outcome::Unchanged };
    if current.kind == kind {
        return Outcome::Unchanged;
    }
    let mut target = segment.lines.clone();
    target[line].kind = kind;
    if kind.block() != current.kind.block() {
        target[line].node_attrs = keep_alignment(&current.node_attrs);
        target[line].top_attrs = AttrMap::new();
    }
    rebuild(txn, fragment, segment, &target);
    Outcome::Rebuilt
}

/// Formats each run the character ranges cover with `key` set to what `value` gives for
/// that run's current `key` (`Value::Null` removes it). Code lines take no marks, as in
/// ProseMirror.
fn format_runs(
    txn: &mut TransactionMut,
    fragment: &impl XmlFragment,
    segment: &Segment,
    ranges: &[(usize, Range<usize>)],
    key: &str,
    value: impl Fn(Option<&Value>) -> Value,
) -> Outcome {
    let mut outcome = Outcome::Unchanged;
    for (line, chars) in ranges {
        let Some(line) = segment.lines.get(*line).filter(|l| l.kind != Kind::Code) else { continue };
        let Some(loc) = &line.loc else { continue };
        let Some(text) =
            element_at(txn, fragment, &loc.path).and_then(|e| e.get(txn, 0)).and_then(XmlOut::into_xml_text)
        else {
            continue;
        };
        let line_chars: Vec<char> = line.text().chars().collect();
        let mut at = 0;
        for run in &line.runs {
            let n = run.text.chars().count();
            let (from, to) = (chars.start.max(at), chars.end.min(at + n).min(line_chars.len()));
            if from < to {
                let attrs = AttrMap::from([(key.to_string(), value(run.attrs.get(key)))]);
                let start = loc.offset + utf16_chars(&line_chars[..from]);
                text.format(txn, start, utf16_chars(&line_chars[from..to]), to_attrs(&attrs));
                outcome = Outcome::Patched;
            }
            at += n;
        }
    }
    outcome
}

/// Sets one attribute the editor does not draw (TipTap's `highlight`, say) on character
/// ranges of the segment's lines, or removes it when `value` is `None`, as a mark command
/// does.
pub fn format_hidden(
    txn: &mut TransactionMut,
    fragment: &impl XmlFragment,
    segment: &Segment,
    ranges: &[(usize, Range<usize>)],
    key: &str,
    value: Option<&Value>,
) -> Outcome {
    format_runs(txn, fragment, segment, ranges, key, |_| value.cloned().unwrap_or(Value::Null))
}

/// `setMark('textStyle', { [field]: value })`: one field of each run's `textStyle` mark,
/// the others (colour, font family, size) kept. A `null` value takes the field away
/// (`unsetColor`), and a mark left with no field goes too (`removeEmptyTextStyle`).
pub fn set_text_style(
    txn: &mut TransactionMut,
    fragment: &impl XmlFragment,
    segment: &Segment,
    ranges: &[(usize, Range<usize>)],
    field: &str,
    value: &Value,
) -> Outcome {
    format_runs(txn, fragment, segment, ranges, "textStyle", |current| {
        let mut style = current.and_then(Value::as_object).cloned().unwrap_or_default();
        if value.is_null() {
            style.remove(field);
        } else {
            style.insert(field.to_string(), value.clone());
        }
        if style.is_empty() { Value::Null } else { Value::Object(style) }
    })
}

/// Sets an attribute of the paragraph or heading holding each of `lines` (TipTap's
/// `textAlign`, say), or takes it away when `value` is `null`; code lines are skipped, as
/// TextAlign's `types` skip code blocks.
pub fn set_node_attr(
    txn: &mut TransactionMut,
    fragment: &impl XmlFragment,
    segment: &Segment,
    lines: &[usize],
    key: &str,
    value: &Value,
) -> Outcome {
    let mut target = segment.lines.clone();
    for &i in lines {
        if let Some(line) = target.get_mut(i).filter(|l| l.kind != Kind::Code) {
            if value.is_null() {
                line.node_attrs.remove(key);
            } else {
                line.node_attrs.insert(key.to_string(), value.clone());
            }
        }
    }
    if target == segment.lines {
        return Outcome::Unchanged;
    }
    rebuild(txn, fragment, segment, &target);
    Outcome::Rebuilt
}

/// Replaces the characters of each range with `map`'s of them, one character for one
/// (a change of case), every character keeping its marks. Inline atoms stay as they are.
/// A `map` that changes the count of a range's characters leaves that range alone.
pub fn map_chars(
    txn: &mut TransactionMut,
    fragment: &impl XmlFragment,
    segment: &Segment,
    ranges: &[(usize, Range<usize>)],
    map: impl Fn(&str) -> String,
) -> Outcome {
    let mut target = segment.lines.clone();
    for (line, chars) in ranges {
        let Some(line) = target.get_mut(*line) else { continue };
        let mut flat: Vec<(char, &AttrMap)> =
            line.runs.iter().flat_map(|r| r.text.chars().map(move |c| (c, &r.attrs))).collect();
        let end = chars.end.min(flat.len());
        if chars.start >= end {
            continue;
        }
        let picked: String = flat[chars.start..end].iter().map(|(c, _)| *c).collect();
        let mapped: Vec<char> = map(&picked).chars().collect();
        if mapped.len() != end - chars.start {
            continue;
        }
        for (slot, new) in flat[chars.start..end].iter_mut().zip(mapped) {
            if !slot.1.contains_key(ATOM) {
                slot.0 = new;
            }
        }
        let runs =
            merge_runs(flat.iter().map(|(c, attrs)| Run { text: c.to_string(), attrs: (*attrs).clone() }).collect());
        if runs != line.runs {
            line.runs = runs;
            line.loc = None;
        }
    }
    if target == segment.lines {
        return Outcome::Unchanged;
    }
    rebuild(txn, fragment, segment, &target);
    Outcome::Rebuilt
}

/// The attributes of the character before character `chars` of `line` (the one typing
/// there continues), of the first when `chars` is 0; none for an empty line.
pub fn attrs_before(segment: &Segment, line: usize, chars: usize) -> AttrMap {
    let at = chars.saturating_sub(1);
    let mut seen = 0;
    for run in segment.lines.get(line).map(|l| l.runs.as_slice()).unwrap_or_default() {
        let n = run.text.chars().count();
        if at < seen + n {
            return run.attrs.clone();
        }
        seen += n;
    }
    AttrMap::new()
}

/// Replaces characters `chars` of one line with an inline atom, followed by a space when
/// `space` (the mention picker's `deleteRange` then `insertContent` of the node and a
/// space; `insertInlineMath` adds none).
pub fn insert_atom(
    txn: &mut TransactionMut,
    fragment: &impl XmlFragment,
    segment: &Segment,
    line: usize,
    chars: Range<usize>,
    node: &Value,
    space: bool,
) -> Outcome {
    let mut target = segment.lines.clone();
    let (Some(shown), Some(l)) = (atom_text(node), target.get_mut(line).filter(|l| l.kind != Kind::Code)) else {
        return Outcome::Unchanged;
    };
    let mut flat: Vec<Run> = l
        .runs
        .iter()
        .flat_map(|r| r.text.chars().map(|c| Run { text: c.to_string(), attrs: r.attrs.clone() }))
        .collect();
    if chars.start > chars.end || chars.end > flat.len() {
        return Outcome::Unchanged;
    }
    let atom = AttrMap::from([(ATOM.to_string(), node.clone())]);
    let mut inserted = vec![Run { text: shown, attrs: atom }];
    if space {
        inserted.push(Run { text: " ".into(), attrs: AttrMap::new() });
    }
    flat.splice(chars, inserted);
    l.runs = merge_runs(flat);
    l.loc = None;
    rebuild(txn, fragment, segment, &target);
    Outcome::Rebuilt
}

/// Deletes every run carrying `key` (`rejectSuggestions`: the suggested text goes).
pub fn delete_marked(txn: &mut TransactionMut, fragment: &impl XmlFragment, segment: &Segment, key: &str) -> Outcome {
    let mut outcome = Outcome::Unchanged;
    for line in segment.lines.iter().rev() {
        let Some(loc) = &line.loc else { continue };
        let Some(text) =
            element_at(txn, fragment, &loc.path).and_then(|e| e.get(txn, 0)).and_then(XmlOut::into_xml_text)
        else {
            continue;
        };
        let mut spans = Vec::new();
        let mut at = loc.offset;
        for run in &line.runs {
            let len = utf16(&run.text);
            if run.attrs.contains_key(key) {
                spans.push((at, len));
            }
            at += len;
        }
        for (from, len) in spans.into_iter().rev() {
            text.remove_range(txn, from, len);
            outcome = Outcome::Patched;
        }
    }
    outcome
}

/// Every character of the segment, line by line, as `format_hidden` ranges.
pub fn whole(segment: &Segment) -> Vec<(usize, Range<usize>)> {
    segment.lines.iter().enumerate().map(|(i, l)| (i, 0..l.text().chars().count())).collect()
}

/// Whether every character in the ranges carries `key` set to `value` (TipTap's `isActive`).
pub fn has_hidden(segment: &Segment, ranges: &[(usize, Range<usize>)], key: &str, value: &Value) -> bool {
    let mut seen = false;
    for (line, chars) in ranges {
        let Some(line) = segment.lines.get(*line) else { continue };
        let attrs: Vec<&AttrMap> = line.runs.iter().flat_map(|r| r.text.chars().map(move |_| &r.attrs)).collect();
        for a in attrs.get(chars.clone()).unwrap_or(&[]) {
            seen = true;
            if a.get(key) != Some(value) {
                return false;
            }
        }
    }
    seen
}

fn same_line(a: &Line, b: &Line) -> bool {
    a.kind == b.kind && a.runs == b.runs && a.node_attrs == b.node_attrs && a.top_attrs == b.top_attrs
}

fn element_at(txn: &TransactionMut, fragment: &impl XmlFragment, path: &[u32]) -> Option<XmlElementRef> {
    let (first, rest) = path.split_first()?;
    let mut element = fragment.get(txn, *first)?.into_xml_element()?;
    for index in rest {
        element = element.get(txn, *index)?.into_xml_element()?;
    }
    Some(element)
}

fn to_attrs(map: &AttrMap) -> Attrs {
    map.iter().map(|(k, v)| (k.as_str().into(), json_to_any(v))).collect()
}

fn patch_line(txn: &mut TransactionMut, fragment: &impl XmlFragment, line: &Line, new: &Visible, suggested: &AttrMap) {
    let Some(loc) = &line.loc else { return };
    let Some(element) = element_at(txn, fragment, &loc.path) else { return };
    let old_chars: Vec<char> = line.text().chars().collect();
    let old_attrs: Vec<AttrMap> = line.runs.iter().flat_map(|r| r.text.chars().map(|_| r.attrs.clone())).collect();
    let new_chars: Vec<char> = new.text.chars().collect();
    let (a, b) = common_ends(&old_chars, &new_chars);
    let code = line.kind == Kind::Code;

    let text = match element.get(txn, 0).and_then(XmlOut::into_xml_text) {
        Some(text) => text,
        None if new_chars.is_empty() => return,
        None => match element.insert(txn, 0, XmlIn::from(XmlDeltaPrelim::default())).into_xml_text() {
            Some(text) => text,
            None => return,
        },
    };
    let start16 = loc.offset + utf16_chars(&old_chars[..a]);
    let removed = utf16_chars(&old_chars[a..old_chars.len() - b]);
    if removed > 0 {
        text.remove_range(txn, start16, removed);
    }
    let base = if a > 0 { old_attrs.get(a - 1) } else { old_attrs.get(a) };
    let base_hidden = base.map(hidden_attrs).unwrap_or_default();
    let inserted = &new_chars[a..new_chars.len() - b];
    let mut at = start16;
    for (range, vis) in runs_by(&new.marks[a..new_chars.len() - b]) {
        let chunk: String = inserted[range].iter().collect();
        let mut attrs = if code { AttrMap::new() } else { base_hidden.clone() };
        if !code {
            attrs.extend(suggested.clone());
        }
        attrs.extend(reuse_links(vis, base));
        text.insert_with_attributes(txn, at, &chunk, to_attrs(&attrs));
        at += utf16(&chunk);
    }

    if !code {
        let current: Vec<AttrMap> = read_runs(txn, &text)
            .into_iter()
            .flat_map(|r| r.text.chars().map(|_| visible_attrs(&r.attrs)).collect::<Vec<_>>())
            .collect();
        let line_start = utf16_chars(&new_chars[..0]) + loc.offset;
        let mut idx16 = line_start;
        let mut pending: Option<(u32, u32, AttrMap)> = None;
        let line_current = current.get(..new_chars.len()).unwrap_or(&[]);
        for (i, ch) in new_chars.iter().enumerate() {
            let len16 = ch.len_utf16() as u32;
            let want = &new.marks[i];
            let have = line_current.get(i).cloned().unwrap_or_default();
            let change = (!same_visible(want, &have)).then(|| {
                let mut change: AttrMap =
                    have.keys().filter(|k| !want.contains_key(*k)).map(|k| (k.clone(), Value::Null)).collect();
                change.extend(reuse_links(want.clone(), Some(&have)));
                change
            });
            match (change, &mut pending) {
                (Some(c), Some((_, len, p))) if *p == c => *len += len16,
                (change, pending_slot) => {
                    if let Some((from, len, attrs)) = pending_slot.take() {
                        text.format(txn, from, len, to_attrs(&attrs));
                    }
                    *pending_slot = change.map(|c| (idx16, len16, c));
                }
            }
            idx16 += len16;
        }
        if let Some((from, len, attrs)) = pending {
            text.format(txn, from, len, to_attrs(&attrs));
        }
        if new_chars.is_empty() && text.len(txn) == 0 {
            element.remove_range(txn, 0, 1);
        }
    }
}

/// Keep a link's stored attributes when its address is unchanged.
fn reuse_links(mut vis: AttrMap, base: Option<&AttrMap>) -> AttrMap {
    if let (Some(want), Some(base)) = (vis.get("link"), base.and_then(|b| b.get("link")))
        && href(want) == href(base)
    {
        vis.insert("link".into(), base.clone());
    }
    vis
}

fn utf16_chars(chars: &[char]) -> u32 {
    chars.iter().map(|c| c.len_utf16() as u32).sum()
}

fn common_ends<T: PartialEq>(old: &[T], new: &[T]) -> (usize, usize) {
    let a = old.iter().zip(new).take_while(|(x, y)| x == y).count();
    let max = old.len().min(new.len()) - a;
    let b = old.iter().rev().zip(new.iter().rev()).take(max).take_while(|(x, y)| x == y).count();
    (a, b)
}

fn runs_by(marks: &[AttrMap]) -> Vec<(Range<usize>, AttrMap)> {
    let mut out: Vec<(Range<usize>, AttrMap)> = Vec::new();
    for (i, m) in marks.iter().enumerate() {
        match out.last_mut() {
            Some((range, prev)) if prev == m => range.end = i + 1,
            _ => out.push((i..i + 1, m.clone())),
        }
    }
    out
}

fn rebuild(txn: &mut TransactionMut, fragment: &impl XmlFragment, segment: &Segment, target: &[Line]) {
    let old_len = segment.lines.len();
    let (t0, t1, lines_old) = if segment.nodes.is_empty() {
        (0, 0, 0..old_len)
    } else {
        let prefix = segment.lines.iter().zip(target).take_while(|(a, b)| same_line(a, b)).count();
        let max_suffix = old_len.min(target.len()) - prefix.min(old_len.min(target.len()));
        let suffix = segment
            .lines
            .iter()
            .rev()
            .zip(target.iter().rev())
            .take(max_suffix)
            .take_while(|(a, b)| same_line(a, b))
            .count();
        let first = prefix.min(old_len - 1);
        let last = (old_len - suffix).saturating_sub(1).max(first);
        let node_of =
            |line: usize| segment.nodes.iter().position(|r| r.contains(&line)).unwrap_or(segment.nodes.len() - 1);
        let mut t0 = node_of(first);
        let mut t1 = node_of(last);
        if t0 > 0 && segment.node_groups[t0 - 1].merges() {
            t0 -= 1;
        }
        if t1 + 1 < segment.nodes.len() && segment.node_groups[t1 + 1].merges() {
            t1 += 1;
        }
        (t0, t1 + 1, segment.nodes[t0].start..segment.nodes[t1].end)
    };
    let lines_new = lines_old.start..target.len() - (old_len - lines_old.end);
    let at = segment.start + t0 as u32;
    if t1 > t0 {
        fragment.remove_range(txn, at, (t1 - t0) as u32);
    }
    let built = build_nodes(&target[lines_new]);
    if segment.items {
        let ordered = segment.lines.first().is_some_and(|l| matches!(l.kind, Kind::Numbered(_)));
        return place_items(txn, fragment, at, built, ordered);
    }
    for (i, node) in built.iter().enumerate() {
        let element = fragment.insert(txn, at + i as u32, XmlElementPrelim::empty(node.tag.as_str()));
        fill(txn, &element, node);
    }
}

/// New lines with the hidden attributes of the old text they kept. A
/// paragraph whose first character came from a heading stays that heading,
/// as ProseMirror keeps both halves of a split heading.
fn carry(old: &[Line], new: &[Visible], inserted: &AttrMap) -> Vec<Line> {
    let mut src: Vec<(char, Option<usize>, AttrMap)> = Vec::new();
    for (i, line) in old.iter().enumerate() {
        if i > 0 {
            src.push(('\n', None, AttrMap::new()));
        }
        for run in &line.runs {
            src.extend(run.text.chars().map(|c| (c, Some(i), run.attrs.clone())));
        }
    }
    let target: Vec<char> =
        new.iter().enumerate().flat_map(|(i, v)| (i > 0).then_some('\n').into_iter().chain(v.text.chars())).collect();
    let src_chars: Vec<char> = src.iter().map(|s| s.0).collect();
    let (a, b) = common_ends(&src_chars, &target);
    let source_of = |pos: usize| -> Option<usize> {
        if pos < a {
            Some(pos)
        } else if pos >= target.len() - b && pos + src.len() >= target.len() {
            Some(pos + src.len() - target.len())
        } else {
            None
        }
    };
    let line_of_src = |pos: usize| -> Option<usize> {
        let line = src.iter().take(pos).filter(|(_, line, _)| line.is_none()).count();
        (!old.is_empty()).then(|| line.min(old.len() - 1))
    };

    let mut out = Vec::new();
    let mut pos = 0;
    for (j, vis) in new.iter().enumerate() {
        if j > 0 {
            pos += 1;
        }
        let chars: Vec<char> = vis.text.chars().collect();
        // Text typed into an empty line starts where the unchanged text ends: that line is
        // still the old one, its node and list attributes kept.
        let typed_into_empty = pos == a && src.get(pos).is_none_or(|s| s.0 == '\n');
        let source = if typed_into_empty { Some(pos) } else { source_of(pos) }.and_then(line_of_src).map(|i| &old[i]);
        let kind = match vis.block {
            Block::Paragraph => match source.map(|l| l.kind) {
                Some(Kind::Heading(level)) => Kind::Heading(level),
                _ => Kind::Paragraph,
            },
            Block::Bullet(l) => Kind::Bullet(l),
            Block::Numbered(l) => Kind::Numbered(l),
            Block::Quote => Kind::Quote,
            Block::Code => Kind::Code,
            Block::Heading(level) => Kind::Heading(level),
            // `to_edit` does not allow rules in the field, so none comes back.
            Block::Rule => Kind::Paragraph,
        };
        let mut runs: Vec<Run> = Vec::new();
        let mut last_hidden: Option<AttrMap> = None;
        for (k, ch) in chars.iter().enumerate() {
            let hidden = match source_of(pos + k).and_then(|p| src.get(p)) {
                Some((_, Some(_), attrs)) => hidden_attrs(attrs),
                _ => {
                    let mut hidden = last_hidden.clone().unwrap_or_else(|| {
                        (k..chars.len())
                            .find_map(|n| {
                                source_of(pos + n)
                                    .and_then(|p| src.get(p))
                                    .filter(|s| s.1.is_some())
                                    .map(|s| hidden_attrs(&s.2))
                            })
                            .unwrap_or_default()
                    });
                    for (key, value) in inserted {
                        if value.is_null() {
                            hidden.remove(key);
                        } else {
                            hidden.insert(key.clone(), value.clone());
                        }
                    }
                    hidden
                }
            };
            last_hidden = Some(hidden.clone());
            let mut attrs = if kind == Kind::Code { AttrMap::new() } else { hidden };
            let stored = source_of(pos + k).and_then(|p| src.get(p)).map(|s| &s.2);
            attrs.extend(reuse_links(vis.marks[k].clone(), stored));
            match runs.last_mut() {
                Some(run) if run.attrs == attrs => run.text.push(*ch),
                _ => runs.push(Run { text: ch.to_string(), attrs }),
            }
        }
        pos += chars.len();
        let (node_attrs, top_attrs) = match source {
            Some(src_line) if src_line.kind.block() == kind.block() => {
                (src_line.node_attrs.clone(), src_line.top_attrs.clone())
            }
            Some(src_line) => (keep_alignment(&src_line.node_attrs), AttrMap::new()),
            None => (AttrMap::new(), AttrMap::new()),
        };
        out.push(Line { kind, runs, node_attrs, top_attrs, loc: None });
    }
    out
}

fn keep_alignment(attrs: &AttrMap) -> AttrMap {
    attrs.iter().filter(|(k, _)| k.as_str() == "textAlign").map(|(k, v)| (k.clone(), v.clone())).collect()
}

#[derive(Clone)]
struct Node {
    tag: String,
    attrs: AttrMap,
    children: Vec<Child>,
}

#[derive(Clone)]
enum Child {
    Node(Node),
    Text(Vec<Run>),
    HardBreak,
    Atom(Value),
}

#[derive(Clone)]
enum Inline {
    Text(Run),
    Atom(Value),
}

/// Splits each stretch of runs carrying the same `ATOM` into that atom wherever its
/// `atom_text` survives whole, and plain text elsewhere: typing beside a mention
/// inherits its attribute, and an edit inside one leaves the text it shows.
fn inline_items(runs: Vec<Run>) -> Vec<Inline> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < runs.len() {
        let Some(node) = runs[i].attrs.get(ATOM).cloned() else {
            out.push(Inline::Text(runs[i].clone()));
            i += 1;
            continue;
        };
        let end = (i..runs.len()).find(|&n| runs[n].attrs.get(ATOM) != Some(&node)).unwrap_or(runs.len());
        let chars: Vec<(char, AttrMap)> = runs[i..end]
            .iter()
            .flat_map(|r| {
                let attrs = without(&r.attrs, ATOM);
                r.text.chars().map(move |c| (c, attrs.clone()))
            })
            .collect();
        let shown: Vec<char> = atom_text(&node).unwrap_or_default().chars().collect();
        let mut k = 0;
        while k < chars.len() {
            if !shown.is_empty() && chars[k..].iter().map(|c| c.0).take(shown.len()).eq(shown.iter().copied()) {
                out.push(Inline::Atom(node.clone()));
                k += shown.len();
            } else {
                out.push(Inline::Text(Run { text: chars[k].0.to_string(), attrs: chars[k].1.clone() }));
                k += 1;
            }
        }
        i = end;
    }
    out
}

/// A paragraph or heading: its text, with each `\n` a `hardBreak` node and each
/// intact atom its element.
fn text_node(tag: &str, attrs: AttrMap, runs: Vec<Run>) -> Node {
    let mut children = Vec::new();
    let mut pending: Vec<Run> = Vec::new();
    for item in inline_items(runs) {
        let run = match item {
            Inline::Text(run) => run,
            Inline::Atom(node) => {
                if !pending.is_empty() {
                    children.push(Child::Text(merge_runs(std::mem::take(&mut pending))));
                }
                children.push(Child::Atom(node));
                continue;
            }
        };
        let mut parts = run.text.split('\n').peekable();
        while let Some(part) = parts.next() {
            if !part.is_empty() {
                pending.push(Run { text: part.into(), attrs: run.attrs.clone() });
            }
            if parts.peek().is_some() {
                if !pending.is_empty() {
                    children.push(Child::Text(merge_runs(std::mem::take(&mut pending))));
                }
                children.push(Child::HardBreak);
            }
        }
    }
    if !pending.is_empty() {
        children.push(Child::Text(merge_runs(pending)));
    }
    Node { tag: tag.into(), attrs, children }
}

fn code_node(attrs: AttrMap, runs: Vec<Run>) -> Node {
    Node { tag: "codeBlock".into(), attrs, children: if runs.is_empty() { vec![] } else { vec![Child::Text(runs)] } }
}

fn build_nodes(lines: &[Line]) -> Vec<Node> {
    let mut nodes = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let line = &lines[i];
        match line.kind {
            Kind::Paragraph => {
                nodes.push(text_node("paragraph", without(&line.node_attrs, "level"), line.runs.clone()));
                i += 1;
            }
            Kind::Heading(level) => {
                let mut attrs = line.node_attrs.clone();
                attrs.insert("level".into(), json!(level));
                nodes.push(text_node("heading", attrs, line.runs.clone()));
                i += 1;
            }
            Kind::Quote => {
                let end = (i..lines.len()).find(|&n| lines[n].kind != Kind::Quote).unwrap_or(lines.len());
                let children = lines[i..end]
                    .iter()
                    .map(|l| Child::Node(text_node("paragraph", l.node_attrs.clone(), l.runs.clone())))
                    .collect();
                nodes.push(Node { tag: "blockquote".into(), attrs: line.top_attrs.clone(), children });
                i = end;
            }
            Kind::Code => {
                let end = (i..lines.len()).find(|&n| lines[n].kind != Kind::Code).unwrap_or(lines.len());
                let mut runs: Vec<Run> = Vec::new();
                for (n, l) in lines[i..end].iter().enumerate() {
                    if n > 0 {
                        runs.push(Run { text: "\n".into(), attrs: AttrMap::new() });
                    }
                    runs.extend(l.runs.iter().cloned());
                }
                let runs = merge_runs(runs);
                nodes.push(code_node(line.node_attrs.clone(), runs));
                i = end;
            }
            Kind::Bullet(_) | Kind::Numbered(_) => {
                let ordered = matches!(line.kind, Kind::Numbered(_));
                let end = (i + 1..lines.len())
                    .find(|&n| match lines[n].kind {
                        Kind::Bullet(0) => ordered,
                        Kind::Numbered(0) => !ordered,
                        Kind::Bullet(_) | Kind::Numbered(_) => false,
                        _ => true,
                    })
                    .unwrap_or(lines.len());
                let (list, _) = build_list(&lines[i..end], 0, 0);
                nodes.push(Node { attrs: line.top_attrs.clone(), ..list });
                i = end;
            }
        }
    }
    nodes
}

fn level_of(kind: Kind) -> u8 {
    match kind {
        Kind::Bullet(l) | Kind::Numbered(l) => l,
        _ => 0,
    }
}

/// One list from `lines[from..]` at `level`; returns it and where it ended.
fn build_list(lines: &[Line], from: usize, level: u8) -> (Node, usize) {
    let ordered = matches!(lines[from].kind, Kind::Numbered(_));
    let mut items = Vec::new();
    let mut i = from;
    while i < lines.len() {
        let line_level = level_of(lines[i].kind).min(level + 1);
        if line_level < level
            || (line_level == level && i > from && matches!(lines[i].kind, Kind::Numbered(_)) != ordered)
        {
            break;
        }
        if line_level > level {
            let (nested, next) = build_list(lines, i, level + 1);
            match items.last_mut() {
                Some(Node { children, .. }) => children.push(Child::Node(nested)),
                None => items.push(Node {
                    tag: "listItem".into(),
                    attrs: AttrMap::new(),
                    children: vec![Child::Node(text_node("paragraph", AttrMap::new(), vec![])), Child::Node(nested)],
                }),
            }
            i = next;
            continue;
        }
        let line = &lines[i];
        items.push(Node {
            tag: "listItem".into(),
            attrs: AttrMap::new(),
            children: vec![Child::Node(text_node("paragraph", line.node_attrs.clone(), line.runs.clone()))],
        });
        i += 1;
    }
    let tag = if ordered { "orderedList" } else { "bulletList" };
    (Node { tag: tag.into(), attrs: AttrMap::new(), children: items.into_iter().map(Child::Node).collect() }, i)
}

fn merge_runs(runs: Vec<Run>) -> Vec<Run> {
    let mut out: Vec<Run> = Vec::new();
    for run in runs {
        match out.last_mut() {
            Some(prev) if prev.attrs == run.attrs => prev.text.push_str(&run.text),
            _ => out.push(run),
        }
    }
    out
}

fn without(attrs: &AttrMap, key: &str) -> AttrMap {
    attrs.iter().filter(|(k, _)| k.as_str() != key).map(|(k, v)| (k.clone(), v.clone())).collect()
}

fn fill(txn: &mut TransactionMut, element: &XmlElementRef, node: &Node) {
    for (key, value) in &node.attrs {
        if !value.is_null() {
            element.insert_attribute(txn, key.as_str(), json_to_any(value));
        }
    }
    for (i, child) in node.children.iter().enumerate() {
        match child {
            Child::Node(n) => {
                let el = element.insert(txn, i as u32, XmlElementPrelim::empty(n.tag.as_str()));
                fill(txn, &el, n);
            }
            Child::HardBreak => {
                element.insert(txn, i as u32, XmlElementPrelim::empty("hardBreak"));
            }
            Child::Atom(node) => {
                let el =
                    element.insert(txn, i as u32, XmlElementPrelim::empty(node["type"].as_str().unwrap_or_default()));
                for (key, value) in node["attrs"].as_object().into_iter().flatten() {
                    if !value.is_null() {
                        el.insert_attribute(txn, key.as_str(), json_to_any(value));
                    }
                }
            }
            Child::Text(runs) => {
                let delta = runs
                    .iter()
                    .map(|r| {
                        Delta::Inserted(
                            In::Any(Any::from(r.text.clone())),
                            (!r.attrs.is_empty()).then(|| Box::new(to_attrs(&r.attrs))),
                        )
                    })
                    .collect();
                element.insert(txn, i as u32, XmlIn::from(XmlDeltaPrelim { attributes: Default::default(), delta }));
            }
        }
    }
}

/// Puts what an item run's lines became back into its list at `at`: items stay items;
/// anything else (an item turned into a paragraph, say) splits the list there, the items
/// after it going into a list of the same kind after it, as ProseMirror's lift leaves
/// them. A list of the run's own kind at either end of what was built merges into the
/// list half beside it.
fn place_items(txn: &mut TransactionMut, list: &impl XmlFragment, at: u32, built: Vec<Node>, ordered: bool) {
    let tag = if ordered { "orderedList" } else { "bulletList" };
    let mut built = std::collections::VecDeque::from(built);
    let take_items = |node: Option<Node>| node.filter(|n| n.tag == tag).map(|n| n.children);
    let mut leading = Vec::new();
    if let Some(items) = take_items(built.front().cloned()) {
        built.pop_front();
        leading = items;
    }
    let mut trailing = Vec::new();
    if let Some(items) = take_items(built.back().cloned()) {
        built.pop_back();
        trailing = items;
    }
    let insert = |txn: &mut TransactionMut,
                  into: &dyn Fn(&mut TransactionMut, u32, &str) -> XmlElementRef,
                  from: u32,
                  items: &[Child]| {
        for (k, child) in items.iter().enumerate() {
            if let Child::Node(node) = child {
                let element = into(txn, from + k as u32, node.tag.as_str());
                fill(txn, &element, node);
            }
        }
    };
    let into_list = |txn: &mut TransactionMut, i: u32, tag: &str| list.insert(txn, i, XmlElementPrelim::empty(tag));
    insert(txn, &into_list, at, &leading);
    if built.is_empty() {
        insert(txn, &into_list, at + leading.len() as u32, &trailing);
        return;
    }
    let branch: &yrs::branch::Branch = list.as_ref();
    let list_ref = XmlFragmentRef::from(yrs::branch::BranchPtr::from(branch));
    let Some(parent) = list_ref.parent() else { return };
    let holder = match parent {
        XmlOut::Element(e) => {
            XmlFragmentRef::from(yrs::branch::BranchPtr::from(AsRef::<yrs::branch::Branch>::as_ref(&e)))
        }
        XmlOut::Fragment(f) => f,
        XmlOut::Text(_) => return,
    };
    let Some(li) = holder.children(txn).position(|c| std::ptr::eq(AsRef::<yrs::branch::Branch>::as_ref(&c), branch))
    else {
        return;
    };
    let li = li as u32;
    let split = at + leading.len() as u32;
    let after: Vec<Value> = (split..list.len(txn))
        .filter_map(|i| list.get(txn, i).and_then(|c| c.into_xml_element()))
        .map(|e| element_to_json(txn, &e))
        .collect();
    if list.len(txn) > split {
        list.remove_range(txn, split, list.len(txn) - split);
    }
    let list_attrs = match holder.get(txn, li) {
        Some(XmlOut::Element(e)) => element_attrs(txn, &e),
        _ => serde_json::Map::new(),
    };
    let mut next = li + 1;
    for node in &built {
        let element = holder.insert(txn, next, XmlElementPrelim::empty(node.tag.as_str()));
        fill(txn, &element, node);
        next += 1;
    }
    if !trailing.is_empty() || !after.is_empty() {
        let rest = holder.insert(txn, next, XmlElementPrelim::empty(tag));
        for (key, value) in &list_attrs {
            rest.insert_attribute(txn, key.as_str(), json_to_any(value));
        }
        let into_rest = |txn: &mut TransactionMut, i: u32, tag: &str| rest.insert(txn, i, XmlElementPrelim::empty(tag));
        insert(txn, &into_rest, 0, &trailing);
        crate::doc::pm::insert_nodes(txn, &rest, trailing.len() as u32, &after, &crate::doc::pm::mark_type);
    }
    if list.len(txn) == 0 {
        holder.remove_range(txn, li, 1);
    }
}
