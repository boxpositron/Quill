//! Opening a file as a new document, as `gui/src/library/importFile.js` does.
//!
//! The web app stores the HTML its converters produce and seeds the editor
//! from it, so this ports `markdownToHtml` and `textToHtml` exactly (checked
//! against the JavaScript on `import_cases.json`). Their output goes through
//! `cleanupImportedHtml`; HTML (and DOCX, which `quill_core::import` extracts as
//! HTML) first goes through `sanitizeHtml`. Both are ported on html5ever, the
//! DOM the browser's `DOMParser` gives the web app (checked against the
//! JavaScript under jsdom on `import_html_cases.json`).

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::LazyLock;

use html5ever::serialize::{SerializeOpts, TraversalScope};
use html5ever::tendril::TendrilSink;
use html5ever::{Attribute, LocalName, QualName, local_name, ns, parse_document, serialize};
use markup5ever_rcdom::{Handle, Node, NodeData, RcDom, SerializableHandle};

use quill_core::documents::NewDocument;
use quill_core::import::ImportedTextFile;
use regex::{Captures, Regex};

fn re(pattern: &str) -> Regex {
    Regex::new(pattern).unwrap_or_else(|e| panic!("import pattern {pattern}: {e}"))
}

static MATH: LazyLock<Regex> =
    LazyLock::new(|| re(r"\\\[([\s\S]+?)\\\]|\$\$([\s\S]+?)\$\$|\\\(([\s\S]+?)\\\)|\$([^$\n]+?)\$"));

pub fn escape_html(value: &str) -> String {
    value.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&#39;")
}

fn math_node(latex: &str, block: bool) -> String {
    let (tag, kind) = if block { ("div", "block-math") } else { ("span", "inline-math") };
    format!("<{tag} data-type=\"{kind}\" data-latex=\"{}\"></{tag}>", escape_html(latex))
}

fn looks_like_math(value: &str) -> bool {
    static NUMBERS: LazyLock<Regex> = LazyLock::new(|| re(r"^[\d.,\s]+$"));
    static SIGNAL: LazyLock<Regex> = LazyLock::new(|| re(r"[\\^_{}=+\-*/<>]"));
    static LETTERS: LazyLock<Regex> = LazyLock::new(|| re(r"[A-Za-z\\^_{}=+\-*/<>]"));
    let text = value.trim();
    if text.is_empty() || NUMBERS.is_match(text) {
        return false;
    }
    if text.starts_with(|c: char| c.is_ascii_digit()) && !SIGNAL.is_match(text) {
        return false;
    }
    LETTERS.is_match(text)
}

fn protect_math(value: &str) -> (String, Vec<String>) {
    let mut pieces = Vec::new();
    let text = MATH.replace_all(value, |c: &Captures| {
        let whole = c.get(0).map_or("", |m| m.as_str());
        let latex = (1..=4).find_map(|i| c.get(i)).map_or("", |m| m.as_str()).trim();
        let explicit = c.get(1).is_some() || c.get(2).is_some() || c.get(3).is_some();
        if latex.is_empty() || (!explicit && !looks_like_math(latex)) {
            return whole.to_string();
        }
        let token = format!("\u{0}MATH{}\u{0}", pieces.len());
        pieces.push(math_node(latex, false));
        token
    });
    (text.into_owned(), pieces)
}

fn restore_math(text: &str, pieces: &[String]) -> String {
    static TOKEN: LazyLock<Regex> = LazyLock::new(|| re("\u{0}MATH(\\d+)\u{0}"));
    TOKEN
        .replace_all(text, |c: &Captures| {
            c.get(1)
                .and_then(|m| m.as_str().parse::<usize>().ok())
                .and_then(|i| pieces.get(i))
                .cloned()
                .unwrap_or_default()
        })
        .into_owned()
}

fn text_with_math(value: &str) -> String {
    let (text, pieces) = protect_math(value);
    restore_math(&escape_html(&text), &pieces)
}

fn safe_href(value: &str) -> String {
    static SAFE: LazyLock<Regex> = LazyLock::new(|| re(r"(?i)^(https?:|mailto:|#|/|\.{0,2}/)"));
    let href = value.trim();
    if SAFE.is_match(href) { href.to_string() } else { String::new() }
}

