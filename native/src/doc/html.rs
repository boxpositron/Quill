//! Legacy and template bodies are HTML in `documents.content` until an editor
//! seeds them into the Yjs fragment. The web editor seeds through TipTap's
//! schema; this reproduces that for what Quill's templates and its own saved HTML
//! hold, and refuses (returns `None`) anything else, so such a body is shown
//! read-only instead of being seeded with something missing. That includes what
//! TipTap itself would drop: `h4`–`h6` (Quill's headings stop at 3), a highlight's
//! colour and a text colour (no extension keeps them).

use serde_json::{Map, Value, json};

enum Token {
    Open(String, Vec<(String, String)>),
    Close(String),
    Text(String),
}

fn tokenize(html: &str) -> Option<Vec<Token>> {
    let mut out = Vec::new();
    let mut rest = html;
    while !rest.is_empty() {
        if let Some(after) = rest.strip_prefix("<!--") {
            rest = &after[after.find("-->")? + 3..];
            continue;
        }
        if let Some(after) = rest.strip_prefix('<') {
            let end = after.find('>')?;
            let inner = after[..end].trim();
            rest = &after[end + 1..];
            if let Some(name) = inner.strip_prefix('/') {
                out.push(Token::Close(name.trim().to_ascii_lowercase()));
                continue;
            }
            let inner = inner.trim_end_matches('/').trim();
            let (name, attrs) = inner.split_once(char::is_whitespace).unwrap_or((inner, ""));
            out.push(Token::Open(name.to_ascii_lowercase(), parse_attrs(attrs)?));
            continue;
        }
        let end = rest.find('<').unwrap_or(rest.len());
        out.push(Token::Text(decode(&rest[..end])?));
        rest = &rest[end..];
    }
    Some(out)
}

fn parse_attrs(mut s: &str) -> Option<Vec<(String, String)>> {
    let mut attrs = Vec::new();
    loop {
        s = s.trim_start();
        if s.is_empty() {
            return Some(attrs);
        }
        let name_end = s.find(|c: char| c == '=' || c.is_whitespace()).unwrap_or(s.len());
        let name = s[..name_end].to_ascii_lowercase();
        s = s[name_end..].trim_start();
        let value = if let Some(after) = s.strip_prefix('=') {
            let after = after.trim_start();
            let quote = after.chars().next()?;
            if quote == '"' || quote == '\'' {
                let close = after[1..].find(quote)? + 1;
                let v = &after[1..close];
                s = &after[close + 1..];
                v.to_string()
            } else {
                let end = after.find(char::is_whitespace).unwrap_or(after.len());
                let v = &after[..end];
                s = &after[end..];
                v.to_string()
            }
        } else {
            String::new()
        };
        attrs.push((name, decode(&value)?));
    }
}

fn decode(s: &str) -> Option<String> {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let end = rest.find(';')?;
        let entity = &rest[1..end];
        let ch = match entity {
            "amp" => '&',
            "lt" => '<',
            "gt" => '>',
            "quot" => '"',
            "apos" | "#39" => '\'',
            "nbsp" => '\u{a0}',
            _ if entity.starts_with("#x") || entity.starts_with("#X") => {
                char::from_u32(u32::from_str_radix(&entity[2..], 16).ok()?)?
            }
            _ if entity.starts_with('#') => char::from_u32(entity[1..].parse().ok()?)?,
            _ => return None,
        };
        out.push(ch);
        rest = &rest[end + 1..];
    }
    out.push_str(rest);
    Some(out)
}

/// An inline `style` as (property, value) pairs, properties lowercased.
fn style_of(attrs: &[(String, String)]) -> Option<Vec<(String, String)>> {
    let mut out = Vec::new();
    for (name, value) in attrs {
        if name != "style" {
            return None;
        }
        for decl in value.split(';').map(str::trim).filter(|d| !d.is_empty()) {
            let (prop, v) = decl.split_once(':')?;
            out.push((prop.trim().to_ascii_lowercase(), v.trim().to_string()));
        }
    }
    Some(out)
}

