use rune::{Block, Mark, TextEdit};
use serde_json::{Value, json};
use yrs::Transact;

use super::QuillDoc;
use super::flow::{self, Kind, Outcome, Piece, Segment};
use super::{as_stored, html, mirror, pm};

fn text(s: &str, marks: Value) -> Value {
    json!({"type": "text", "text": s, "marks": marks})
}

fn plain(s: &str) -> Value {
    json!({"type": "text", "text": s})
}

fn para(content: Vec<Value>) -> Value {
    json!({"type": "paragraph", "content": content})
}

/// A body in the shape the web editor writes: every Quill node and mark kind
/// the native editor edits, and some it only shows. `web-body.bin` is this
/// body encoded by the web app's own Yjs (`native/qa/yjs-interop.mjs write`).
fn fixture() -> Value {
    serde_json::from_str(include_str!("fixtures/web-body.json")).unwrap_or(Value::Null)
}

/// Writes the fixture as y-prosemirror does, with `comment` keyed as a mark
/// that may overlap (`name--hash`).
fn seed(doc: &QuillDoc, body: &Value) {
    let mut txn = doc.doc().transact_mut();
    let nodes = body["content"].as_array().map(Vec::as_slice).unwrap_or_default();
    let key = |mark: &Value| match mark["type"].as_str() {
        Some("comment") => "comment--AbCd1234".to_string(),
        _ => pm::mark_type(mark),
    };
    pm::insert_nodes(&mut txn, doc.fragment(), 0, nodes, &key);
}

/// The fixture as the reader returns it: marks sorted by their stored key
/// and mark attrs omitted when empty.
fn normalize(v: Value) -> Value {
    normalize_in(v, false)
}

fn normalize_in(mut v: Value, mark: bool) -> Value {
    if let Some(obj) = v.as_object_mut() {
        if let Some(Value::Array(marks)) = obj.get_mut("marks") {
            for m in marks.iter_mut() {
                if m.get("attrs").is_some_and(|a| a.as_object().is_some_and(|o| o.is_empty())) {
                    m.as_object_mut().map(|o| o.remove("attrs"));
                }
            }
            marks.sort_by_key(|m| m["type"].as_str().unwrap_or_default().to_string());
        }
        if obj.get("marks").is_some_and(|m| m.as_array().is_some_and(Vec::is_empty)) {
            obj.remove("marks");
        }
        if !mark && let Some(Value::Object(attrs)) = obj.get_mut("attrs") {
            attrs.retain(|_, v| !v.is_null());
        }
        for (key, child) in obj.iter_mut() {
            *child = normalize_in(child.take(), key == "marks");
        }
    } else if let Some(items) = v.as_array_mut() {
        for item in items.iter_mut() {
            *item = normalize_in(item.take(), mark);
        }
    }
    v
}

#[test]
fn bytes_written_by_the_web_apps_yjs_read_back_and_take_edits() {
    let bytes = include_bytes!("fixtures/web-body.bin");
    let doc = QuillDoc::load(None, [bytes.as_slice()]).expect("real Yjs bytes load");
    assert_eq!(doc.to_prosemirror(), normalize(fixture()));

    let seg = &segments(&doc)[0];
    let mut edit = flow::to_edit(&seg.lines);
    let at = edit.text.find("tagged idea").unwrap_or_default();
    edit.set_caret(at);
    edit.insert("newly ");
    assert_eq!(apply(&doc, seg, &edit), Outcome::Patched);
    let update = doc.take_update().expect("an edit update");
    let reloaded = QuillDoc::load(None, [bytes.as_slice(), update.as_slice()]).expect("reload");
    assert_eq!(reloaded.to_prosemirror(), doc.to_prosemirror());
}

fn loaded() -> QuillDoc {
    let doc = QuillDoc::empty();
    seed(&doc, &fixture());
    doc.take_update();
    doc
}

fn segments(doc: &QuillDoc) -> Vec<Segment> {
    flow::project(&doc.doc().transact(), doc.fragment())
        .into_iter()
        .filter_map(|p| match p {
            Piece::Flow(s) => Some(s),
            Piece::ReadOnly { .. } => None,
        })
        .collect()
}

fn apply(doc: &QuillDoc, seg: &Segment, edit: &TextEdit) -> Outcome {
    let mut txn = doc.doc().transact_mut();
    flow::write_back(&mut txn, doc.fragment(), seg, edit, &flow::AttrMap::new())
}

fn content(doc: &QuillDoc) -> Vec<Value> {
    doc.to_prosemirror()["content"].as_array().cloned().unwrap_or_default()
}

#[test]
fn a_web_written_body_reads_back_exactly() {
    let doc = loaded();
    assert_eq!(doc.to_prosemirror(), normalize(fixture()));
}