fn inline(value: &str) -> String {
    static CODE: LazyLock<Regex> = LazyLock::new(|| re(r"`([^`]+)`"));
    static IMAGE: LazyLock<Regex> = LazyLock::new(|| re(r"!\[([^\]]*)\]\(([^)\s]+)\)"));
    static LINK: LazyLock<Regex> = LazyLock::new(|| re(r"\[([^\]]+)\]\(([^)\s]+)\)"));
    static STRONG_STAR: LazyLock<Regex> = LazyLock::new(|| re(r"\*\*([^*]+)\*\*"));
    static STRONG_UNDER: LazyLock<Regex> = LazyLock::new(|| re(r"__([^_]+)__"));
    static EM_STAR: LazyLock<Regex> = LazyLock::new(|| re(r"(^|[^*])\*([^*]+)\*"));
    static EM_UNDER: LazyLock<Regex> = LazyLock::new(|| re(r"(^|[^_])_([^_]+)_"));
    let (protected, pieces) = protect_math(value);
    let text = escape_html(&protected);
    let text = CODE.replace_all(&text, "<code>$1</code>");
    let text = IMAGE.replace_all(&text, |c: &Captures| {
        let href = safe_href(&c[2]);
        if href.is_empty() { c[0].to_string() } else { format!("<img src=\"{href}\" alt=\"{}\" />", &c[1]) }
    });
    let text = LINK.replace_all(&text, |c: &Captures| {
        let href = safe_href(&c[2]);
        if href.is_empty() { c[0].to_string() } else { format!("<a href=\"{href}\">{}</a>", &c[1]) }
    });
    let text = STRONG_STAR.replace_all(&text, "<strong>$1</strong>");
    let text = STRONG_UNDER.replace_all(&text, "<strong>$1</strong>");
    let text = EM_STAR.replace_all(&text, "$1<em>$2</em>");
    let text = EM_UNDER.replace_all(&text, "$1<em>$2</em>");
    restore_math(&text, &pieces)
}

fn is_table_row(line: &str) -> bool {
    line.contains('|') && !line.trim_start().starts_with("```")
}

fn is_table_separator(line: &str) -> bool {
    static SEP: LazyLock<Regex> = LazyLock::new(|| re(r"^\s*\|?\s*:?-{3,}:?\s*(\|\s*:?-{3,}:?\s*)+\|?\s*$"));
    SEP.is_match(line)
}

fn table_cells(line: &str) -> Vec<String> {
    let trimmed = line.trim();
    let trimmed = trimmed.strip_prefix('|').unwrap_or(trimmed);
    let trimmed = trimmed.strip_suffix('|').unwrap_or(trimmed);
    let mut cells = vec![String::new()];
    let mut previous = '\0';
    for c in trimmed.chars() {
        if c == '|' && previous != '\\' {
            cells.push(String::new());
        } else if let Some(cell) = cells.last_mut() {
            cell.push(c);
        }
        previous = c;
    }
    cells.into_iter().map(|c| c.trim().replace("\\|", "|")).collect()
}

fn table_html(header: &[String], rows: &[Vec<String>]) -> String {
    let head: String = header.iter().map(|c| format!("<th>{}</th>", inline(c))).collect();
    let body: String = rows
        .iter()
        .map(|r| format!("<tr>{}</tr>", r.iter().map(|c| format!("<td>{}</td>", inline(c))).collect::<String>()))
        .collect();
    format!("<table><tbody><tr>{head}</tr>{body}</tbody></table>")
}

