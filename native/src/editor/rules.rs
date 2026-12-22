//! TipTap's input rules, the Markdown-style shortcuts the web turns into formatting as
//! they are typed (held to `qa/input-rule-cases.mjs`): `#`, `##` and `###` then a space
//! make a heading, `-`, `*` or `+` a bulleted list, a number and a full stop a numbered
//! list starting there, `>` a quote and three backticks a code block, each in a plain
//! paragraph; `---` makes a horizontal rule; and text closed by `**` or `__`, `*` or `_`,
//! `~~`, a backtick or `==` becomes bold, italic, struck, code or highlighted, the
//! delimiters dropped and the text typed after it plain. Only typing takes them, as on
//! the web: the change must be one character put in before the caret (a keystroke or a
//! one-character input-method commit, which is how a real window delivers typing), so a
//! paste does not.

use rune::{Block, Mark, Tx};

use super::{Body, Editor, Mode, Spot, after_edit};
use crate::app::App;
use crate::doc::flow::{self, Kind};

enum Rule {
    Heading(u8),
    /// A list, quote or code block, and the attribute its rule gives the new node
    /// (`orderedList`'s `start`, `codeBlock`'s `language`).
    Wrap(Block, Option<(&'static str, serde_json::Value)>),
    Divider,
    Mark(Mark),
    Highlight,
}

/// The block a paragraph becomes when `typed` is all of it, typed from its start.
fn block_rule(typed: &str) -> Option<Rule> {
    let rule = match typed {
        "# " => Rule::Heading(1),
        "## " => Rule::Heading(2),
        "### " => Rule::Heading(3),
        "- " | "* " | "+ " => Rule::Wrap(Block::Bullet(0), None),
        "> " => Rule::Wrap(Block::Quote, None),
        "---" => Rule::Divider,
        _ if typed.starts_with("```")
            && typed.ends_with(' ')
            && typed[3..typed.len() - 1].chars().all(|c| c.is_ascii_lowercase()) =>
        {
            let language = &typed[3..typed.len() - 1];
            Rule::Wrap(Block::Code, Some(("language", (!language.is_empty()).then(|| language.to_string()).into())))
        }
        _ => {
            let number = typed.strip_suffix(". ")?;
            let start = number.parse::<u64>().ok().filter(|_| number.chars().all(|c| c.is_ascii_digit()))?;
            Rule::Wrap(Block::Numbered(0), Some(("start", start.into())))
        }
    };
    Some(rule)
}

/// The mark rule `typed` completes: where its opening delimiter starts and the text it
/// closes, both in bytes of `typed`. As TipTap's `markInputRule` patterns: the opening
/// delimiter starts the line or follows whitespace, the text holds none of the
/// delimiter's character and is not only whitespace.
fn mark_rule(typed: &str) -> Option<(Rule, usize, std::ops::Range<usize>)> {
    const DELIMITERS: [(&str, Option<Mark>); 7] = [
        ("**", Some(Mark::Bold)),
        ("__", Some(Mark::Bold)),
        ("~~", Some(Mark::Strike)),
        ("==", None),
        ("*", Some(Mark::Italic)),
        ("_", Some(Mark::Italic)),
        ("`", Some(Mark::Code)),
    ];
    for (delimiter, mark) in DELIMITERS {
        let Some(head) = typed.strip_suffix(delimiter) else { continue };
        let open = head.rfind(delimiter)?;
        let inner = &head[open + delimiter.len()..];
        let ch = delimiter.chars().next().unwrap_or_default();
        let opens = head[..open].chars().next_back().is_none_or(char::is_whitespace);
        let plain = !inner.is_empty() && !inner.contains(ch) && !inner.trim().is_empty();
        if opens && plain {
            let rule = mark.map_or(Rule::Highlight, Rule::Mark);
            return Some((rule, open, open + delimiter.len()..head.len()));
        }
        return None;
    }
    None
}

/// Runs the input rule the character just typed in the run at `spot` (a body run or a
/// table cell's) completes; `false` when the change was not one typed character or
/// completes none, for the edit to be written back as it is. In a cell `---` stays text,
/// as native places no block node inside one.
pub fn typed(app: &mut App, spot: Spot, tx: &mut Tx) -> bool {
    let Some(Editor { body: Body::Editable { pieces, .. }, mode, .. }) = app.editor.as_mut() else { return false };
    if *mode == Mode::Viewing {
        return false;
    }
    let Some((seg, edit, container)) = super::spot_run_mut(pieces, spot) else { return false };
    let (a, b) = edit.range();
    let before: String = seg.lines.iter().map(|l| l.text()).collect::<Vec<_>>().join("\n");
    let Some(width) = edit.text.len().checked_sub(before.len()).filter(|&w| w > 0 && a == b && a >= w) else {
        return false;
    };
    let at = a - width;
    let (text, old) = (edit.text.as_bytes(), before.as_bytes());
    if !edit.text.is_char_boundary(at)
        || edit.text[at..a].chars().count() != 1
        || text[..at] != old[..at]
        || text[a..] != old[at..]
    {
        return false;
    }
    let Some((line, span)) = flow::line_at(&seg.lines, at) else { return false };
    let span = span.start..span.end + width;
    let kind = seg.lines[line].kind;
    let typed = edit.text[span.start..a].to_string();
    let paragraph = kind == Kind::Paragraph && seg.lines[line].runs.iter().all(|r| !r.attrs.contains_key(flow::ATOM));
    let in_cell = matches!(spot, Spot::Cell(..));
    if paragraph && let Some(rule) = block_rule(&typed).filter(|r| !(in_cell && matches!(r, Rule::Divider))) {
        edit.set_selection(span.start, a);
        edit.insert("");
        let top = seg.top_of(line).map(|(node, _)| node);
        let near = |l: Option<&flow::Line>| l.map(|l| l.kind.block());
        let (before, after) = (near(line.checked_sub(1).and_then(|l| seg.lines.get(l))), near(seg.lines.get(line + 1)));
        match rule {
            Rule::Wrap(block, attr) => {
                edit.set_block(block);
                write(app, spot, tx);
                // A line that joins a list beside it keeps that list's attributes.
                let alone = before != Some(block) && after != Some(block);
                if let (Some((key, value)), Some(node), true) = (attr, top, alone) {
                    set_attr(app, &container, node, key, &value, tx);
                }
            }
            Rule::Heading(level) => {
                write(app, spot, tx);
                super::set_heading(app, tx, Some(level));
            }
            _ => {
                write(app, spot, tx);
                super::insert_rule(app, tx);
            }
        }
        return true;
    }
    if kind == Kind::Code {
        return false;
    }
    let Some((rule, open, inner)) = mark_rule(&typed) else { return false };
    let base = span.start;
    let width = inner.start - open;
    edit.set_selection(base + inner.end, a);
    edit.insert("");
    edit.set_selection(base + open, base + inner.start);
    edit.insert("");
    let (from, to) = (base + inner.start - width, base + inner.end - width);
    edit.set_selection(from, to);
    let mark = match rule {
        Rule::Mark(mark) => {
            edit.set_mark(mark.clone());
            Some(mark)
        }
        _ => None,
    };
    write(app, spot, tx);
    if mark.is_none() {
        super::format(app, tx, super::Op::PlainHighlight);
    }
    // As `markInputRule` removes the stored mark: what is typed next is plain.
    if let Some(ed) = app.editor.as_mut() {
        if mark.is_none() {
            ed.plain_next = Some((spot, to, "highlight"));
        }
        if let Body::Editable { pieces, .. } = &mut ed.body
            && let Some((_, edit, _)) = super::spot_run_mut(pieces, spot)
        {
            edit.set_caret(to);
            if let Some(mark) = mark {
                edit.toggle_mark(mark);
            }
        }
    }
    true
}

/// Writes the run at `spot` back into the document, as its field's change does.
fn write(app: &mut App, spot: Spot, tx: &mut Tx) {
    match spot {
        Spot::Flow(index) => after_edit(app, index, tx),
        Spot::Cell(i, r, c) => super::cell_after(app, i, r, c, tx),
    }
}

/// The attribute a rule gives the node it made.
fn set_attr(app: &mut App, parent: &[u32], node: u32, key: &str, value: &serde_json::Value, tx: &mut Tx) {
    use yrs::{Transact, Xml};
    let Some(ed @ Editor { body: Body::Editable { .. }, .. }) = app.editor.as_mut() else { return };
    let Body::Editable { ydoc, pieces } = &mut ed.body else { return };
    let mut path = parent.to_vec();
    path.push(node);
    {
        let mut txn = ydoc.doc().transact_mut();
        let Some(list) = ydoc.element(&txn, &path) else { return };
        list.insert_attribute(&mut txn, key, crate::doc::json::json_to_any(value));
    }
    // The runs keep each line's list attributes (a list's `start` sets the field's numbers):
    // read them again so the list shows its new number at once.
    let old = std::mem::take(pieces);
    *pieces = super::project(ydoc, old);
    ed.mark_dirty(tx);
}