#[test]
fn the_body_splits_into_editable_runs_and_read_only_nodes() {
    let doc = loaded();
    let pieces = flow::project(&doc.doc().transact(), doc.fragment());
    let shape: Vec<String> = pieces
        .iter()
        .map(|p| match p {
            Piece::Flow(s) => format!("flow:{}", s.lines.len()),
            Piece::ReadOnly { node, .. } => node["type"].as_str().unwrap_or_default().to_string(),
        })
        .collect();
    assert_eq!(shape, ["flow:10", "table", "image", "flow:1", "horizontalRule", "flow:1"]);
    let first = &segments(&doc)[0];
    let kinds: Vec<Kind> = first.lines.iter().map(|l| l.kind).collect();
    assert_eq!(
        kinds,
        [
            Kind::Heading(1),
            Kind::Paragraph,
            Kind::Bullet(0),
            Kind::Numbered(1),
            Kind::Bullet(0),
            Kind::Numbered(0),
            Kind::Quote,
            Kind::Code,
            Kind::Code,
            Kind::Code
        ]
    );
}

#[test]
fn an_untouched_editor_writes_nothing() {
    let doc = loaded();
    for seg in segments(&doc) {
        let edit = flow::to_edit(&seg.lines);
        assert_eq!(apply(&doc, &seg, &edit), Outcome::Unchanged);
    }
    assert!(doc.take_update().is_none());
}

#[test]
fn typing_inside_hidden_marks_keeps_them_and_extends_them() {
    let doc = loaded();
    let seg = &segments(&doc)[0];
    let mut edit = flow::to_edit(&seg.lines);
    let at = edit.text.find("tagged idea").unwrap_or_default() + "tagged".len();
    edit.set_caret(at);
    edit.insert(" big");
    assert_eq!(apply(&doc, seg, &edit), Outcome::Patched);

    let body = content(&doc);
    let runs = body[1]["content"].as_array().cloned().unwrap_or_default();
    let highlighted = runs.iter().find(|r| r["text"] == "tagged big idea").expect("the highlight run grew");
    assert_eq!(highlighted["marks"], json!([{"type": "highlight", "attrs": {"color": "#fde68a"}}]));
    assert!(runs.iter().any(|r| r["text"] == "a comment" && r["marks"][0]["type"] == "comment"));
    assert!(runs.iter().any(|r| r["text"] == "Georgia red" && r["marks"][0]["attrs"]["fontFamily"] == "Georgia"));
    assert!(doc.take_update().is_some(), "the edit is reported for persistence");
}

#[test]
fn bold_toggled_over_a_comment_adds_bold_and_keeps_the_comment() {
    let doc = loaded();
    let seg = &segments(&doc)[0];
    let mut edit = flow::to_edit(&seg.lines);
    let start = edit.text.find("a comment").unwrap_or_default();
    edit.set_selection(start, start + "a comment".len());
    edit.toggle_mark(Mark::Bold);
    assert_eq!(apply(&doc, seg, &edit), Outcome::Patched);

    let runs = content(&doc)[1]["content"].as_array().cloned().unwrap_or_default();
    let run = runs.iter().find(|r| r["text"] == "a comment").expect("run kept whole");
    let names: Vec<&str> = run["marks"].as_array().into_iter().flatten().filter_map(|m| m["type"].as_str()).collect();
    assert_eq!(names, ["bold", "comment"]);
}

#[test]
fn removing_a_link_unsets_it_and_leaves_neighbours_alone() {
    let doc = loaded();
    let seg = &segments(&doc)[0];
    let mut edit = flow::to_edit(&seg.lines);
    let start = edit.text.find("a link").unwrap_or_default();
    edit.set_selection(start, start + 6);
    edit.set_link(None);
    apply(&doc, seg, &edit);
    let runs = content(&doc)[1]["content"].as_array().cloned().unwrap_or_default();
    assert!(runs.iter().all(|r| r["marks"].as_array().is_none_or(|m| m.iter().all(|m| m["type"] != "link"))));
    assert!(runs.iter().any(|r| r["text"] == "bold" && r["marks"][0]["type"] == "bold"));
}

#[test]
fn return_inside_a_heading_makes_two_headings_and_keeps_alignment() {
    let doc = loaded();
    let seg = &segments(&doc)[0];
    let mut edit = flow::to_edit(&seg.lines);
    edit.set_caret("The Quiet".len());
    edit.insert("\n");
    assert_eq!(apply(&doc, seg, &edit), Outcome::Rebuilt);
    let body = content(&doc);
    assert_eq!(
        body[0],
        json!({"type": "heading", "attrs": {"level": 1, "textAlign": "center"}, "content": [plain("The Quiet")]})
    );
    assert_eq!(
        body[1],
        json!({"type": "heading", "attrs": {"level": 1, "textAlign": "center"}, "content": [plain(" Interface")]})
    );
    assert_eq!(body[2]["type"], "paragraph");
    assert_eq!(
        normalize(body[2].clone()),
        normalize(fixture()["content"][1].clone()),
        "the formatted paragraph is untouched"
    );
}