pub fn markdown_to_html(source: &str) -> String {
    static HEADING: LazyLock<Regex> = LazyLock::new(|| re(r"^(#{1,6})\s+(.*)$"));
    static RULE: LazyLock<Regex> = LazyLock::new(|| re(r"^\s*(?:---+|\*\*\*+|___+)\s*$"));
    static QUOTE: LazyLock<Regex> = LazyLock::new(|| re(r"^\s*>\s?(.*)$"));
    static BULLET: LazyLock<Regex> = LazyLock::new(|| re(r"^\s*[-*+]\s+(.*)$"));
    static NUMBER: LazyLock<Regex> = LazyLock::new(|| re(r"^\s*\d+[.)]\s+(.*)$"));
    static BLOCK_MATH: LazyLock<Regex> = LazyLock::new(|| re(r"^\$\$(.+?)\$\$$|^\\\[(.+?)\\\]$"));

    let normalised = source.replace("\r\n", "\n").replace('\r', "\n");
    let lines: Vec<&str> = normalised.split('\n').collect();
    let mut out: Vec<String> = Vec::new();
    let mut paragraph: Vec<String> = Vec::new();
    let mut list: Option<(&str, Vec<String>)> = None;
    let mut quote: Vec<String> = Vec::new();
    let mut code: Option<Vec<String>> = None;

    fn flush_paragraph(out: &mut Vec<String>, paragraph: &mut Vec<String>) {
        if !paragraph.is_empty() {
            out.push(format!("<p>{}</p>", inline(&paragraph.join(" "))));
            paragraph.clear();
        }
    }
    fn flush_list(out: &mut Vec<String>, list: &mut Option<(&str, Vec<String>)>) {
        if let Some((tag, items)) = list.take() {
            let items: String = items.iter().map(|i| format!("<li>{}</li>", inline(i))).collect();
            out.push(format!("<{tag}>{items}</{tag}>"));
        }
    }
    fn flush_quote(out: &mut Vec<String>, quote: &mut Vec<String>) {
        if !quote.is_empty() {
            out.push(format!("<blockquote><p>{}</p></blockquote>", inline(&quote.join(" "))));
            quote.clear();
        }
    }

    let mut index = 0;
    while index < lines.len() {
        let raw = lines[index];
        let line = raw.trim_end();
        if let Some(body) = code.as_mut() {
            if line.trim().starts_with("```") {
                out.push(format!("<pre><code>{}</code></pre>", escape_html(&body.join("\n"))));
                code = None;
            } else {
                body.push(raw.to_string());
            }
            index += 1;
            continue;
        }
        if line.trim().starts_with("```") {
            flush_paragraph(&mut out, &mut paragraph);
            flush_list(&mut out, &mut list);
            flush_quote(&mut out, &mut quote);
            code = Some(Vec::new());
            index += 1;
            continue;
        }
        if line.trim().is_empty() {
            flush_paragraph(&mut out, &mut paragraph);
            flush_list(&mut out, &mut list);
            flush_quote(&mut out, &mut quote);
            index += 1;
            continue;
        }
        if let Some(c) = BLOCK_MATH.captures(line.trim()) {
            flush_paragraph(&mut out, &mut paragraph);
            flush_list(&mut out, &mut list);
            flush_quote(&mut out, &mut quote);
            let latex = c.get(1).or_else(|| c.get(2)).map_or("", |m| m.as_str()).trim();
            out.push(math_node(latex, true));
            index += 1;
            continue;
        }
        if is_table_row(line) && index + 1 < lines.len() && is_table_separator(lines[index + 1]) {
            flush_paragraph(&mut out, &mut paragraph);
            flush_list(&mut out, &mut list);
            flush_quote(&mut out, &mut quote);
            let header = table_cells(line);
            let mut rows = Vec::new();
            index += 1;
            while index + 1 < lines.len() && is_table_row(lines[index + 1]) {
                index += 1;
                rows.push(table_cells(lines[index]));
            }
            out.push(table_html(&header, &rows));
            index += 1;
            continue;
        }
        if let Some(c) = HEADING.captures(line) {
            flush_paragraph(&mut out, &mut paragraph);
            flush_list(&mut out, &mut list);
            flush_quote(&mut out, &mut quote);
            let level = c[1].len();
            out.push(format!("<h{level}>{}</h{level}>", inline(c[2].trim())));
            index += 1;
            continue;
        }
        if RULE.is_match(line) {
            flush_paragraph(&mut out, &mut paragraph);
            flush_list(&mut out, &mut list);
            flush_quote(&mut out, &mut quote);
            out.push("<hr />".into());
            index += 1;
            continue;
        }
        if let Some(c) = QUOTE.captures(line) {
            flush_paragraph(&mut out, &mut paragraph);
            flush_list(&mut out, &mut list);
            quote.push(c[1].to_string());
            index += 1;
            continue;
        }
        let bullet = BULLET.captures(line);
        let number = NUMBER.captures(line);
        if let Some(c) = bullet.as_ref().or(number.as_ref()) {
            flush_paragraph(&mut out, &mut paragraph);
            flush_quote(&mut out, &mut quote);
            let tag = if bullet.is_some() { "ul" } else { "ol" };
            if list.as_ref().map(|l| l.0) != Some(tag) {
                flush_list(&mut out, &mut list);
                list = Some((tag, Vec::new()));
            }
            if let Some((_, items)) = list.as_mut() {
                items.push(c[1].to_string());
            }
            index += 1;
            continue;
        }
        flush_quote(&mut out, &mut quote);
        flush_list(&mut out, &mut list);
        paragraph.push(line.trim().to_string());
        index += 1;
    }
    flush_paragraph(&mut out, &mut paragraph);
    flush_list(&mut out, &mut list);
    flush_quote(&mut out, &mut quote);
    if let Some(body) = code {
        out.push(format!("<pre><code>{}</code></pre>", escape_html(&body.join("\n"))));
    }
    out.concat()
}