/// A length exactly as the browser's style parser keeps it: `14pt`, `0.1em`, `1.5`.
fn plain_length(v: &str) -> bool {
    let digits = v.trim_end_matches(|c: char| c.is_ascii_alphabetic() || c == '%');
    let unit = &v[digits.len()..];
    !digits.is_empty()
        && digits.parse::<f64>().is_ok()
        && !digits.starts_with('+')
        && ["", "pt", "px", "em", "rem", "%"].contains(&unit)
}

/// TextAlign's and LineHeight's attributes of a paragraph or heading, from its `style`.
fn block_attrs(attrs: &[(String, String)]) -> Option<Map<String, Value>> {
    let mut out = Map::new();
    for (prop, v) in style_of(attrs)? {
        match prop.as_str() {
            "text-align" if ["left", "center", "right", "justify"].contains(&v.as_str()) => {
                out.insert("textAlign".into(), json!(v))
            }
            "line-height" if plain_length(&v) => out.insert("lineHeight".into(), json!(v)),
            _ => return None,
        };
    }
    Some(out)
}

/// A colour as TipTap's Color and Highlight keep it: `#rgb` or `#rrggbb`. Named colours and
/// `rgb()` are refused rather than guessed at.
fn hex_colour(v: &str) -> bool {
    v.strip_prefix('#').is_some_and(|h| matches!(h.len(), 3 | 6) && h.chars().all(|c| c.is_ascii_hexdigit()))
}

/// TextStyle's mark on a `span[style]`: font family, size and letter spacing, read as
/// TipTap reads them (`""` for a family or size the span does not set), and Color's
/// `color` when the span sets a hex one.
fn text_style(attrs: &[(String, String)]) -> Option<Value> {
    let (mut family, mut size, mut spacing, mut color) = (String::new(), String::new(), Value::Null, None);
    for (prop, v) in style_of(attrs)? {
        match prop.as_str() {
            "font-family" if !v.is_empty() && v.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') => family = v,
            "font-size" if plain_length(&v) => size = v,
            "letter-spacing" if plain_length(&v) => spacing = json!(v),
            "color" if hex_colour(&v) => color = Some(v),
            _ => return None,
        }
    }
    let mut style = json!({"fontFamily": family, "fontSize": size, "letterSpacing": spacing});
    if let Some(color) = color {
        style["color"] = json!(color);
    }
    Some(json!({"type": "textStyle", "attrs": style}))
}

/// Highlight's mark on a `mark` with a colour, as its `multicolor` option writes it:
/// `data-color` and the matching background. Any other attribute is refused.
fn highlight(attrs: &[(String, String)]) -> Option<Value> {
    let (mut color, mut style) = (None, None);
    for (name, v) in attrs {
        match name.as_str() {
            "data-color" if hex_colour(v) => color = Some(v.as_str()),
            "style" => style = Some(v.as_str()),
            _ => return None,
        }
    }
    let color = color?;
    let expected = format!("background-color: {color}; color: inherit");
    if style.is_some_and(|s| s.trim().trim_end_matches(';') != expected) {
        return None;
    }
    Some(json!({"type": "highlight", "attrs": {"color": color}}))
}

