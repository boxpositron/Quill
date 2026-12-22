//! ProseMirror JSON to Markdown, as the web's `tiptap.getMarkdown()` writes it
//! (@tiptap/markdown with Quill's extensions), for the Markdown export and the draft
//! the assistant reads. Held byte for byte to cases the web produced
//! (`qa/markdown-cases.mjs`).

use serde_json::Value;

fn children(node: &Value) -> &[Value] {
    node["content"].as_array().map(Vec::as_slice).unwrap_or_default()
}

/// The marks Markdown writes, outermost first as the schema ranks them, each with
/// its opening and closing delimiters and the HTML tag used when a delimiter would
/// run into the one just closed (`***` cannot both close and reopen emphasis).
fn delimiters(mark: &Value) -> Option<(String, String, &'static str)> {
    let simple = |d: &str, tag| Some((d.to_string(), d.to_string(), tag));
    match mark["type"].as_str()? {
        "link" => {
            let href = mark["attrs"]["href"].as_str().unwrap_or_default();
            let title = mark["attrs"]["title"].as_str().filter(|t| !t.is_empty());
            let close = match title {
                Some(title) => format!("]({href} \"{title}\")"),
                None => format!("]({href})"),
            };
            Some(("[".into(), close, "a"))
        }
        "bold" => simple("**", "strong"),
        "code" => simple("`", "code"),
        "italic" => simple("*", "em"),
        "strike" => simple("~~", "s"),
        "underline" => simple("++", "u"),
        "highlight" => simple("==", "mark"),
        _ => None,
    }
}

const RANK: [&str; 7] = ["link", "bold", "code", "italic", "strike", "underline", "highlight"];

fn marks_of(node: &Value) -> Vec<Value> {
    let mut marks: Vec<Value> =
        node["marks"].as_array().into_iter().flatten().filter(|m| delimiters(m).is_some()).cloned().collect();
    marks.sort_by_key(|m| RANK.iter().position(|r| m["type"] == *r));
    marks
}

fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '\\' | '*' | '_' | '`' | '[' | ']' | '~' => {
                out.push('\\');
                out.push(c);
            }
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            _ => out.push(c),
        }
    }
    out
}

/// An open mark: the mark, and how it closes (its delimiter, or its HTML tag when it
/// was reopened against a closing delimiter of the same character).
struct Open {
    mark: Value,
    close: String,
}

/// Inline content with its marks kept open across text that still carries them (the
/// ones already open stay outermost, new ones open inside), whitespace at a mark's
/// edges written outside its delimiters, and a mark that had to close only because an
/// outer one did reopened as HTML when its delimiter would touch the closer before it.
fn inline(nodes: &[Value]) -> String {
    let mut out = String::new();
    let mut open: Vec<Open> = Vec::new();
    let close_to = |out: &mut String, open: &mut Vec<Open>, keep: usize| -> Vec<Value> {
        let trailing = out.len() - out.trim_end_matches([' ', '\t']).len();
        let tail = out.split_off(out.len() - trailing);
        let mut closed = Vec::new();
        while open.len() > keep {
            let o = open.pop().unwrap_or_else(|| unreachable!());
            out.push_str(&o.close);
            closed.push(o.mark);
        }
        out.push_str(&tail);
        closed
    };
    for node in nodes {
        if node["type"] != "text" {
            close_to(&mut out, &mut open, 0);
            out.push_str(&atom(node));
            continue;
        }
        let text = node["text"].as_str().unwrap_or_default();
        let marks = if text.trim().is_empty() { Vec::new() } else { marks_of(node) };
        let keep = open.iter().take_while(|o| marks.contains(&o.mark)).count();
        let closed = close_to(&mut out, &mut open, keep);
        let body = text.trim_start_matches([' ', '\t']);
        let lead = &text[..text.len() - body.len()];
        out.push_str(lead);
        let new: Vec<&Value> = marks.iter().filter(|m| !open.iter().any(|o| &o.mark == *m)).collect();
        for mark in new {
            let Some((start, end, tag)) = delimiters(mark) else { continue };
            let touches = closed.contains(mark) && out.ends_with(start.chars().next().unwrap_or(' '));
            let (start, end) = if touches { (format!("<{tag}>"), format!("</{tag}>")) } else { (start, end) };
            out.push_str(&start);
            open.push(Open { mark: mark.clone(), close: end });
        }
        if marks.iter().any(|m| m["type"] == "code") {
            out.push_str(body);
        } else {
            out.push_str(&escape(body));
        }
    }
    close_to(&mut out, &mut open, 0);
    out
}

fn atom(node: &Value) -> String {
    let attrs = &node["attrs"];
    match node["type"].as_str().unwrap_or_default() {
        "hardBreak" => "  \n".into(),
        "inlineMath" => format!("${}$", attrs["latex"].as_str().unwrap_or_default()),
        "mention" => format!("@{}", attrs["label"].as_str().or(attrs["id"].as_str()).unwrap_or_default()),
        "image" => image(node),
        _ => inline(children(node)),
    }
}