pub fn text_to_html(source: &str) -> String {
    static HYPHEN: LazyLock<Regex> = LazyLock::new(|| re(r"(\w)-\n(\w)"));
    static BLOCKS: LazyLock<Regex> = LazyLock::new(|| re(r"\n{2,}"));
    static COLUMNS: LazyLock<Regex> = LazyLock::new(|| re(r"\t+|\s{2,}"));
    static SPACED: LazyLock<Regex> = LazyLock::new(|| re(r"\S\s{2,}\S"));
    static LISTY: LazyLock<Regex> = LazyLock::new(|| re(r"^\s*([-•–—]|\d+[.)])\s+"));
    let normalised = source.replace("\r\n", "\n").replace('\r', "\n");
    let normalised = HYPHEN.replace_all(&normalised, "$1$2");
    BLOCKS
        .split(&normalised)
        .map(|block| {
            let lines: Vec<&str> = block.split('\n').map(str::trim_end).filter(|l| !l.trim().is_empty()).collect();
            if lines.is_empty() {
                return String::new();
            }
            let rows: Vec<Vec<String>> = lines
                .iter()
                .map(|l| COLUMNS.split(l).map(|c| c.trim().to_string()).filter(|c| !c.is_empty()).collect())
                .collect();
            if rows.len() >= 2 && rows[0].len() > 1 && rows.iter().all(|r| r.len() == rows[0].len()) {
                return table_html(&rows[0], &rows[1..]);
            }
            let keep_breaks = lines.iter().any(|l| SPACED.is_match(l) || LISTY.is_match(l));
            let body = if keep_breaks {
                lines.iter().map(|l| text_with_math(l)).collect::<Vec<_>>().join("<br />")
            } else {
                text_with_math(&lines.join(" "))
            };
            format!("<p>{body}</p>")
        })
        .filter(|b| !b.is_empty())
        .collect()
}

pub fn title_from_name(name: &str) -> String {
    static SEPARATORS: LazyLock<Regex> = LazyLock::new(|| re(r"[_-]+"));
    let base = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let stem = match base.rfind('.') {
        Some(dot) if dot + 1 < base.len() => &base[..dot],
        _ => base,
    };
    let tidy = SEPARATORS.replace_all(stem, " ");
    let tidy = tidy.split_whitespace().collect::<Vec<_>>().join(" ");
    if tidy.is_empty() { "Imported document".into() } else { tidy }
}

/// `splitMathSegments`: text and `$...$`-style math, adjacent text joined.
enum Segment {
    Text(String),
    Latex(String),
}

fn split_math_segments(value: &str) -> Vec<Segment> {
    let mut out: Vec<Segment> = Vec::new();
    let push_text = |out: &mut Vec<Segment>, text: &str| match out.last_mut() {
        Some(Segment::Text(t)) => t.push_str(text),
        _ if !text.is_empty() => out.push(Segment::Text(text.to_string())),
        _ => {}
    };
    let mut last = 0;
    for c in MATH.captures_iter(value) {
        let whole = c.get(0).map_or(0..0, |m| m.range());
        push_text(&mut out, &value[last..whole.start]);
        let latex = (1..=4).find_map(|i| c.get(i)).map_or("", |m| m.as_str()).trim();
        let explicit = c.get(1).is_some() || c.get(2).is_some() || c.get(3).is_some();
        if !latex.is_empty() && (explicit || looks_like_math(latex)) {
            out.push(Segment::Latex(latex.to_string()));
        } else {
            push_text(&mut out, &value[whole.clone()]);
        }
        last = whole.end;
    }
    push_text(&mut out, &value[last..]);
    out
}