fn mark_for(tag: &str, attrs: &[(String, String)]) -> Option<Option<Value>> {
    let simple = |name: &str| (attrs.is_empty()).then(|| Some(json!({"type": name})));
    match tag {
        "mark" if attrs.is_empty() => simple("highlight"),
        "mark" => highlight(attrs).map(Some),
        "sup" => simple("superscript"),
        "sub" => simple("subscript"),
        "span" if attrs.iter().any(|(n, _)| n == "style") => text_style(attrs).map(Some),
        "strong" | "b" => simple("bold"),
        "em" | "i" => simple("italic"),
        "u" => simple("underline"),
        "s" | "del" | "strike" => simple("strike"),
        "code" => simple("code"),
        "a" => {
            // TipTap writes its defaults back as attributes; anything else would be lost.
            let mut href = None;
            for (name, value) in attrs {
                match (name.as_str(), value.as_str()) {
                    ("href", v) => href = Some(v),
                    ("target", "_blank") | ("rel", "noopener noreferrer nofollow") => {}
                    _ => return None,
                }
            }
            let href = href?;
            let safe =
                ["http://", "https://", "mailto:", "tel:"].iter().any(|p| href.to_ascii_lowercase().starts_with(p));
            safe.then(|| {
                Some(json!({"type": "link", "attrs": {"href": href, "target": "_blank", "rel": "noopener noreferrer nofollow", "class": null}}))
            })
        }
        _ => Some(None),
    }
}

struct Builder {
    /// Open containers: the doc, then lists, list items and quotes.
    stack: Vec<(String, Map<String, Value>, Vec<Value>)>,
    /// The open paragraph, heading or code block and its inline content.
    block: Option<(String, Map<String, Value>, Vec<Value>)>,
    marks: Vec<(String, Value)>,
    /// Set when content lands where the schema has no place for it (text in a row).
    misplaced: bool,
    /// Inside a mention's span, whose `@Label` text the node already carries.
    in_mention: bool,
}

/// Containers that hold only rows or cells, never a paragraph.
fn holds_no_blocks(name: &str) -> bool {
    name == "table" || name == "tableRow"
}

impl Builder {
    fn open_block(&mut self, tag: &str, attrs: Map<String, Value>) {
        self.close_block();
        self.block = Some((tag.into(), attrs, Vec::new()));
    }

    fn close_block(&mut self) {
        if let Some((tag, attrs, mut content)) = self.block.take() {
            // ProseMirror's parser drops whitespace at the end of a block.
            if tag != "codeBlock"
                && let Some(Value::Object(last)) = content.last_mut()
                && let Some(Value::String(text)) = last.get_mut("text")
            {
                let kept = text.trim_end_matches([' ', '\t', '\r', '\n', '\u{c}']).len();
                text.truncate(kept);
                if text.is_empty() {
                    content.pop();
                }
            }
            let node = node(&tag, attrs, content);
            match self.stack.last_mut() {
                Some(top) if !holds_no_blocks(&top.0) => top.2.push(node),
                _ => self.misplaced = true,
            }
        }
    }

    fn open_container(&mut self, name: &str, attrs: Map<String, Value>) {
        self.close_block();
        self.stack.push((name.into(), attrs, Vec::new()));
    }

    /// Closes the innermost container, which must be `name`, into its parent.
    fn close_container(&mut self, name: &str) -> Option<()> {
        self.close_block();
        let (found, attrs, mut content) = self.stack.pop()?;
        if found != name || self.stack.is_empty() {
            return None;
        }
        match name {
            // An empty cell holds one empty paragraph, as the schema requires.
            "tableCell" | "tableHeader" if content.is_empty() => content.push(json!({"type": "paragraph"})),
            "table" | "tableRow" if content.is_empty() => return None,
            _ => {}
        }
        self.stack.last_mut()?.2.push(node(name, attrs, content));
        Some(())
    }

    fn push_inline(&mut self, inline: Value) {
        if self.block.is_none() {
            self.open_block("paragraph", Map::new());
        }
        if let Some(block) = self.block.as_mut() {
            block.2.push(inline);
        }
    }