#[test]
fn turning_a_paragraph_into_a_bullet_joins_the_list_below() {
    let doc = loaded();
    let seg = &segments(&doc)[0];
    let mut edit = flow::to_edit(&seg.lines);
    edit.set_caret(edit.text.find("Plain").unwrap_or_default());
    edit.set_block(Block::Bullet(0));
    assert_eq!(apply(&doc, seg, &edit), Outcome::Rebuilt);

    let body = content(&doc);
    assert_eq!(body[1]["type"], "bulletList");
    let items = body[1]["content"].as_array().cloned().unwrap_or_default();
    assert_eq!(items.len(), 3, "the paragraph became the list's first item");
    let first_runs = &items[0]["content"][0]["content"];
    assert!(
        first_runs
            .as_array()
            .into_iter()
            .flatten()
            .any(|r| r["text"] == "a comment" && r["marks"][0]["type"] == "comment")
    );
    assert_eq!(items[1]["content"][1]["type"], "orderedList", "the nested list is kept");
}

#[test]
fn deleting_across_lines_merges_them_with_their_marks() {
    let doc = loaded();
    let seg = &segments(&doc)[0];
    let mut edit = flow::to_edit(&seg.lines);
    let quote = edit.text.find("Quoted").unwrap_or_default();
    edit.set_selection(quote - 1, quote);
    edit.insert("");
    apply(&doc, seg, &edit);
    let body = content(&doc);
    let ordered = body.iter().find(|n| n["type"] == "orderedList").expect("list kept");
    assert_eq!(ordered["attrs"]["start"], 3, "list attributes survive a rebuild");
    let item = &ordered["content"][0]["content"][0]["content"];
    assert_eq!(item, &json!([plain("Third"), text("Quoted", json!([{"type": "italic"}]))]));
}

#[test]
fn read_only_nodes_never_change_when_text_around_them_does() {
    let doc = loaded();
    let before: Vec<Value> = content(&doc)
        .into_iter()
        .filter(|n| ["table", "image", "horizontalRule"].contains(&n["type"].as_str().unwrap_or_default()))
        .collect();
    let segs = segments(&doc);
    let last = segs.last().expect("closing segment");
    let mut edit = flow::to_edit(&last.lines);
    edit.set_caret(edit.text.len());
    edit.insert("\nA new final paragraph.");
    apply(&doc, last, &edit);
    let after: Vec<Value> = content(&doc)
        .into_iter()
        .filter(|n| ["table", "image", "horizontalRule"].contains(&n["type"].as_str().unwrap_or_default()))
        .collect();
    assert_eq!(before, after);
    let body = content(&doc);
    assert_eq!(body[body.len() - 4]["content"][1]["type"], "inlineMath", "the inline-atom paragraph is untouched");
    assert_eq!(body.last().cloned(), Some(para(vec![plain("A new final paragraph.")])));
}

#[test]
fn return_at_the_end_of_a_line_adds_an_empty_paragraph_after_it() {
    let doc = loaded();
    let seg = &segments(&doc)[0];
    let mut edit = flow::to_edit(&seg.lines);
    edit.set_caret("The Quiet Interface".len());
    edit.insert("\n");
    assert_eq!(apply(&doc, seg, &edit), Outcome::Rebuilt);
    let body = content(&doc);
    assert_eq!(body[0]["type"], "heading");
    assert_eq!(body[1], json!({"type": "paragraph"}), "a new line after a heading is a paragraph");
    assert_eq!(normalize(body[2].clone()), normalize(fixture()["content"][1].clone()));
}

#[test]
fn hard_breaks_are_editable_and_stay_hard_breaks() {
    let doc = QuillDoc::empty();
    doc.insert_body(&json!({"type": "doc", "content": [
        {"type": "heading", "attrs": {"level": 2}, "content": [plain("New section")]},
        {"type": "paragraph", "content": [{"type": "hardBreak"}]},
        {"type": "paragraph", "content": [plain("Line"), {"type": "hardBreak"}, text("break", json!([{"type": "bold"}]))]}
    ]}));
    let segs = segments(&doc);
    assert_eq!(segs.len(), 1, "a paragraph with hard breaks is editable");
    let seg = &segs[0];
    let mut edit = flow::to_edit(&seg.lines);
    assert_eq!(flow::read_edit(&edit), seg.lines.iter().map(|l| l.visible()).collect::<Vec<_>>());
    assert_eq!(apply(&doc, seg, &edit), Outcome::Unchanged);

    let at = edit.text.find("Line").unwrap_or_default() + "Line".len();
    edit.set_caret(at);
    edit.insert(" one");
    assert_eq!(apply(&doc, seg, &edit), Outcome::Rebuilt);
    let body = content(&doc);
    assert_eq!(body[1], json!({"type": "paragraph", "content": [{"type": "hardBreak"}]}));
    assert_eq!(
        body[2],
        json!({"type": "paragraph", "content": [plain("Line one"), {"type": "hardBreak"}, text("break", json!([{"type": "bold"}]))]})
    );
}

