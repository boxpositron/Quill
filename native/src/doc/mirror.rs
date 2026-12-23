//! The HTML the web editor keeps as a document's `content` (TipTap's `getHTML`
//! over the extensions in `useCollaborativeDocument.js`), from the body's
//! ProseMirror JSON. The library's previews and search read this mirror, so it
//! carries tables, math and mentions as the web writes them. Only the
//! attributes those extensions define are written, as TipTap drops the rest.

use std::fmt::Write as _;

use serde_json::Value;

/// The schema's mark order, which is how nested marks are written outermost first.
const MARK_RANK: [&str; 12] = [
    "link",
    "textStyle",
    "bold",
    "code",
    "italic",
    "strike",
    "underline",
    "highlight",
    "superscript",
    "subscript",
    "comment",
    "suggestion",
];
const CELL_MIN_WIDTH: u64 = 25;

pub fn to_html(body: &Value) -> String {
    let mut out = String::new();
    for node in children(body) {
        block(node, &mut out);
    }
    out
}

fn children(node: &Value) -> &[Value] {
    node["content"].as_array().map(Vec::as_slice).unwrap_or_default()
}

fn attr<'a>(node: &'a Value, key: &str) -> Option<&'a Value> {
    node["attrs"].get(key).filter(|v| !v.is_null())
}

fn attr_text(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Array(items) => items.iter().map(attr_text).collect::<Vec<_>>().join(","),
        other => other.to_string(),
    }
}

fn escape_text(s: &str, out: &mut String) {
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '\u{a0}' => out.push_str("&nbsp;"),
            c => out.push(c),
        }
    }
}

fn escape_attr(s: &str, out: &mut String) {
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '"' => out.push_str("&quot;"),
            '\u{a0}' => out.push_str("&nbsp;"),
            c => out.push(c),
        }
    }
}

/// `<tag a="v" ...>`, skipping absent values, in the order given.
fn open(tag: &str, attrs: &[(&str, Option<String>)], out: &mut String) {
    out.push('<');
    out.push_str(tag);
    for (name, value) in attrs {
        if let Some(value) = value {
            let _ = write!(out, " {name}=\"");
            escape_attr(value, out);
            out.push('"');
        }
    }
    out.push('>');
}

/// `textAlign` and `lineHeight` as one style, as their global attributes render.
fn block_style(node: &Value) -> Option<String> {
    let mut style = Vec::new();
    if let Some(v) = attr(node, "textAlign") {
        style.push(format!("text-align: {};", attr_text(v)));
    }
    if let Some(v) = attr(node, "lineHeight") {
        style.push(format!("line-height: {};", attr_text(v)));
    }
    (!style.is_empty()).then(|| style.join(" "))
}

fn wrap(tag: &str, attrs: &[(&str, Option<String>)], node: &Value, out: &mut String, inner: fn(&Value, &mut String)) {
    open(tag, attrs, out);
    inner(node, out);
    let _ = write!(out, "</{tag}>");
}

fn blocks(node: &Value, out: &mut String) {
    for child in children(node) {
        block(child, out);
    }
}

fn block(node: &Value, out: &mut String) {
    let get = |key: &str| attr(node, key).map(attr_text);
    match node["type"].as_str().unwrap_or_default() {
        "paragraph" => wrap("p", &[("style", block_style(node))], node, out, inline),
        "heading" => {
            let level = attr(node, "level").and_then(Value::as_u64).unwrap_or(1).clamp(1, 6);
            wrap(&format!("h{level}"), &[("style", block_style(node))], node, out, inline);
        }
        "blockquote" => wrap("blockquote", &[], node, out, blocks),
        "bulletList" => wrap("ul", &[], node, out, blocks),
        "orderedList" => {
            let start = attr(node, "start").and_then(Value::as_i64).filter(|s| *s != 1).map(|s| s.to_string());
            wrap("ol", &[("start", start), ("type", get("type"))], node, out, blocks);
        }
        "listItem" => wrap("li", &[], node, out, blocks),
        "codeBlock" => {
            out.push_str("<pre>");
            open("code", &[("class", get("language").map(|l| format!("language-{l}")))], out);
            for child in children(node) {
                escape_text(child["text"].as_str().unwrap_or_default(), out);
            }
            out.push_str("</code></pre>");
        }
        "horizontalRule" => out.push_str("<hr>"),
        "image" => open(
            "img",
            &[
                ("src", get("src")),
                ("alt", get("alt")),
                ("title", get("title")),
                ("width", get("width")),
                ("height", get("height")),
            ],
            out,
        ),
        "blockMath" => {
            open("div", &[("data-latex", get("latex")), ("data-type", Some("block-math".into()))], out);
            out.push_str("</div>");
        }
        "table" => table(node, out),
        _ => blocks(node, out),
    }
}