    fn text(&mut self, raw: &str) {
        if self.in_mention {
            return;
        }
        let in_code = self.block.as_ref().is_some_and(|b| b.0 == "codeBlock");
        let mut text = if in_code { raw.to_string() } else { collapse(raw) };
        // ProseMirror's parser drops a leading space at the start of a block, after a
        // space and after a line break.
        if !in_code && text.starts_with(' ') {
            let before = self.block.as_ref().and_then(|b| b.2.last());
            let drop = match before {
                None => true,
                Some(n) => n["type"] == "hardBreak" || n["text"].as_str().is_some_and(|t| t.ends_with(' ')),
            };
            if drop {
                text.remove(0);
            }
        }
        if text.is_empty() || (!in_code && self.block.is_none() && text.trim().is_empty()) {
            return;
        }
        let mut t = Map::new();
        t.insert("type".into(), json!("text"));
        t.insert("text".into(), json!(text));
        let marks: Vec<Value> = self.marks.iter().map(|m| m.1.clone()).filter(|m| !m.is_null()).collect();
        if !in_code && !marks.is_empty() {
            t.insert("marks".into(), Value::Array(marks));
        }
        // ProseMirror joins neighbouring text with the same marks into one node (a bare
        // `span` closing changes nothing).
        if let Some(Value::Object(last)) = self.block.as_mut().and_then(|b| b.2.last_mut())
            && last.get("type") == Some(&json!("text"))
            && last.get("marks") == t.get("marks")
            && let Some(Value::String(prev)) = last.get_mut("text")
        {
            prev.push_str(&text);
            return;
        }
        self.push_inline(Value::Object(t));
    }
}

fn collapse(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut space = false;
    for c in s.chars() {
        if c.is_whitespace() && c != '\u{a0}' {
            if !space {
                out.push(' ');
            }
            space = true;
        } else {
            out.push(c);
            space = false;
        }
    }
    out
}

fn node(tag: &str, attrs: Map<String, Value>, content: Vec<Value>) -> Value {
    let mut n = Map::new();
    n.insert("type".into(), json!(tag));
    if !attrs.is_empty() {
        n.insert("attrs".into(), Value::Object(attrs));
    }
    if !content.is_empty() {
        n.insert("content".into(), Value::Array(content));
    }
    Value::Object(n)
}