#[test]
fn an_empty_body_takes_its_first_paragraph() {
    let doc = QuillDoc::empty();
    let seg = &segments(&doc)[0];
    let mut edit = flow::to_edit(&seg.lines);
    edit.insert("Hello");
    assert_eq!(apply(&doc, seg, &edit), Outcome::Rebuilt);
    assert_eq!(doc.to_prosemirror(), json!({"type": "doc", "content": [para(vec![plain("Hello")])]}));
}

#[test]
fn code_lines_patch_inside_one_code_block() {
    let doc = loaded();
    let seg = &segments(&doc)[0];
    let mut edit = flow::to_edit(&seg.lines);
    let at = edit.text.find("quill()").unwrap_or_default() + "quill".len();
    edit.set_caret(at);
    edit.insert("_native");
    assert_eq!(apply(&doc, seg, &edit), Outcome::Patched);
    let code = content(&doc).into_iter().find(|n| n["type"] == "codeBlock").expect("code block");
    assert_eq!(
        code,
        json!({"type": "codeBlock", "attrs": {"language": "rust"}, "content": [plain("fn main() {\n    quill_native();\n}")]})
    );
}

#[test]
fn edits_survive_the_update_log_and_a_reload() {
    let doc = loaded();
    let (snapshot, _) = doc.snapshot();
    let seg = &segments(&doc)[0];
    let mut edit = flow::to_edit(&seg.lines);
    edit.set_caret(0);
    edit.insert("Native: ");
    apply(&doc, seg, &edit);
    let update = doc.take_update().expect("an update");

    let reloaded = QuillDoc::load(Some(&snapshot), [update.as_slice()]).expect("reload");
    assert_eq!(reloaded.to_prosemirror(), doc.to_prosemirror());
    assert_eq!(content(&reloaded)[0]["content"][0]["text"], "Native: The Quiet Interface");
}

#[test]
fn a_colour_sets_textstyle_color_and_keeps_the_font_family() {
    let doc = loaded();
    let seg = &segments(&doc)[0];
    let line = seg.lines.iter().position(|l| l.text().contains("Georgia red")).expect("the styled line");
    let text = seg.lines[line].text();
    let at = text[..text.find("Georgia red").unwrap_or_default()].chars().count();
    let range = (line, at - 2..at + "Georgia red".chars().count());
    let outcome = {
        let mut txn = doc.doc().transact_mut();
        flow::set_text_style(&mut txn, doc.fragment(), seg, &[range], "color", &json!("#123456"))
    };
    assert_eq!(outcome, Outcome::Patched);

    let runs = content(&doc)[1]["content"].as_array().cloned().unwrap_or_default();
    let styled = runs.iter().find(|r| r["text"] == "Georgia red").expect("the styled run");
    assert_eq!(styled["marks"], json!([{"type": "textStyle", "attrs": {"color": "#123456", "fontFamily": "Georgia"}}]));
    let before = runs.iter().position(|r| r["text"] == "Georgia red").and_then(|i| i.checked_sub(1)).map(|i| &runs[i]);
    let before = before.expect("text before the styled run");
    assert!(before["text"].as_str().is_some_and(|t| t.chars().count() == 2), "only two characters before: {before}");
    assert_eq!(before["marks"], json!([{"type": "textStyle", "attrs": {"color": "#123456"}}]));
}

fn atom_line(doc: &QuillDoc) -> (Segment, usize) {
    segments(doc)
        .into_iter()
        .find_map(|seg| {
            let i = seg.lines.iter().position(|l| l.text() == "Energy is E = mc^2 per @Intro")?;
            Some((seg, i))
        })
        .expect("the mention and math paragraph is editable")
}

fn atom_paragraph(doc: &QuillDoc) -> Value {
    content(doc).into_iter().find(|n| n.to_string().contains("Energy is")).expect("paragraph")
}

#[test]
fn typing_beside_mentions_and_math_keeps_them_as_nodes() {
    let doc = loaded();
    let (seg, line) = atom_line(&doc);
    let mut edit = flow::to_edit(&seg.lines);
    let end = edit.paragraphs()[line].range.end;
    edit.set_caret(end);
    edit.insert(" today");
    assert_eq!(apply(&doc, &seg, &edit), Outcome::Rebuilt);
    assert_eq!(
        atom_paragraph(&doc)["content"],
        json!([
            plain("Energy is "),
            {"type": "inlineMath", "attrs": {"latex": "E = mc^2"}},
            plain(" per "),
            {"type": "mention", "attrs": {"id": "s-intro", "label": "Intro"}},
            plain(" today")
        ]),
        "text typed straight after a mention is text, not part of it"
    );
}

