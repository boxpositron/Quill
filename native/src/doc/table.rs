//! The web's table commands on a table in the Yjs body: prosemirror-tables'
//! addRowAfter, addColumnAfter, deleteRow, deleteColumn and TipTap's
//! insertTable, as they change a table without merged cells. A table with a
//! span is left to the web; the commands are not offered on it.

use serde_json::{Value, json};
use yrs::{ReadTxn, TransactionMut, Xml, XmlElementRef, XmlFragment};

use super::pm;

const HEADER: &str = "tableHeader";
const CELL: &str = "tableCell";

/// Each cell's type by row and column, or `None` when a cell spans rows or
/// columns, rows differ in length or the table is empty.
pub fn grid<T: ReadTxn>(txn: &T, table: &XmlElementRef) -> Option<Vec<Vec<String>>> {
    let mut rows = Vec::new();
    for row in table.children(txn) {
        let row = row.into_xml_element()?;
        let mut cells = Vec::new();
        for cell in row.children(txn) {
            let cell = cell.into_xml_element()?;
            for key in ["colspan", "rowspan"] {
                if cell.get_attribute(txn, key).is_some_and(|v| v.to_string(txn) != "1") {
                    return None;
                }
            }
            cells.push(cell.tag().to_string());
        }
        rows.push(cells);
    }
    let width = rows.first()?.len();
    (width > 0 && rows.iter().all(|r| r.len() == width)).then_some(rows)
}

fn cell(kind: &str) -> Value {
    json!({"type": kind, "attrs": {"colspan": 1, "rowspan": 1}, "content": [{"type": "paragraph"}]})
}

/// TipTap's `insertTable({ rows, cols, withHeaderRow: true })`.
pub fn new_table(rows: usize, cols: usize) -> Value {
    let row = |kind: &str| json!({"type": "tableRow", "content": vec![cell(kind); cols]});
    let mut content = vec![row(HEADER)];
    content.extend(std::iter::repeat_n(row(CELL), rows.saturating_sub(1)));
    json!({"type": "table", "content": content})
}

/// A block node (a table, picture or rule) at body index `at`, encoded as the web encodes it.
pub fn insert_node(txn: &mut TransactionMut, fragment: &impl XmlFragment, at: u32, node: &Value) {
    pm::insert_nodes(txn, fragment, at, std::slice::from_ref(node), &pm::mark_type);
}

/// Where the reference cells for a new row or column are, relative to it, as
/// prosemirror-tables' `addRow`/`addColumn` choose them: the one before,
/// except that beside a header line the new line takes the other neighbour's
/// types, or plain cells at the table's edge.
fn reference(at: usize, len: usize, is_header: impl Fn(usize) -> bool) -> Option<usize> {
    let before = if at > 0 { at - 1 } else { at };
    if !is_header(before) {
        return Some(before);
    }
    (at != 0 && at != len).then_some(at)
}

/// A new row at index `at` (`addRowAfter` on row `r` is `at = r + 1`).
pub fn add_row(txn: &mut TransactionMut, table: &XmlElementRef, at: usize) -> bool {
    let Some(g) = grid(txn, table) else { return false };
    let refer = reference(at, g.len(), |r| g[r].iter().all(|k| k == HEADER));
    let cells: Vec<Value> = (0..g[0].len()).map(|c| cell(refer.map_or(CELL, |r| g[r][c].as_str()))).collect();
    pm::insert_nodes(txn, table, at as u32, &[json!({"type": "tableRow", "content": cells})], &pm::mark_type);
    true
}

/// A new column at index `at` in every row.
pub fn add_column(txn: &mut TransactionMut, table: &XmlElementRef, at: usize) -> bool {
    let Some(g) = grid(txn, table) else { return false };
    let refer = reference(at, g[0].len(), |c| g.iter().all(|row| row[c] == HEADER));
    let rows: Vec<XmlElementRef> = table.children(txn).filter_map(|r| r.into_xml_element()).collect();
    for (r, row) in rows.iter().enumerate() {
        let kind = refer.map_or(CELL, |c| g[r][c].as_str());
        pm::insert_nodes(txn, row, at as u32, &[cell(kind)], &pm::mark_type);
    }
    true
}

/// Removes row `at`; the last row is kept, as `deleteRow` refuses it.
pub fn delete_row(txn: &mut TransactionMut, table: &XmlElementRef, at: usize) -> bool {
    match grid(txn, table) {
        Some(g) if g.len() > 1 && at < g.len() => {
            table.remove_range(txn, at as u32, 1);
            true
        }
        _ => false,
    }
}

/// Removes column `at` from every row; the last column is kept.
pub fn delete_column(txn: &mut TransactionMut, table: &XmlElementRef, at: usize) -> bool {
    match grid(txn, table) {
        Some(g) if g[0].len() > 1 && at < g[0].len() => {
            let rows: Vec<XmlElementRef> = table.children(txn).filter_map(|r| r.into_xml_element()).collect();
            for row in rows {
                row.remove_range(txn, at as u32, 1);
            }
            true
        }
        _ => false,
    }
}

/// `TABLE_SIZE_MAX` in tableSize.js: the largest count the size pickers offer and reach.
pub const SIZE_MAX: usize = 12;