fn escape_html(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// Clipboard HTML rewritten into what `to_prosemirror` reads, as TipTap's clipboard
/// parser reads other apps' HTML: attributes and styles no extension reads are dropped
/// (Word's classes, Google Docs' ids, a colour), a span styled bold, italic, underlined or
/// struck through becomes that mark (Bold's, Italic's, Underline's and Strike's style
/// rules), Google Docs' `<b style="font-weight:normal">` wrapper is no mark (Bold's
/// `getAttrs`), `h4`–`h6` are paragraphs, and tags no extension parses are unwrapped,
/// their text kept. `None` when the HTML cannot be tokenized.
pub fn for_paste(html: &str) -> Option<String> {
    let mut out = String::new();
    let mut open: Vec<(String, Vec<String>)> = Vec::new();
    for token in tokenize(html)? {
        match token {
            Token::Text(t) => out.push_str(&escape_html(&t)),
            Token::Close(tag) => {
                if let Some(at) = open.iter().rposition(|o| o.0 == tag) {
                    for closer in open.remove(at).1.iter().rev() {
                        out.push_str(&format!("</{closer}>"));
                    }
                }
            }
            Token::Open(tag, attrs) => {
                let attr = |name: &str| attrs.iter().find(|(n, _)| n == name).map(|(_, v)| v.as_str());
                let style: Vec<(String, String)> = attrs
                    .iter()
                    .filter(|(n, _)| n == "style")
                    .flat_map(|(_, v)| v.split(';'))
                    .filter_map(|d| d.split_once(':'))
                    .map(|(p, v)| (p.trim().to_ascii_lowercase(), v.trim().to_string()))
                    .collect();
                let prop = |name: &str| style.iter().find(|(p, _)| p == name).map(|(_, v)| v.as_str());
                let keep = |names: &[&str]| -> String {
                    attrs
                        .iter()
                        .filter(|(n, _)| names.contains(&n.as_str()))
                        .map(|(n, v)| format!(" {n}=\"{}\"", escape_html(v)))
                        .collect()
                };
                let styled = |props: &[&str], valid: &dyn Fn(&str, &str) -> bool| -> String {
                    let kept: Vec<String> = style
                        .iter()
                        .filter(|(p, v)| props.contains(&p.as_str()) && valid(p, v))
                        .map(|(p, v)| format!("{p}: {v}"))
                        .collect();
                    if kept.is_empty() {
                        String::new()
                    } else {
                        format!(" style=\"{}\"", escape_html(&kept.join("; ")))
                    }
                };
                let (emit, closers): (Vec<String>, Vec<String>) = match tag.as_str() {
                    "p" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                        let name = if matches!(tag.as_str(), "h1" | "h2" | "h3") { tag.as_str() } else { "p" };
                        let block = styled(&["text-align", "line-height"], &|p, v| match p {
                            "text-align" => ["left", "center", "right", "justify"].contains(&v),
                            _ => plain_length(v),
                        });
                        (vec![format!("{name}{block}")], vec![name.to_string()])
                    }
                    "pre" | "ul" | "li" | "blockquote" | "table" | "thead" | "tbody" | "tfoot" | "tr" | "div" => {
                        (vec![tag.clone()], vec![tag.clone()])
                    }
                    "ol" => (vec![format!("ol{}", keep(&["start"]))], vec!["ol".into()]),
                    "td" | "th" => (vec![format!("{tag}{}", keep(&["colspan", "rowspan"]))], vec![tag.clone()]),
                    "img" => (vec![format!("img{}", keep(&["src", "alt", "title", "width", "height"]))], vec![]),
                    "br" | "hr" => (vec![tag.clone()], vec![]),
                    "a" => (vec![format!("a{}", keep(&["href"]))], vec!["a".into()]),
                    "code" => {
                        let class = attr("class").filter(|c| c.starts_with("language-") && !c.contains(' '));
                        let a = class.map(|c| format!(" class=\"{}\"", escape_html(c))).unwrap_or_default();
                        (vec![format!("code{a}")], vec!["code".into()])
                    }
                    "b" if prop("font-weight") == Some("normal") => (vec![], vec![]),
                    "strong" | "b" | "em" | "i" | "u" | "s" | "del" | "strike" | "mark" => {
                        (vec![tag.clone()], vec![tag.clone()])
                    }
                    "span" if attr("data-mention").is_some() || attr("data-type") == Some("inline-math") => {
                        let kept = keep(&["class", "data-mention", "data-id", "data-label", "data-type", "data-latex"]);
                        (vec![format!("span{kept}")], vec!["span".into()])
                    }
                    "span" => {
                        let text_style = styled(&["font-family", "font-size", "letter-spacing"], &|p, v| match p {
                            "font-family" => !v.is_empty() && v.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'),
                            _ => plain_length(v),
                        });
                        let weight = prop("font-weight")
                            .is_some_and(|w| w == "bold" || w == "bolder" || w.parse::<u32>().is_ok_and(|n| n >= 500));
                        let decoration = prop("text-decoration").or(prop("text-decoration-line")).unwrap_or_default();
                        // TextStyle parses any `span[style]` as its mark, whatever the style holds.
                        let text_style = if text_style.is_empty() && attr("style").is_some() {
                            " style=\"\"".to_string()
                        } else {
                            text_style
                        };
                        let mut tags = vec![format!("span{text_style}")];
                        let mut names = vec!["span".to_string()];
                        for (on, name) in [
                            (weight, "strong"),
                            (prop("font-style") == Some("italic"), "em"),
                            (decoration.contains("underline"), "u"),
                            (decoration.contains("line-through"), "s"),
                        ] {
                            if on {
                                tags.push(name.into());
                                names.push(name.into());
                            }
                        }
                        (tags, names)
                    }
                    _ => (vec![], vec![]),
                };
                for e in &emit {
                    out.push_str(&format!("<{e}>"));
                }
                if !closers.is_empty() {
                    open.push((tag, closers));
                }
            }
        }
    }
    Some(out)
}

