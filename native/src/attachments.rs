//! Chat attachments as `attachments.js` and the desktop picker in ChatPanel.jsx
//! shape them: a converted file is cut to its first 12,000 characters with its
//! whole heading outline kept, the turn's files share one 12,000 character
//! budget, and each is quoted into the prompt the provider reads. Lengths are
//! UTF-16 units, as JavaScript counts them.

use std::sync::LazyLock;

use regex::Regex;

pub const OUTLINE_START: &str = "=== QUILL DOCUMENT OUTLINE START ===";
pub const OUTLINE_END: &str = "=== QUILL DOCUMENT OUTLINE END ===";
const MAX_TOTAL_ATTACHMENT_CHARS: usize = 12000;
const MIN_BODY_CHARS: usize = 1200;
const MAX_OUTLINE_CHARS: usize = 10000;
/// `MAX_ATTACHMENT_CHARS` and `MAX_ATTACHMENTS` in ChatPanel.jsx.
pub const MAX_ATTACHMENT_CHARS: usize = 12000;
pub const MAX_ATTACHMENTS: usize = 5;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Attachment {
    pub name: String,
    /// The converted Markdown's length, which the chip shows as a size.
    pub size: usize,
    /// Empty for a file that could not be read.
    pub text: String,
    pub outline: String,
    pub truncated: bool,
    pub error: Option<String>,
}

impl Attachment {
    /// A file MarkItDown converted, as `pickDocument` keeps it.
    pub fn picked(name: String, markdown: &str) -> Attachment {
        let size = len16(markdown);
        Attachment {
            name,
            size,
            text: head16(markdown, MAX_ATTACHMENT_CHARS),
            outline: extract_outline(markdown, MAX_OUTLINE_CHARS),
            truncated: size > MAX_ATTACHMENT_CHARS,
            error: None,
        }
    }

    pub fn failed(name: String, error: String) -> Attachment {
        Attachment { name, error: Some(error), ..Attachment::default() }
    }

    fn readable(&self) -> bool {
        !self.text.is_empty() && self.error.is_none()
    }
}

fn len16(s: &str) -> usize {
    s.encode_utf16().count()
}

/// `s.slice(0, n)`.
fn head16(s: &str, n: usize) -> String {
    let units: Vec<u16> = s.encode_utf16().take(n).collect();
    String::from_utf16_lossy(&units)
}

fn marker_cost() -> usize {
    len16(OUTLINE_START) + len16(OUTLINE_END) + 2
}