fn parse_html(source: &str) -> RcDom {
    parse_document(RcDom::default(), Default::default()).one(source)
}

fn local(node: &Handle) -> Option<String> {
    match &node.data {
        NodeData::Element { name, .. } => Some(name.local.to_string()),
        _ => None,
    }
}

fn attr(node: &Handle, key: &str) -> Option<String> {
    match &node.data {
        NodeData::Element { attrs, .. } => {
            attrs.borrow().iter().find(|a| &*a.name.local == key).map(|a| a.value.to_string())
        }
        _ => None,
    }
}

/// Every node under `root`, in document order.
fn descendants(root: &Handle) -> Vec<Handle> {
    let mut out = Vec::new();
    for child in root.children.borrow().iter() {
        out.push(child.clone());
        out.extend(descendants(child));
    }
    out
}

fn elements(root: &Handle) -> Vec<Handle> {
    descendants(root).into_iter().filter(|n| local(n).is_some()).collect()
}

fn parent(node: &Handle) -> Option<Handle> {
    let weak = node.parent.take();
    let strong = weak.as_ref().and_then(|w| w.upgrade());
    node.parent.set(weak);
    strong
}

fn detach(node: &Handle) {
    if let Some(p) = parent(node) {
        p.children.borrow_mut().retain(|c| !Rc::ptr_eq(c, node));
    }
    node.parent.set(None);
}

fn insert_before(reference: &Handle, node: Handle) {
    detach(&node);
    let Some(p) = parent(reference) else { return };
    let mut children = p.children.borrow_mut();
    let at = children.iter().position(|c| Rc::ptr_eq(c, reference)).unwrap_or(children.len());
    node.parent.set(Some(Rc::downgrade(&p)));
    children.insert(at, node);
}

fn connected(node: &Handle, root: &Handle) -> bool {
    let mut at = node.clone();
    loop {
        if Rc::ptr_eq(&at, root) {
            return true;
        }
        match parent(&at) {
            Some(p) => at = p,
            None => return false,
        }
    }
}

fn text_content(node: &Handle) -> String {
    descendants(node)
        .iter()
        .filter_map(|n| match &n.data {
            NodeData::Text { contents } => Some(contents.borrow().to_string()),
            _ => None,
        })
        .collect()
}

fn next_element_sibling(node: &Handle) -> Option<Handle> {
    let p = parent(node)?;
    let children = p.children.borrow();
    let at = children.iter().position(|c| Rc::ptr_eq(c, node))?;
    children[at + 1..].iter().find(|c| local(c).is_some()).cloned()
}

fn body(dom: &RcDom) -> Option<Handle> {
    elements(&dom.document).into_iter().find(|n| local(n).as_deref() == Some("body"))
}

fn inner_html(node: &Handle) -> String {
    let mut out = Vec::new();
    let opts = SerializeOpts { traversal_scope: TraversalScope::ChildrenOnly(None), ..Default::default() };
    if serialize(&mut out, &SerializableHandle::from(node.clone()), opts).is_err() {
        return String::new();
    }
    String::from_utf8(out).unwrap_or_default()
}

const ACTIVE: [&str; 7] = ["script", "style", "iframe", "object", "embed", "link", "meta"];

fn remove_active(dom: &RcDom) {
    for node in elements(&dom.document) {
        if local(&node).is_some_and(|l| ACTIVE.contains(&l.as_str())) {
            detach(&node);
        }
    }
}