/// `resizeTable`: rows, then columns, removed or added one at a time at the
/// bottom and right edges until the table is `rows` × `cols` (each 1 to
/// `SIZE_MAX`). Returns the size reached, or `None` for a table with spans.
pub fn resize(txn: &mut TransactionMut, table: &XmlElementRef, rows: usize, cols: usize) -> Option<(usize, usize)> {
    let (rows, cols) = (rows.clamp(1, SIZE_MAX), cols.clamp(1, SIZE_MAX));
    loop {
        let g = grid(txn, table)?;
        let (h, w) = (g.len(), g[0].len());
        let changed = if h > rows {
            delete_row(txn, table, h - 1)
        } else if h < rows {
            add_row(txn, table, h)
        } else if w > cols {
            delete_column(txn, table, w - 1)
        } else if w < cols {
            add_column(txn, table, w)
        } else {
            false
        };
        if !changed {
            return Some((h, w));
        }
    }
}

/// The web's trailing-node rule: a body that ends in anything but a paragraph
/// gets an empty one, so there is always a line to type on after a table.
pub fn ensure_trailing_paragraph(txn: &mut TransactionMut, fragment: &impl XmlFragment) {
    let len = fragment.len(txn);
    let last_is_paragraph = len > 0
        && fragment
            .get(txn, len - 1)
            .and_then(|n| n.into_xml_element())
            .is_some_and(|e| e.tag().as_ref() == "paragraph");
    if !last_is_paragraph {
        pm::insert_nodes(txn, fragment, len, &[json!({"type": "paragraph"})], &pm::mark_type);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doc::as_stored;
    use yrs::{Doc, Transact};

    fn first_table(txn: &impl ReadTxn, fragment: &yrs::XmlFragmentRef) -> XmlElementRef {
        fragment
            .children(txn)
            .filter_map(|n| n.into_xml_element())
            .find(|e| e.tag().as_ref() == "table")
            .expect("table")
    }

    #[test]
    fn row_and_column_commands_change_the_table_as_tiptap_does() {
        let cases: Vec<Value> = serde_json::from_str(include_str!("table_cases.json")).expect("qa/table-cases.mjs");
        let mut ran = 0;
        for case in cases.iter().filter(|c| c["command"] != "insertTable") {
            let name = case["name"].as_str().unwrap_or_default();
            let doc = Doc::new();
            let fragment = doc.get_or_insert_xml_fragment("prosemirror");
            let (r, c) = (
                case["at"]["cell"][0].as_u64().unwrap_or(0) as usize,
                case["at"]["cell"][1].as_u64().unwrap_or(0) as usize,
            );
            let resized = std::cell::Cell::new(None);
            let ok = {
                let mut txn = doc.transact_mut();
                let nodes = case["body"]["content"].as_array().cloned().unwrap_or_default();
                pm::insert_nodes(&mut txn, &fragment, 0, &nodes, &pm::mark_type);
                let table = first_table(&txn, &fragment);
                let ok = match case["command"].as_str().unwrap_or_default() {
                    "addRowAfter" => add_row(&mut txn, &table, r + 1),
                    "addColumnAfter" => add_column(&mut txn, &table, c + 1),
                    "deleteRow" => delete_row(&mut txn, &table, r),
                    "deleteColumn" => delete_column(&mut txn, &table, c),
                    "resizeTable" => {
                        let want = |k: &str| case["args"][k].as_u64().unwrap_or(0) as usize;
                        resized.set(resize(&mut txn, &table, want("rows"), want("cols")));
                        true
                    }
                    "deleteTable" => {
                        let at = fragment
                            .children(&txn)
                            .position(|n| n.into_xml_element().is_some_and(|e| e.tag().as_ref() == "table"));
                        fragment.remove_range(&mut txn, at.unwrap_or(0) as u32, 1);
                        true
                    }
                    other => panic!("{name}: unknown command {other}"),
                };
                ensure_trailing_paragraph(&mut txn, &fragment);
                ok
            };
            match resized.get() {
                Some((rows, cols)) => {
                    assert_eq!(json!({"rows": rows, "cols": cols}), case["ok"], "{name}: the size reached")
                }
                None => assert_eq!(ok, case["ok"].as_bool().unwrap_or_default(), "{name}: refused or not as the web"),
            }
            let got = pm::fragment_to_json(&doc.transact(), &fragment);
            assert_eq!(as_stored(got), as_stored(case["after"].clone()), "{name}");
            ran += 1;
        }
        assert_eq!(ran, 20);
    }

    #[test]
    fn a_new_table_is_tiptaps_three_by_three_with_a_header_row() {
        let cases: Vec<Value> = serde_json::from_str(include_str!("table_cases.json")).expect("qa/table-cases.mjs");
        let inserted = cases.iter().find(|c| c["name"] == "insert_in_empty_paragraph").expect("case");
        assert_eq!(as_stored(new_table(3, 3)), as_stored(inserted["after"]["content"][1].clone()));
    }

    #[test]
    fn a_table_with_merged_cells_is_not_reshaped() {
        let doc = Doc::new();
        let fragment = doc.get_or_insert_xml_fragment("prosemirror");
        let mut txn = doc.transact_mut();
        let mut table = new_table(2, 2);
        table["content"][0]["content"][0]["attrs"]["colspan"] = json!(2);
        pm::insert_nodes(&mut txn, &fragment, 0, &[table], &pm::mark_type);
        let table = first_table(&txn, &fragment);
        assert!(grid(&txn, &table).is_none());
        assert!(!add_row(&mut txn, &table, 1) && !delete_column(&mut txn, &table, 0));
    }
}