#[test]
fn deleting_into_a_mention_takes_it_whole() {
    let doc = loaded();
    let (seg, line) = atom_line(&doc);
    let mut edit = flow::to_edit(&seg.lines);
    let end = edit.paragraphs()[line].range.end;
    edit.set_selection(end - 1, end);
    edit.insert("");
    apply(&doc, &seg, &edit);
    let para = atom_paragraph(&doc);
    assert_eq!(para["content"][2], plain(" per "), "the mention is a pill, so the edit takes it all: {para}");
    assert_eq!(para["content"].as_array().map(Vec::len), Some(3), "{para}");
    assert_eq!(para["content"][1]["type"], "inlineMath", "the untouched atom stays a node");
}

#[test]
fn backspace_and_delete_take_a_mention_or_formula_whole() {
    let doc = loaded();
    let (seg, line) = atom_line(&doc);
    let mut edit = flow::to_edit(&seg.lines);
    let start = edit.paragraphs()[line].range.start;
    let end = edit.paragraphs()[line].range.end;
    assert_eq!(flow::atom_beside(&seg.lines, end - 1, true), None, "inside an atom is not beside it");
    let mention = flow::atom_beside(&seg.lines, end, true).expect("the mention ends the line");
    assert_eq!(&edit.text[mention.clone()], "@Intro");
    let math = flow::atom_beside(&seg.lines, start + "Energy is ".len(), false).expect("the formula follows");
    assert_eq!(&edit.text[math.clone()], "E = mc^2");
    edit.set_selection(mention.start, mention.end);
    edit.insert("");
    apply(&doc, &seg, &edit);
    assert_eq!(
        atom_paragraph(&doc)["content"],
        json!([plain("Energy is "), {"type": "inlineMath", "attrs": {"latex": "E = mc^2"}}, plain(" per ")]),
        "the mention goes as a node and leaves no text behind"
    );
}

#[test]
fn the_mention_picker_replaces_the_query_with_a_mention_node() {
    let doc = loaded();
    let (seg, line) = atom_line(&doc);
    let node = json!({"type": "mention", "attrs": {"id": "doc-2", "label": "Field Notes", "kind": "file"}});
    let start = "Energy is E = mc^2 per ".chars().count();
    let outcome = {
        let mut txn = doc.doc().transact_mut();
        flow::insert_atom(&mut txn, doc.fragment(), &seg, line, start..start + "@Intro".chars().count(), &node, true)
    };
    assert_eq!(outcome, Outcome::Rebuilt);
    let para = atom_paragraph(&doc);
    assert_eq!(para["content"][3], node, "{para}");
    assert_eq!(para["content"][4], plain(" "));
    let (seg, line) = segments(&doc)
        .into_iter()
        .find_map(|seg| {
            let i = seg.lines.iter().position(|l| l.text().ends_with("@Field Notes "))?;
            Some((seg, i))
        })
        .expect("read back as an editable line");
    assert_eq!(seg.lines[line].visible().text, "Energy is E = mc^2 per @Field Notes ");
}

/// A table cell, by row and column, of the fixture's table.
fn cell(doc: &QuillDoc, row: u32, col: u32) -> yrs::XmlElementRef {
    use yrs::XmlFragment;
    let txn = doc.doc().transact();
    let table = (0..doc.fragment().len(&txn))
        .filter_map(|i| doc.fragment().get(&txn, i))
        .find_map(|n| n.into_xml_element().filter(|e| e.tag().as_ref() == "table"))
        .expect("table");
    let row = table.get(&txn, row).and_then(|n| n.into_xml_element()).expect("row");
    row.get(&txn, col).and_then(|n| n.into_xml_element()).expect("cell")
}

#[test]
fn a_table_cell_is_edited_as_its_own_run_and_the_rest_of_the_table_is_untouched() {
    let doc = loaded();
    let before = content(&doc).into_iter().find(|n| n["type"] == "table").expect("table");
    let target = cell(&doc, 0, 1);
    let pieces = flow::project(&doc.doc().transact(), &target);
    let [Piece::Flow(seg)] = pieces.as_slice() else { panic!("a cell of paragraphs is one run: {pieces:?}") };
    assert_eq!(seg.lines[0].text(), "Year");
    let mut edit = flow::to_edit(&seg.lines);
    edit.set_caret(edit.text.len());
    edit.insert(" of record");
    {
        let mut txn = doc.doc().transact_mut();
        flow::write_back(&mut txn, &target, seg, &edit, &flow::AttrMap::new());
    }
    let after = content(&doc).into_iter().find(|n| n["type"] == "table").expect("table");
    let mut expected = before.clone();
    expected["content"][0]["content"][1]["content"][0]["content"][0]["text"] = Value::from("Year of record");
    assert_eq!(after, expected, "only that cell's text changed; header cell, spans and widths kept");
}