/// `sanitizeHtml`: the active parts of an imported HTML file stripped.
pub fn sanitize_html(source: &str) -> String {
    static UNSAFE_URL: LazyLock<Regex> = LazyLock::new(|| re(r"(?i)^\s*(javascript|data:text/html)"));
    let dom = parse_html(source);
    remove_active(&dom);
    let Some(body) = body(&dom) else { return String::new() };
    for element in elements(&body) {
        if let NodeData::Element { attrs, .. } = &element.data {
            attrs.borrow_mut().retain(|a| {
                let name = str::to_ascii_lowercase(&a.name.local);
                !(name.starts_with("on") || ((name == "href" || name == "src") && UNSAFE_URL.is_match(&a.value)))
            });
        }
    }
    inner_html(&body)
}

fn math_span(latex: &str) -> Handle {
    let attribute = |name: &str, value: &str| Attribute {
        name: QualName::new(None, ns!(), LocalName::from(name)),
        value: value.into(),
    };
    Node::new(NodeData::Element {
        name: QualName::new(None, ns!(html), local_name!("span")),
        attrs: RefCell::new(vec![attribute("data-type", "inline-math"), attribute("data-latex", latex)]),
        template_contents: RefCell::new(None),
        mathml_annotation_xml_integration_point: false,
    })
}

fn text_node(text: &str) -> Handle {
    Node::new(NodeData::Text { contents: RefCell::new(text.into()) })
}

/// Inside `pre`, `code` or a math node (`closest('pre, code, [data-type$="-math"]')`).
fn in_code_or_math(element: &Handle) -> bool {
    let mut at = Some(element.clone());
    while let Some(node) = at {
        if local(&node).is_some_and(|l| l == "pre" || l == "code")
            || attr(&node, "data-type").is_some_and(|t| t.ends_with("-math"))
        {
            return true;
        }
        at = parent(&node);
    }
    false
}

/// `removeDuplicateSections`: a numbered heading seen before goes, with its own
/// paragraphs up to the next heading.
fn remove_duplicate_sections(body: &Handle) {
    static NUMBERED: LazyLock<Regex> = LazyLock::new(|| re(r"^\d+(?:\.\d+)*[.)]?\s+\S"));
    let mut seen = std::collections::HashSet::new();
    let headings: Vec<Handle> =
        elements(body).into_iter().filter(|n| matches!(local(n).as_deref(), Some("h1" | "h2" | "h3"))).collect();
    for heading in headings {
        let text = text_content(&heading).trim().to_string();
        if !NUMBERED.is_match(&text) {
            continue;
        }
        if seen.insert(format!("{}:{}", local(&heading).unwrap_or_default(), text.to_lowercase())) {
            continue;
        }
        if !connected(&heading, body) {
            continue;
        }
        let mut node = Some(heading);
        while let Some(current) = node {
            let next = next_element_sibling(&current);
            detach(&current);
            node = next
                .filter(|n| !local(n).is_some_and(|l| matches!(l.as_str(), "h1" | "h2" | "h3" | "h4" | "h5" | "h6")));
        }
    }
}