/// `createColGroup`: the first row's columns, a fixed width where a cell has one and
/// the cell minimum otherwise; the table is that wide, or at least that wide.
fn table(node: &Value, out: &mut String) {
    let mut cols = Vec::new();
    let (mut total, mut fixed) = (0u64, true);
    for cell in children(children(node).first().unwrap_or(&Value::Null)) {
        let span = attr(cell, "colspan").and_then(Value::as_u64).unwrap_or(1);
        for j in 0..span {
            match attr(cell, "colwidth").and_then(|w| w.get(j as usize)).and_then(Value::as_u64).filter(|w| *w > 0) {
                Some(width) => {
                    total += width;
                    cols.push(format!("width: {width}px;"));
                }
                None => {
                    total += CELL_MIN_WIDTH;
                    fixed = false;
                    cols.push(format!("min-width: {CELL_MIN_WIDTH}px;"));
                }
            }
        }
    }
    let style = if fixed { format!("width: {total}px;") } else { format!("min-width: {total}px;") };
    open("table", &[("style", Some(style))], out);
    out.push_str("<colgroup>");
    for col in cols {
        open("col", &[("style", Some(col))], out);
    }
    out.push_str("</colgroup><tbody>");
    for row in children(node) {
        out.push_str("<tr>");
        for cell in children(row) {
            let tag = if cell["type"] == "tableHeader" { "th" } else { "td" };
            let get = |key: &str| attr(cell, key).map(attr_text);
            let span = |key: &str| Some(attr(cell, key).map_or_else(|| "1".to_string(), attr_text));
            let align = get("align").map(|a| format!("text-align: {a};"));
            wrap(
                tag,
                &[
                    ("colspan", span("colspan")),
                    ("rowspan", span("rowspan")),
                    ("colwidth", get("colwidth")),
                    ("style", align),
                ],
                cell,
                out,
                blocks,
            );
        }
        out.push_str("</tr>");
    }
    out.push_str("</tbody></table>");
}

fn rank(mark: &Value) -> usize {
    MARK_RANK.iter().position(|m| mark["type"] == *m).unwrap_or(MARK_RANK.len())
}

fn mark_open(mark: &Value, out: &mut String) {
    let get = |key: &str| attr(mark, key).map(attr_text);
    match mark["type"].as_str().unwrap_or_default() {
        "link" => open(
            "a",
            &[
                ("target", get("target").or(Some("_blank".into()))),
                ("rel", get("rel").or(Some("noopener noreferrer nofollow".into()))),
                ("class", get("class")),
                ("href", get("href")),
                ("title", get("title")),
            ],
            out,
        ),
        "textStyle" => {
            // TipTap's Color renders `color` with the other fields, between the size and the
            // mark's own letter spacing.
            let style: Vec<String> = [
                ("fontFamily", "font-family"),
                ("fontSize", "font-size"),
                ("color", "color"),
                ("letterSpacing", "letter-spacing"),
            ]
            .iter()
            .filter_map(|(key, css)| get(key).map(|v| format!("{css}: {v};")))
            .collect();
            open("span", &[("style", (!style.is_empty()).then(|| style.join(" ")))], out);
        }
        "bold" => out.push_str("<strong>"),
        "code" => out.push_str("<code>"),
        "italic" => out.push_str("<em>"),
        "strike" => out.push_str("<s>"),
        "underline" => out.push_str("<u>"),
        // Highlight with `multicolor`: the colour as `data-color` and as the background.
        "highlight" => match get("color") {
            Some(color) => open(
                "mark",
                &[
                    ("data-color", Some(color.clone())),
                    ("style", Some(format!("background-color: {color}; color: inherit"))),
                ],
                out,
            ),
            None => out.push_str("<mark>"),
        },
        "superscript" => out.push_str("<sup>"),
        "subscript" => out.push_str("<sub>"),
        "comment" => open("span", &[("data-comment-id", get("id")), ("class", Some("comment-mark".into()))], out),
        "suggestion" => {
            open("span", &[("data-suggestion", Some(String::new())), ("class", Some("suggestion-mark".into()))], out)
        }
        _ => out.push_str("<span>"),
    }
}