pub fn to_prosemirror(html: &str) -> Option<Value> {
    let mut b = Builder {
        stack: vec![("doc".into(), Map::new(), Vec::new())],
        block: None,
        marks: Vec::new(),
        misplaced: false,
        in_mention: false,
    };
    for token in tokenize(html)? {
        match token {
            Token::Text(t) => b.text(&t),
            Token::Open(tag, attrs) => {
                let plain = attrs.is_empty();
                let attr = |name: &str| attrs.iter().find(|(n, _)| n == name).map(|(_, v)| v.as_str());
                match tag.as_str() {
                    "p" => b.open_block("paragraph", block_attrs(&attrs)?),
                    "h1" | "h2" | "h3" => {
                        let mut a = block_attrs(&attrs)?;
                        a.insert("level".into(), json!(tag[1..].parse::<u8>().ok()?));
                        b.open_block("heading", a);
                    }
                    "pre" if plain => b.open_block("codeBlock", Map::new()),
                    "code" if b.block.as_ref().is_some_and(|x| x.0 == "codeBlock") => match attrs.as_slice() {
                        [] => {}
                        [(name, class)] if name == "class" => {
                            let language = class.strip_prefix("language-").filter(|l| !l.contains(' '))?;
                            b.block.as_mut()?.1.insert("language".into(), json!(language));
                        }
                        _ => return None,
                    },
                    "ol" if attrs.len() == 1 && attr("start").is_some() => {
                        let start: u32 = attr("start")?.trim().parse().ok()?;
                        b.close_block();
                        let a = Map::from_iter([("start".to_string(), json!(start))]);
                        b.stack.push(("orderedList".into(), a, Vec::new()));
                    }
                    "div" if plain => {}
                    "div" if attr("data-type") == Some("block-math") && attrs.len() == 2 => {
                        let latex = attr("data-latex")?;
                        b.close_block();
                        let top = b.stack.last_mut()?;
                        if holds_no_blocks(&top.0) {
                            return None;
                        }
                        top.2.push(json!({"type": "blockMath", "attrs": {"latex": latex}}));
                    }
                    "span" if attr("data-type") == Some("inline-math") && attrs.len() == 2 => {
                        let latex = attr("data-latex")?.to_string();
                        b.push_inline(json!({"type": "inlineMath", "attrs": {"latex": latex}}));
                        b.marks.push((tag, Value::Null));
                    }
                    "span" if attr("data-mention").is_some() => {
                        for (name, _) in &attrs {
                            if !["class", "data-mention", "data-id", "data-label"].contains(&name.as_str()) {
                                return None;
                            }
                        }
                        let kind = attr("data-mention").filter(|k| !k.is_empty()).unwrap_or("section");
                        let node = json!({"type": "mention", "attrs": {"id": attr("data-id")?, "label": attr("data-label")?, "kind": kind}});
                        b.push_inline(node);
                        b.marks.push((tag, Value::Null));
                        b.in_mention = true;
                    }
                    "span" if plain || (attrs.len() == 1 && attr("class").is_some()) => {
                        b.marks.push((tag, Value::Null))
                    }
                    "ul" | "ol" | "li" | "blockquote" if plain => {
                        b.close_block();
                        let name = match tag.as_str() {
                            "ul" => "bulletList",
                            "ol" => "orderedList",
                            "li" => "listItem",
                            _ => "blockquote",
                        };
                        // OrderedList's `start` defaults to 1, which TipTap writes into the node.
                        let attrs = if name == "orderedList" {
                            Map::from_iter([("start".to_string(), json!(1))])
                        } else {
                            Map::new()
                        };
                        b.stack.push((name.into(), attrs, Vec::new()));
                    }
                    "table" if plain => b.open_container("table", Map::new()),
                    "thead" | "tbody" | "tfoot" if plain && b.stack.last()?.0 == "table" => {}
                    "tr" if plain && b.stack.last()?.0 == "table" => b.open_container("tableRow", Map::new()),
                    "td" | "th" if b.stack.last()?.0 == "tableRow" => {
                        let mut span = Map::from_iter([("colspan".into(), json!(1)), ("rowspan".into(), json!(1))]);
                        for (name, value) in &attrs {
                            let n: u32 = value.trim().parse().ok().filter(|n| *n > 0)?;
                            match name.as_str() {
                                "colspan" | "rowspan" => span.insert(name.clone(), json!(n)),
                                _ => return None,
                            };
                        }
                        b.open_container(if tag == "th" { "tableHeader" } else { "tableCell" }, span);
                    }
                    // TipTap's Image: `img[src]`, a `data:` source refused (`allowBase64` is off), a
                    // block of its own; attributes it does not keep are not kept here either.
                    "img" => {
                        let attr = |name: &str| attrs.iter().find(|(n, _)| n == name).map(|(_, v)| v.clone());
                        let src = attr("src")
                            .filter(|s| !s.is_empty() && !s.trim_start().to_lowercase().starts_with("data:"));
                        if let Some(src) = src {
                            let mut a = Map::new();
                            a.insert("src".into(), json!(src));
                            for key in ["alt", "title"] {
                                if let Some(v) = attr(key) {
                                    a.insert(key.into(), json!(v));
                                }
                            }
                            for key in ["width", "height"] {
                                if let Some(n) = attr(key).and_then(|v| v.trim().parse::<i64>().ok()) {
                                    a.insert(key.into(), json!(n));
                                }
                            }
                            b.close_block();
                            let top = b.stack.last_mut()?;
                            if holds_no_blocks(&top.0) {
                                return None;
                            }
                            top.2.push(node("image", a, Vec::new()));
                        }
                    }
                    "br" if plain => b.push_inline(json!({"type": "hardBreak"})),
                    "hr" if plain => {
                        b.close_block();
                        let top = b.stack.last_mut()?;
                        if holds_no_blocks(&top.0) {
                            return None;
                        }
                        top.2.push(json!({"type": "horizontalRule"}));
                    }
                    // TipTap's Link parses `a[href]` only; an anchor without one keeps its text.
                    "a" if plain => b.marks.push((tag, Value::Null)),
                    _ => {
                        let mark = mark_for(&tag, &attrs)??;
                        b.marks.push((tag, mark))
                    }
                }
            }
            Token::Close(tag) => match tag.as_str() {
                "p" | "h1" | "h2" | "h3" | "pre" => b.close_block(),
                "code" if b.block.as_ref().is_some_and(|x| x.0 == "codeBlock") => {}
                "ul" | "ol" | "li" | "blockquote" => {
                    b.close_block();
                    let (name, attrs, content) = b.stack.pop()?;
                    if b.stack.is_empty() {
                        return None;
                    }
                    b.stack.last_mut()?.2.push(node(&name, attrs, content));
                }
                "table" => b.close_container("table")?,
                "tr" => b.close_container("tableRow")?,
                "td" => b.close_container("tableCell")?,
                "th" => b.close_container("tableHeader")?,
                "thead" | "tbody" | "tfoot" => b.close_block(),
                "br" | "hr" | "img" | "div" => {}
                _ => {
                    if tag == "span" {
                        b.in_mention = false;
                    }
                    let at = b.marks.iter().rposition(|m| m.0 == tag)?;
                    b.marks.remove(at);
                }
            },
        }
    }
    b.close_block();
    if b.stack.len() != 1 || b.misplaced {
        return None;
    }
    let (_, _, content) = b.stack.pop()?;
    Some(json!({"type": "doc", "content": content}))
}