fn image(node: &Value) -> String {
    let attrs = &node["attrs"];
    let (alt, src) = (attrs["alt"].as_str().unwrap_or_default(), attrs["src"].as_str().unwrap_or_default());
    match attrs["title"].as_str().filter(|t| !t.is_empty()) {
        Some(title) => format!("![{alt}]({src} \"{title}\")"),
        None => format!("![{alt}]({src})"),
    }
}

fn indent(text: &str, by: &str) -> String {
    text.split('\n')
        .map(|l| if l.is_empty() { String::new() } else { format!("{by}{l}") })
        .collect::<Vec<_>>()
        .join("\n")
}

/// An item's blocks: a paragraph after another block starts after a blank line, a
/// nested list, quote or code block on the next line.
fn item(node: &Value) -> String {
    let mut out = String::new();
    for (i, child) in children(node).iter().enumerate() {
        if i > 0 {
            out.push_str(if child["type"] == "paragraph" { "\n\n" } else { "\n" });
        }
        out.push_str(&block(child));
    }
    out
}

fn list(node: &Value, ordered: bool) -> String {
    let start = node["attrs"]["start"].as_u64().unwrap_or(1);
    children(node)
        .iter()
        .enumerate()
        .map(|(i, it)| {
            let marker = if ordered { format!("{}. ", start + i as u64) } else { "- ".to_string() };
            let body = item(it);
            let (first, rest) = body.split_once('\n').unwrap_or((&body, ""));
            if rest.is_empty() {
                format!("{marker}{first}")
            } else {
                format!("{marker}{first}\n{}", indent(rest, &" ".repeat(marker.len())))
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// GFM with every column padded to its widest cell (three at least), and a blank line
/// on either side inside the block's own gap, as the web writes it.
fn table(node: &Value) -> String {
    let rows: Vec<Vec<String>> = children(node)
        .iter()
        .map(|row| children(row).iter().map(|cell| blocks(children(cell)).replace('\n', " ")).collect())
        .collect();
    let columns = rows.iter().map(Vec::len).max().unwrap_or(0);
    if columns == 0 {
        return String::new();
    }
    let width = |c: usize| rows.iter().filter_map(|r| r.get(c)).map(|s| s.chars().count()).max().unwrap_or(0).max(3);
    let widths: Vec<usize> = (0..columns).map(width).collect();
    let line = |cells: Vec<String>| format!("| {} |", cells.join(" | "));
    let pad = |row: &Vec<String>| {
        line((0..columns).map(|c| format!("{:<w$}", row.get(c).map_or("", String::as_str), w = widths[c])).collect())
    };
    let mut out = vec![pad(&rows[0]), line(widths.iter().map(|w| "-".repeat(*w)).collect())];
    out.extend(rows[1..].iter().map(pad));
    format!("\n{}\n", out.join("\n"))
}

fn block(node: &Value) -> String {
    match node["type"].as_str().unwrap_or_default() {
        "paragraph" => inline(children(node)),
        "heading" => {
            let level = node["attrs"]["level"].as_u64().unwrap_or(1).clamp(1, 6) as usize;
            format!("{} {}", "#".repeat(level), inline(children(node)))
        }
        "blockquote" => blocks(children(node))
            .split('\n')
            .map(|l| if l.is_empty() { ">".to_string() } else { format!("> {l}") })
            .collect::<Vec<_>>()
            .join("\n"),
        "codeBlock" => {
            let lang = node["attrs"]["language"].as_str().unwrap_or_default();
            let code: String = children(node).iter().filter_map(|t| t["text"].as_str()).collect();
            format!("```{lang}\n{code}\n```")
        }
        "bulletList" => list(node, false),
        "orderedList" => list(node, true),
        "horizontalRule" => "---".into(),
        "image" => image(node),
        "table" => table(node),
        "blockMath" | "mathBlock" => format!("$$\n{}\n$$", node["attrs"]["latex"].as_str().unwrap_or_default()),
        _ => blocks(children(node)),
    }
}

fn blocks(nodes: &[Value]) -> String {
    nodes.iter().map(block).collect::<Vec<_>>().join("\n\n")
}

pub fn to_markdown(doc: &Value) -> String {
    blocks(children(doc))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_case_is_written_as_the_web_writes_it() {
        let cases: Vec<Value> =
            serde_json::from_str(include_str!("markdown_cases.json")).expect("qa/markdown-cases.mjs");
        for case in &cases {
            assert_eq!(to_markdown(&case["body"]), case["markdown"].as_str().unwrap_or_default(), "{}", case["name"]);
        }
    }
}