#[test]
fn numbered_lists_tell_the_field_where_they_start() {
    let p = |text: &str| json!({ "type": "paragraph", "content": [{ "type": "text", "text": text }] });
    let li = |inner: Value| json!({ "type": "listItem", "content": [inner] });
    let cell = json!({ "type": "tableCell", "attrs": { "colspan": 1, "rowspan": 1, "colwidth": null }, "content": [{ "type": "paragraph" }] });
    let table = json!({ "type": "table", "content": [{ "type": "tableRow", "content": [cell] }] });
    let tabled = json!({ "type": "listItem", "content": [p("two"), table] });
    let body = json!({ "type": "doc", "content": [
        { "type": "paragraph", "content": [{ "type": "text", "text": "Intro" }, { "type": "hardBreak" }, { "type": "text", "text": "more" }] },
        { "type": "orderedList", "attrs": { "start": 3 }, "content": [li(p("c")), li(p("d"))] },
        p("Between"),
        { "type": "orderedList", "attrs": { "start": 1 }, "content": [li(p("one")), tabled, li(p("three")), li(p("four"))] },
    ] });
    let doc = QuillDoc::empty();
    seed(&doc, &body);
    let starts: Vec<Vec<(u32, u32)>> = segments(&doc).iter().map(Segment::list_starts).collect();
    // The runs: Intro to Between (the list at 3 two lines in, after the hard break), item one,
    // item two's paragraph beside its table, items three and four (going on from 3), and the
    // trailing paragraph after the list.
    assert_eq!(starts, vec![vec![(2, 3)], vec![(0, 1)], vec![], vec![(0, 3)], vec![]]);
}

#[test]
fn text_typed_into_an_empty_list_item_keeps_the_lists_attributes() {
    let heading =
        json!({ "type": "heading", "attrs": { "level": 2 }, "content": [{ "type": "text", "text": "New section" }] });
    let item = json!({ "type": "listItem", "content": [{ "type": "paragraph" }] });
    let list = json!({ "type": "orderedList", "attrs": { "start": 5 }, "content": [item] });
    let body = json!({ "type": "doc", "content": [heading, { "type": "paragraph" }, list, { "type": "paragraph" }] });
    let doc = QuillDoc::empty();
    seed(&doc, &body);
    doc.take_update();
    let seg = segments(&doc).remove(0);
    let mut edit = flow::to_edit(&seg.lines);
    let at = "New section\n\n".len();
    edit.set_selection(at, at);
    edit.insert("fifth");
    // The field also holds a line the run does not yet (the trailing paragraph a change
    // adds after the list), so the whole run is rebuilt from its lines.
    let end = edit.text.len();
    edit.set_selection(end, end);
    edit.insert("\n");
    apply(&doc, &seg, &edit);
    let list = content(&doc)[2].clone();
    assert_eq!(list["content"][0]["content"][0]["content"][0]["text"], "fifth", "{list}");
    assert_eq!(list["attrs"]["start"], 5, "the list keeps its start: {list}");
}

#[test]
fn each_line_reports_its_paragraphs_alignment() {
    let body = json!({ "type": "doc", "content": [
        { "type": "paragraph", "attrs": { "textAlign": "center" }, "content": [{ "type": "text", "text": "One" }, { "type": "hardBreak" }, { "type": "text", "text": "two" }] },
        { "type": "paragraph", "content": [{ "type": "text", "text": "Plain" }] },
        { "type": "paragraph", "attrs": { "textAlign": "right" }, "content": [{ "type": "text", "text": "End" }] },
    ] });
    let doc = QuillDoc::empty();
    seed(&doc, &body);
    let aligns: Vec<Vec<Option<String>>> =
        segments(&doc).iter().map(|s| s.aligns().into_iter().map(|a| a.map(str::to_string)).collect()).collect();
    let c = Some("center".to_string());
    assert_eq!(aligns.first(), Some(&vec![c.clone(), c, None, Some("right".to_string())]), "{aligns:?}");
}

#[test]
fn each_line_takes_the_web_editors_space_above_it() {
    let p = |text: &str| json!({ "type": "paragraph", "content": [{ "type": "text", "text": text }] });
    let li = |content: Vec<Value>| json!({ "type": "listItem", "content": content });
    let nested = json!({ "type": "bulletList", "content": [li(vec![p("deep")])] });
    let body = json!({ "type": "doc", "content": [
        { "type": "paragraph", "content": [{ "type": "text", "text": "Intro" }, { "type": "hardBreak" }, { "type": "text", "text": "same" }] },
        { "type": "heading", "attrs": { "level": 2 }, "content": [{ "type": "text", "text": "Title" }] },
        p("Body"),
        { "type": "bulletList", "content": [li(vec![p("one"), nested]), li(vec![p("two")])] },
        { "type": "blockquote", "content": [p("q1"), p("q2")] },
        { "type": "codeBlock", "content": [{ "type": "text", "text": "a\nb" }] },
    ] });
    let doc = QuillDoc::empty();
    seed(&doc, &body);
    let seg = segments(&doc).remove(0);
    let spaces = crate::editor::line_spaces(&seg);
    let size = crate::ui::PROSE.size;
    let gap = 0.95 * size;
    let expected = vec![
        0.0,                // Intro: the run's first line
        0.0,                // same: after a hard break
        1.9 * 1.235 * size, // the h2's own margin, in its em
        gap,                // Body
        gap,                // one: the list's top
        0.0,                // deep: a nested list's first item
        0.3 * size,         // two: li + li
        gap,                // q1: the quote's top
        0.6 * size,         // q2: a quote's p + p
        0.95 * 0.85 * size, // a: the code block's top, in its 0.85 em
        0.0,                // b: within the code block
    ];
    assert_eq!(spaces.len(), expected.len(), "{spaces:?}");
    for (got, want) in spaces.iter().zip(&expected) {
        assert!((got - want).abs() < 1e-3, "{spaces:?} vs {expected:?}");
    }
}