#[cfg(test)]
mod tests {
    #[test]
    fn an_anchor_without_href_keeps_its_text_as_tiptap_does() {
        let doc = super::to_prosemirror("<p>and <b><a>a link</a></b>.</p>").expect("seeds");
        assert_eq!(
            doc["content"][0]["content"],
            serde_json::json!([
                {"type": "text", "text": "and "},
                {"type": "text", "text": "a link", "marks": [{"type": "bold"}]},
                {"type": "text", "text": "."}
            ])
        );
    }
    use super::*;

    #[test]
    fn a_template_seeds_as_tiptap_would() {
        let html = "<h1>Thesis title</h1><p><em>Author · Institution</em></p><h2>Abstract</h2><p>One &amp; two</p><ul><li>Point</li><li><p>Para</p></li></ul><p>Line<br>break</p>";
        assert_eq!(
            to_prosemirror(html),
            Some(json!({"type": "doc", "content": [
                {"type": "heading", "attrs": {"level": 1}, "content": [{"type": "text", "text": "Thesis title"}]},
                {"type": "paragraph", "content": [{"type": "text", "text": "Author · Institution", "marks": [{"type": "italic"}]}]},
                {"type": "heading", "attrs": {"level": 2}, "content": [{"type": "text", "text": "Abstract"}]},
                {"type": "paragraph", "content": [{"type": "text", "text": "One & two"}]},
                {"type": "bulletList", "content": [
                    {"type": "listItem", "content": [{"type": "paragraph", "content": [{"type": "text", "text": "Point"}]}]},
                    {"type": "listItem", "content": [{"type": "paragraph", "content": [{"type": "text", "text": "Para"}]}]}
                ]},
                {"type": "paragraph", "content": [{"type": "text", "text": "Line"}, {"type": "hardBreak"}, {"type": "text", "text": "break"}]}
            ]}))
        );
    }