fn mark_close(mark: &Value, out: &mut String) {
    out.push_str(match mark["type"].as_str().unwrap_or_default() {
        "link" => "</a>",
        "bold" => "</strong>",
        "code" => "</code>",
        "italic" => "</em>",
        "strike" => "</s>",
        "underline" => "</u>",
        "highlight" => "</mark>",
        "superscript" => "</sup>",
        "subscript" => "</sub>",
        _ => "</span>",
    });
}

/// A mark's identity for keeping it open across neighbours: its type and the attributes
/// the schema knows.
fn same_mark(a: &Value, b: &Value) -> bool {
    a["type"] == b["type"] && a.get("attrs").filter(|v| !v.is_null()) == b.get("attrs").filter(|v| !v.is_null())
}

/// Inline content as ProseMirror's DOMSerializer writes it: marks shared with the
/// previous node stay open, the rest close and reopen in schema order.
fn inline(node: &Value, out: &mut String) {
    let mut active: Vec<Value> = Vec::new();
    for child in children(node) {
        let mut marks: Vec<Value> = child["marks"].as_array().cloned().unwrap_or_default();
        marks.sort_by_key(rank);
        let keep = active.iter().zip(&marks).take_while(|(a, b)| same_mark(a, b)).count();
        for mark in active.drain(keep..).rev() {
            mark_close(&mark, out);
        }
        for mark in &marks[keep..] {
            mark_open(mark, out);
            active.push(mark.clone());
        }
        let get = |key: &str| attr(child, key).map(attr_text);
        match child["type"].as_str().unwrap_or_default() {
            "text" => escape_text(child["text"].as_str().unwrap_or_default(), out),
            "hardBreak" => out.push_str("<br>"),
            "inlineMath" => {
                open("span", &[("data-latex", get("latex")), ("data-type", Some("inline-math".into()))], out);
                out.push_str("</span>");
            }
            "mention" => {
                let kind = if get("kind").as_deref() == Some("file") { "file" } else { "section" };
                let label = get("label").unwrap_or_default();
                open(
                    "span",
                    &[
                        ("class", Some(format!("writer-mention is-{kind}"))),
                        ("data-mention", Some(kind.into())),
                        ("data-id", get("id")),
                        ("data-label", Some(label.clone())),
                    ],
                    out,
                );
                escape_text(&format!("@{label}"), out);
                out.push_str("</span>");
            }
            _ => {}
        }
    }
    for mark in active.iter().rev() {
        mark_close(mark, out);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Written by `native/qa/mirror-cases.mjs` with TipTap's own `generateHTML` and the
    /// web editor's extensions.
    #[test]
    fn the_mirror_is_what_the_web_editor_writes_byte_for_byte() {
        let cases: Value = serde_json::from_str(include_str!("mirror_cases.json")).unwrap_or(Value::Null);
        let cases = cases.as_object().expect("cases");
        assert!(cases.len() > 10);
        for (name, case) in cases {
            assert_eq!(to_html(&case["body"]), case["html"].as_str().unwrap_or_default(), "{name}");
        }
    }

    #[test]
    fn marks_read_back_sorted_by_key_are_written_in_schema_order() {
        let body = serde_json::json!({"type": "doc", "content": [{"type": "paragraph", "content": [
            {"type": "text", "text": "x", "marks": [{"type": "bold"}, {"type": "comment", "attrs": {"id": "c"}}, {"type": "link", "attrs": {"href": "h"}}]}
        ]}]});
        assert_eq!(
            to_html(&body),
            r#"<p><a target="_blank" rel="noopener noreferrer nofollow" href="h"><strong><span data-comment-id="c" class="comment-mark">x</span></strong></a></p>"#
        );
    }
}