#[test]
fn a_remote_update_merges_without_being_stored_again_or_undone() {
    let mine = QuillDoc::empty();
    mine.insert_body(&json!({"type": "doc", "content": [para(vec![plain("Mine")])]}));
    let first = mine.take_update().expect("my first edit");
    let theirs = QuillDoc::load(None, [first.as_slice()]).expect("their copy");
    theirs.insert_body(&json!({"type": "doc", "content": [para(vec![plain("Theirs")])]}));
    let remote = theirs.take_update().expect("their edit");

    mine.start_history();
    mine.insert_body(&json!({"type": "doc", "content": [para(vec![plain("Mine again")])]}));
    let _ = mine.take_update();
    mine.apply_remote(&remote).expect("applies");
    assert_eq!(mine.take_update(), None, "the remote change is not queued to be stored");
    let texts = |d: &QuillDoc| -> Vec<String> {
        d.to_prosemirror()["content"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| p["content"][0]["text"].as_str().unwrap_or("").to_string())
            .collect()
    };
    assert_eq!(texts(&mine).len(), 3);
    assert!(texts(&mine).contains(&"Theirs".to_string()));
    assert!(mine.undo(), "my own edit undoes");
    assert_eq!(texts(&mine), vec!["Mine".to_string(), "Theirs".to_string()], "undo leaves the remote change alone");
    assert!(mine.apply_remote(&[1, 2, 3]).is_err());
}

/// A body carrying every mark and block attribute the Word-style toolbar sets, in the shapes
/// TipTap's Color, multicolor Highlight, Superscript, Subscript, TextAlign and LineHeight use.
fn formatted() -> Value {
    json!({"type": "doc", "content": [
        {"type": "paragraph", "attrs": {"textAlign": "center", "lineHeight": "1.5"}, "content": [
            text("red", json!([{"type": "textStyle", "attrs": {"color": "#c00000"}}])),
            plain(" "),
            text("cyan", json!([{"type": "highlight", "attrs": {"color": "#00ffff"}}])),
            plain(" x"),
            text("up", json!([{"type": "superscript"}])),
            plain(" x"),
            text("down", json!([{"type": "subscript"}])),
            plain(" "),
            text("all", json!([
                {"type": "textStyle", "attrs": {"color": "#4472c4", "fontFamily": "Georgia", "fontSize": "14pt"}},
                {"type": "underline"},
                {"type": "highlight", "attrs": {"color": "#ffff00"}}
            ]))
        ]},
        {"type": "heading", "attrs": {"level": 2, "textAlign": "right"}, "content": [plain("Right")]},
        {"type": "paragraph", "attrs": {"textAlign": "justify"}, "content": [plain("Justified")]}
    ]})
}

/// What TipTap's own parser reads into a text style: blank font fields it sets nothing for.
fn without_blank_style(mut v: Value) -> Value {
    match &mut v {
        Value::Object(map) => {
            if map.get("type").is_some_and(|t| t == "textStyle")
                && let Some(Value::Object(attrs)) = map.get_mut("attrs")
            {
                attrs.retain(|_, a| a != "");
            }
            map.values_mut().for_each(|c| *c = without_blank_style(c.take()));
        }
        Value::Array(items) => items.iter_mut().for_each(|i| *i = without_blank_style(i.take())),
        _ => {}
    }
    v
}