    #[test]
    fn html_seeds_as_tiptaps_own_parser_reads_it() {
        use crate::doc::as_stored;
        let cases: Map<String, Value> =
            serde_json::from_str(include_str!("seed_cases.json")).expect("cases from qa/seed-cases.mjs");
        for (name, case) in cases {
            let html = case["html"].as_str().expect("html");
            let seeded = to_prosemirror(html).unwrap_or_else(|| panic!("{name}: refused"));
            assert_eq!(as_stored(seeded), as_stored(case["json"].clone()), "{name}");
        }
    }

    #[test]
    fn anything_it_cannot_map_exactly_is_refused() {
        assert_eq!(to_prosemirror("<p style=\"color:red\">x</p>"), None);
        // TipTap would seed these, but losing something: a heading below level 3, a
        // colour that is not hex, a highlight whose background is not its colour.
        assert_eq!(to_prosemirror("<h4>x</h4>"), None);
        assert_eq!(
            to_prosemirror("<p><mark data-color=\"#fde68a\" style=\"background-color: red\">x</mark></p>"),
            None
        );
        assert_eq!(to_prosemirror("<p><span style=\"color: red\">x</span></p>"), None);
        assert_eq!(to_prosemirror("<p style=\"text-align: start\">x</p>"), None);
        assert_eq!(to_prosemirror("<p><span style=\"font-family: 'Times New Roman'\">x</span></p>"), None);
        assert_eq!(to_prosemirror("<table><tr><td style=\"width:4em\">x</td></tr></table>"), None);
        assert_eq!(to_prosemirror("<table><caption>c</caption><tr><td>x</td></tr></table>"), None);
        assert_eq!(to_prosemirror("<table><tr>stray<td>x</td></tr></table>"), None);
        assert_eq!(to_prosemirror("<table><tr><td>unclosed</tr></table>"), None);
        assert_eq!(to_prosemirror("<p><a href=\"javascript:alert(1)\">x</a></p>"), None);
    }
}