static FENCE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s{0,3}(?:```|~~~)").expect("fence"));
static HEADING: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\s{0,3}(#{1,6})\s+([^\r\n\x{2028}\x{2029}]+?)\s*#*\s*$").expect("heading"));
static IMAGE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"!\[[^\]]*\]\([^)]*\)").expect("image"));
static EMPHASIS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\*\*|__").expect("emphasis"));
static SPACES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s+").expect("spaces"));

/// `extractMarkdownOutline`: every heading outside code fences, emphasis and images removed.
pub fn extract_outline(markdown: &str, limit: usize) -> String {
    let mut lines = Vec::new();
    let mut fenced = false;
    let mut raws = markdown.split('\n').peekable();
    while let Some(raw) = raws.next() {
        let raw = if raws.peek().is_some() { raw.strip_suffix('\r').unwrap_or(raw) } else { raw };
        if FENCE.is_match(raw) {
            fenced = !fenced;
            continue;
        }
        if fenced {
            continue;
        }
        let Some(m) = HEADING.captures(raw) else { continue };
        let text = IMAGE.replace_all(&m[2], "");
        let text = EMPHASIS.replace_all(&text, "");
        let text = SPACES.replace_all(&text, " ");
        let text = text.trim();
        if !text.is_empty() {
            lines.push(format!("{} {text}", &m[1]));
        }
    }
    let outline = lines.join("\n");
    if len16(&outline) <= limit { outline } else { clip_outline(&outline, limit) }
}

fn clip_outline(outline: &str, limit: usize) -> String {
    if len16(outline) <= limit {
        return outline.to_string();
    }
    let suffix = "\n... (outline truncated)";
    let clipped = head16(outline, limit.saturating_sub(len16(suffix)));
    let kept = match clipped.rfind('\n') {
        Some(at) if at > 0 => &clipped[..at],
        _ => &clipped,
    };
    format!("{kept}{suffix}")
}

/// `budgetAttachments`: each readable file gets an equal share of the turn's budget,
/// its outline (when the body is cut) counted inside that share.
pub fn budget(list: &[Attachment]) -> Vec<Attachment> {
    let usable = list.iter().filter(|a| a.readable()).count();
    let share = MIN_BODY_CHARS.max(MAX_TOTAL_ATTACHMENT_CHARS / usable.max(1));
    let body_limit = |cost: usize| MIN_BODY_CHARS.max(share.saturating_sub(cost));
    let cost_of = |outline: &str| if outline.is_empty() { 0 } else { len16(outline) + marker_cost() };
    list.iter()
        .map(|a| {
            if !a.readable() {
                return a.clone();
            }
            let mut truncated = a.truncated;
            let mut outline = if truncated { a.outline.clone() } else { String::new() };
            let mut body = body_limit(cost_of(&outline));
            if len16(&a.text) > body {
                truncated = true;
                if outline.is_empty() && !a.outline.is_empty() {
                    outline = a.outline.clone();
                    body = body_limit(cost_of(&outline));
                }
            }
            if !outline.is_empty() {
                let max_outline = share.saturating_sub(MIN_BODY_CHARS + marker_cost());
                if len16(&outline) > max_outline {
                    outline = if max_outline > 0 { clip_outline(&outline, max_outline) } else { String::new() };
                    body = body_limit(cost_of(&outline));
                }
            }
            let text = if len16(&a.text) > body { head16(&a.text, body) } else { a.text.clone() };
            Attachment { text, outline, truncated, ..a.clone() }
        })
        .collect()
}

/// `attachmentPrompt`: how the files are quoted into the prompt the model reads.
pub fn prompt(list: &[Attachment]) -> String {
    budget(list)
        .iter()
        .map(|a| {
            if let Some(error) = a.error.as_deref().filter(|e| !e.is_empty()) {
                return format!("Attached file: {} (could not be read: {error})", a.name);
            }
            let has_outline = a.truncated && !a.outline.is_empty();
            let suffix = match (a.truncated, has_outline) {
                (true, true) => " (body truncated to fit the context budget; full heading outline included below)",
                (true, false) => " (body truncated to fit the context budget)",
                _ => "",
            };
            let mut parts = vec![format!("Attached file: {}{suffix}", a.name), String::new()];
            if has_outline {
                parts.extend([OUTLINE_START.to_string(), a.outline.clone(), OUTLINE_END.to_string(), String::new()]);
            }
            parts.extend([a.text.clone(), String::new(), format!("--- end of {} ---", a.name)]);
            parts.join("\n")
        })
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// `formatBytes` in ChatPanel.jsx.
pub fn format_bytes(bytes: usize) -> String {
    match bytes {
        0 => String::new(),
        b if b < 1024 => format!("{b} B"),
        b if b < 1024 * 1024 => format!("{} KB", (b as f64 / 1024.0).round()),
        b => format!("{:.1} MB", b as f64 / (1024.0 * 1024.0)),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;

    /// Written by `native/qa/attachment-cases.mjs` from the web app's own attachments.js.
    fn cases() -> Value {
        serde_json::from_str(include_str!("attachment_cases.json")).unwrap_or(Value::Null)
    }

    #[test]
    fn outlines_match_the_web_extractor() {
        let c = cases();
        let markdown = c["markdown"].as_object().expect("samples");
        assert!(!markdown.is_empty());
        for (name, md) in markdown {
            let md = md.as_str().unwrap_or_default();
            assert_eq!(
                extract_outline(md, MAX_OUTLINE_CHARS),
                c["outlines"][name].as_str().unwrap_or_default(),
                "{name}"
            );
            let p = Attachment::picked(name.clone(), md);
            let want = &c["sizes"][name];
            assert_eq!(
                (p.size, len16(&p.text), p.truncated),
                (
                    want["size"].as_u64().unwrap_or(0) as usize,
                    want["text"].as_u64().unwrap_or(0) as usize,
                    want["truncated"] == true
                ),
                "{name}"
            );
        }
    }

    #[test]
    fn prompts_match_the_web_quoting_byte_for_byte() {
        let c = cases();
        let lists = c["lists"].as_object().expect("lists");
        assert!(!lists.is_empty());
        for (name, list) in lists {
            let built: Vec<Attachment> = list
                .as_array()
                .into_iter()
                .flatten()
                .map(|entry| {
                    let file = entry[0].as_str().unwrap_or_default().to_string();
                    match entry[1].as_str() {
                        Some(sample) => Attachment::picked(file, c["markdown"][sample].as_str().unwrap_or_default()),
                        None => Attachment::failed(file, entry[2].as_str().unwrap_or_default().to_string()),
                    }
                })
                .collect();
            assert_eq!(prompt(&built), c["prompts"][name].as_str().unwrap_or_default(), "{name}");
        }
    }

    #[test]
    fn sizes_read_as_the_chip_shows_them() {
        assert_eq!(format_bytes(0), "");
        assert_eq!(format_bytes(900), "900 B");
        assert_eq!(format_bytes(1536), "2 KB");
        assert_eq!(format_bytes(5 * 1024 * 1024 + 300_000), "5.3 MB");
    }
}