#[test]
fn colour_highlight_scripts_and_alignment_survive_yjs_json_html_and_back() {
    let body = formatted();
    let doc = QuillDoc::empty();
    seed(&doc, &body);

    // Yjs to JSON: every mark and attribute is there, as TipTap names them.
    let stored = doc.to_prosemirror();
    assert_eq!(normalize(stored.clone()), normalize(body.clone()));

    // JSON to HTML: the standard TipTap shapes.
    let html_out = mirror::to_html(&stored);
    for shape in [
        r#"<p style="text-align: center; line-height: 1.5;">"#,
        r##"<span style="color: #c00000;">red</span>"##,
        r##"<mark data-color="#00ffff" style="background-color: #00ffff; color: inherit">cyan</mark>"##,
        "<sup>up</sup>",
        "<sub>down</sub>",
        r##"<span style="font-family: Georgia; font-size: 14pt; color: #4472c4;"><u><mark data-color="#ffff00" style="background-color: #ffff00; color: inherit">all</mark></u></span>"##,
        r#"<h2 style="text-align: right;">Right</h2>"#,
        r#"<p style="text-align: justify;">Justified</p>"#,
    ] {
        assert!(html_out.contains(shape), "{shape} in {html_out}");
    }

    // HTML back to JSON, and that into Yjs again, loses nothing.
    let back = html::to_prosemirror(&html_out).expect("the mirror's HTML seeds");
    assert_eq!(without_blank_style(as_stored(back.clone())), as_stored(body.clone()));
    let again = QuillDoc::empty();
    again.insert_body(&back);
    assert_eq!(without_blank_style(as_stored(again.to_prosemirror())), as_stored(body));
}

#[test]
fn a_colour_that_is_not_hex_is_refused_not_dropped() {
    assert_eq!(html::to_prosemirror(r#"<p><span style="color: red">x</span></p>"#), None);
    assert_eq!(html::to_prosemirror(r#"<p><mark data-color="red">x</mark></p>"#), None);
}

#[test]
fn an_unknown_mark_survives_an_edit_beside_it_and_the_mirror_keeps_its_text() {
    let body = json!({"type": "doc", "content": [para(vec![
        plain("before "),
        text("kept", json!([{"type": "wavy", "attrs": {"amplitude": 3}}, {"type": "superscript"}])),
    ])]});
    let doc = QuillDoc::empty();
    seed(&doc, &body);
    let seg = &segments(&doc)[0];
    let mut edit = flow::to_edit(&seg.lines);
    edit.set_caret(0);
    edit.insert("Hi ");
    apply(&doc, seg, &edit);
    let runs = content(&doc)[0]["content"].clone();
    assert_eq!(runs[0]["text"], "Hi before ");
    assert_eq!(
        runs[1],
        text("kept", json!([{"type": "superscript"}, {"type": "wavy", "attrs": {"amplitude": 3}}])),
        "the unknown mark keeps its attributes and its text"
    );
    assert!(mirror::to_html(&doc.to_prosemirror()).contains("<sup><span>kept</span></sup>"));
}

#[test]
fn unsetting_the_colour_takes_the_field_and_then_the_empty_mark_away() {
    let body = json!({"type": "doc", "content": [para(vec![
        text("red", json!([{"type": "textStyle", "attrs": {"color": "#c00000"}}])),
        text("big", json!([{"type": "textStyle", "attrs": {"color": "#c00000", "fontSize": "18pt"}}])),
    ])]});
    let doc = QuillDoc::empty();
    seed(&doc, &body);
    let seg = &segments(&doc)[0];
    let outcome = {
        let mut txn = doc.doc().transact_mut();
        flow::set_text_style(&mut txn, doc.fragment(), seg, &flow::whole(seg), "color", &Value::Null)
    };
    assert_eq!(outcome, Outcome::Patched);
    assert_eq!(
        content(&doc)[0]["content"],
        json!([plain("red"), text("big", json!([{"type": "textStyle", "attrs": {"fontSize": "18pt"}}]))])
    );
}

#[test]
fn changing_case_keeps_every_characters_marks_and_a_line_height_comes_and_goes() {
    let body = json!({"type": "doc", "content": [para(vec![
        plain("quiet "),
        text("loud", json!([{"type": "bold"}, {"type": "highlight", "attrs": {"color": "#ffff00"}}])),
    ])]});
    let doc = QuillDoc::empty();
    seed(&doc, &body);
    let seg = &segments(&doc)[0];
    let outcome = {
        let mut txn = doc.doc().transact_mut();
        flow::map_chars(&mut txn, doc.fragment(), seg, &flow::whole(seg), |t| t.to_uppercase())
    };
    assert_eq!(outcome, Outcome::Rebuilt);
    assert_eq!(
        content(&doc)[0]["content"],
        json!([
            plain("QUIET "),
            text("LOUD", json!([{"type": "bold"}, {"type": "highlight", "attrs": {"color": "#ffff00"}}]))
        ])
    );

    let seg = &segments(&doc)[0];
    {
        let mut txn = doc.doc().transact_mut();
        flow::set_node_attr(&mut txn, doc.fragment(), seg, &[0], "lineHeight", &json!("1.5"));
    }
    assert_eq!(content(&doc)[0]["attrs"], json!({"lineHeight": "1.5"}));
    let seg = &segments(&doc)[0];
    {
        let mut txn = doc.doc().transact_mut();
        flow::set_node_attr(&mut txn, doc.fragment(), seg, &[0], "lineHeight", &Value::Null);
    }
    assert!(content(&doc)[0].get("attrs").is_none(), "the default line height stores nothing");
}
