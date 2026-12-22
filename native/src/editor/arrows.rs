//! The arrow keys carrying the caret past a run's edge, as ProseMirror's caret moves
//! through the whole document: into the next run, a table's first cell, or onto a
//! picture, rule or formula block, which takes focus as ProseMirror selects one; and
//! back the same way. A field moves the caret to its own end on Down from its last
//! line, so the next Down is the one that leaves it.

use super::*;

/// Every run and cell without the caret.
fn blur(pieces: &mut [PieceView]) {
    for piece in pieces.iter_mut() {
        match piece {
            PieceView::Flow { edit, .. } => edit.focused = false,
            PieceView::Table { rows, .. } => rows.iter_mut().flatten().for_each(|cell| cell.edit.focused = false),
            PieceView::ReadOnly(..) => {}
        }
    }
}

/// Moves the caret from piece `from` to the next piece that takes it (`forward`) or the
/// previous one: a run at its near end, a table's first or last cell, a picture, rule or
/// formula block focused whole. Blocks the editor only shows are passed over.
pub fn step(app: &mut App, from: usize, forward: bool, tx: &mut Tx) -> bool {
    let Some(ed) = app.editor.as_mut() else { return false };
    let Body::Editable { pieces, .. } = &mut ed.body else { return false };
    let order: Vec<usize> = if forward { (from + 1..pieces.len()).collect() } else { (0..from).rev().collect() };
    for j in order {
        let takes = match &pieces[j] {
            PieceView::Flow { .. } => true,
            PieceView::Table { rows, .. } => rows.iter().any(|r| !r.is_empty()),
            PieceView::ReadOnly(node, ..) => DELETABLE_BLOCKS.contains(&node["type"].as_str().unwrap_or_default()),
        };
        if !takes {
            continue;
        }
        blur(pieces);
        ed.doc_selection = None;
        match &mut pieces[j] {
            PieceView::Flow { edit, .. } => {
                let at = if forward { 0 } else { edit.text.len() };
                edit.set_caret(at);
                edit.focused = true;
            }
            PieceView::Table { rows, .. } => {
                let r = if forward { 0 } else { rows.len() - 1 };
                let c = if forward { 0 } else { rows[r].len().saturating_sub(1) };
                if let Some(cell) = rows.get_mut(r).and_then(|row| row.get_mut(c)) {
                    let at = if forward { 0 } else { cell.edit.text.len() };
                    cell.edit.set_caret(at);
                    cell.edit.focused = true;
                }
                ed.last_cell = Some((j, r, c));
            }
            PieceView::ReadOnly(..) => tx.focus(format!("ro-{j}"), true),
        }
        return true;
    }
    false
}

/// A bare arrow in run `index` with the caret at the run's edge leaves it.
pub(super) fn in_run(app: &mut App, index: usize, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let bare = !ev.mods.shift && !ev.mods.cmd && !ev.mods.ctrl && !ev.mods.alt;
    let Some(Editor { body: Body::Editable { pieces, .. }, .. }) = app.editor.as_ref() else { return false };
    let Some(PieceView::Flow { edit, .. }) = pieces.get(index) else { return false };
    let len = edit.text.len();
    match ev.key {
        Key::Down | Key::Right if bare && edit.range() == (len, len) => step(app, index, true, tx),
        Key::Up | Key::Left if bare && edit.range() == (0, 0) => step(app, index, false, tx),
        _ => false,
    }
}

/// A bare arrow in a table cell with the caret at the cell's edge: to the next or previous
/// cell (row by row), and out of the table past its last or first.
pub(super) fn in_cell(app: &mut App, (i, r, c): (usize, usize, usize), ev: &KeyEvent, tx: &mut Tx) -> bool {
    let bare = !ev.mods.shift && !ev.mods.cmd && !ev.mods.ctrl && !ev.mods.alt;
    let forward = match ev.key {
        Key::Down | Key::Right => true,
        Key::Up | Key::Left => false,
        _ => return false,
    };
    let Some(Editor { body: Body::Editable { pieces, .. }, .. }) = app.editor.as_mut() else { return false };
    let Some(PieceView::Table { rows, .. }) = pieces.get_mut(i) else { return false };
    let Some(cell) = rows.get(r).and_then(|row| row.get(c)) else { return false };
    let len = cell.edit.text.len();
    if !bare || cell.edit.range() != if forward { (len, len) } else { (0, 0) } {
        return false;
    }
    let cells: Vec<(usize, usize)> =
        rows.iter().enumerate().flat_map(|(r, row)| (0..row.len()).map(move |c| (r, c))).collect();
    let at = cells.iter().position(|&p| p == (r, c)).unwrap_or_default();
    let next = if forward { cells.get(at + 1) } else { at.checked_sub(1).and_then(|k| cells.get(k)) };
    let Some(&(nr, nc)) = next else { return step(app, i, forward, tx) };
    rows.iter_mut().flatten().for_each(|cell| cell.edit.focused = false);
    let cell = &mut rows[nr][nc];
    let caret = if forward { 0 } else { cell.edit.text.len() };
    cell.edit.set_caret(caret);
    cell.edit.focused = true;
    if let Some(ed) = app.editor.as_mut() {
        ed.last_cell = Some((i, nr, nc));
    }
    true
}