/// `cleanupImportedHtml`: leftover Word markup unwrapped, literal LaTeX turned
/// into math nodes, empty paragraphs and duplicated numbered sections dropped.
pub fn cleanup_imported_html(source: &str) -> String {
    static WORD_TAG: LazyLock<Regex> = LazyLock::new(|| re(r"</?[wm]:[^>]*>"));
    static STAR_BULLET: LazyLock<Regex> = LazyLock::new(|| re(r"(?m)^[ \t]*\*-[ \t]+"));
    static TRANSCRIPT: LazyLock<Regex> = LazyLock::new(|| re(r"(?i)\bassistant:\s*New conversation"));
    let dom = parse_html(source);
    remove_active(&dom);
    let Some(body) = body(&dom) else { return String::new() };
    for element in elements(&body) {
        if let NodeData::Element { attrs, .. } = &element.data {
            attrs.borrow_mut().retain(|a| !str::to_ascii_lowercase(&a.name.local).starts_with("on"));
        }
    }

    let word: Vec<Handle> = elements(&body)
        .into_iter()
        .filter(|n| local(n).is_some_and(|l| l.starts_with("w:") || l.starts_with("m:")))
        .collect();
    for element in word {
        if parent(&element).is_none() {
            continue;
        }
        let children: Vec<Handle> = element.children.borrow().clone();
        for child in children {
            insert_before(&element, child);
        }
        detach(&element);
    }

    let texts: Vec<Handle> =
        descendants(&body).into_iter().filter(|n| matches!(n.data, NodeData::Text { .. })).collect();
    for node in texts {
        let Some(owner) = parent(&node).filter(|p| local(p).is_some()) else { continue };
        if in_code_or_math(&owner) {
            continue;
        }
        let NodeData::Text { contents } = &node.data else { continue };
        let original = contents.borrow().to_string();
        let cleaned = STAR_BULLET.replace_all(&WORD_TAG.replace_all(&original, ""), "- ").into_owned();
        let segments = split_math_segments(&cleaned);
        if !segments.iter().any(|s| matches!(s, Segment::Latex(_))) {
            if cleaned != original {
                *contents.borrow_mut() = cleaned.as_str().into();
            }
            continue;
        }
        for segment in segments {
            match segment {
                Segment::Latex(latex) => insert_before(&node, math_span(&latex)),
                Segment::Text(text) => insert_before(&node, text_node(&text)),
            }
        }
        detach(&node);
    }

    let paragraphs: Vec<Handle> = elements(&body).into_iter().filter(|n| local(n).as_deref() == Some("p")).collect();
    for paragraph in paragraphs {
        let text = text_content(&paragraph);
        if TRANSCRIPT.is_match(&text) {
            detach(&paragraph);
            continue;
        }
        if !text.trim().is_empty() {
            continue;
        }
        let keeps = elements(&paragraph)
            .iter()
            .any(|n| local(n).as_deref() == Some("img") || attr(n, "data-type").is_some_and(|t| t.ends_with("-math")));
        if !keeps {
            detach(&paragraph);
        }
    }
    remove_duplicate_sections(&body);
    inner_html(&body)
}

/// `fileToDocument`: the new document for a file `quill_core::import::read_text_file` read.
pub fn to_document(file: &ImportedTextFile) -> NewDocument {
    let html = match file.format.as_str() {
        "html" => sanitize_html(&file.content),
        "markdown" => markdown_to_html(&file.content),
        _ => text_to_html(&file.content),
    };
    let cleaned = if html.is_empty() { html } else { cleanup_imported_html(&html) };
    let filename = file.name.rsplit(['/', '\\']).next().unwrap_or(&file.name).to_string();
    NewDocument {
        title: title_from_name(&file.name),
        kind: Some("Draft".into()),
        collections: Some(vec!["Imported".into()]),
        status: Some("Drafts".into()),
        color: Some("#6a8792".into()),
        filename: Some(filename),
        content: Some(if cleaned.is_empty() { "<p><br></p>".into() } else { cleaned }),
        content_format: Some("html".into()),
        provenance: Some(format!("import:{}", if file.path.is_empty() { &file.name } else { &file.path })),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn html_docx_markdown_and_text_imports_match_the_web_app_under_a_real_dom() {
        let cases: Vec<Value> = serde_json::from_str(include_str!("import_html_cases.json")).unwrap_or_default();
        assert!(!cases.is_empty());
        for case in cases {
            let file = &case["file"];
            let file = ImportedTextFile {
                path: String::new(),
                extension: String::new(),
                name: file["name"].as_str().unwrap_or_default().into(),
                format: file["format"].as_str().unwrap_or_default().into(),
                content: file["content"].as_str().unwrap_or_default().into(),
            };
            let doc = to_document(&file);
            assert_eq!(doc.content.as_deref(), case["output"]["content"].as_str(), "{}", file.name);
            assert_eq!(doc.title, case["output"]["title"].as_str().unwrap_or_default(), "{}", file.name);
        }
    }
    use serde_json::Value;

    #[test]
    fn conversions_match_the_web_apps_javascript() {
        let cases: Vec<Value> = serde_json::from_str(include_str!("import_cases.json")).unwrap_or_default();
        assert!(!cases.is_empty());
        for case in cases {
            let input = case["input"].as_str().unwrap_or_default();
            let (kind, expected) =
                (case["kind"].as_str().unwrap_or_default(), case["output"].as_str().unwrap_or_default());
            let got = match kind {
                "markdown" => markdown_to_html(input),
                "text" => text_to_html(input),
                _ => title_from_name(input),
            };
            assert_eq!(got, expected, "{kind}: {input:?}");
        }
    }
}
