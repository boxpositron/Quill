//! A targeted edit of a document's body at the Yjs level: find one passage of plain text and
//! replace it inside the text node that holds it, so the rest of the body (and the formatting
//! around the change) is untouched and the change is one small update.

use yrs::types::text::YChange;
use yrs::{Any, Out, ReadTxn, Text, Transact, XmlFragment, XmlOut, XmlTextRef};

use super::Failure;
use crate::doc::QuillDoc;

/// The longest passage presence points at, in characters.
const PASSAGE: usize = 80;

/// The start of `text`'s first line, short enough to be a presence passage.
pub fn opening(text: &str) -> String {
    text.lines().next().unwrap_or_default().trim().chars().take(PASSAGE).collect()
}

/// The end of `text`'s last line, short enough to be a presence passage.
fn closing(text: &str) -> String {
    let tail: Vec<char> = text.lines().last().unwrap_or_default().trim_end().chars().collect();
    tail[tail.len().saturating_sub(PASSAGE)..].iter().collect()
}

/// A text node's plain text: its runs without the formatting that spans them.
fn plain<T: ReadTxn>(txn: &T, text: &XmlTextRef) -> String {
    text.diff(txn, YChange::identity)
        .into_iter()
        .filter_map(|run| match run.insert {
            Out::Any(Any::String(s)) => Some(s.to_string()),
            _ => None,
        })
        .collect()
}

/// Every text node under `parent` in document order, each with its plain text.
fn text_nodes<T: ReadTxn, F: XmlFragment>(txn: &T, parent: &F, out: &mut Vec<(XmlTextRef, String)>) {
    for child in parent.children(txn) {
        match child {
            XmlOut::Text(text) => {
                let plain = plain(txn, &text);
                out.push((text, plain));
            }
            XmlOut::Element(element) => text_nodes(txn, &element, out),
            XmlOut::Fragment(_) => {}
        }
    }
}

/// The byte offsets where `needle` starts in `haystack`, overlapping occurrences included.
fn occurrences(haystack: &str, needle: &str) -> Vec<usize> {
    let mut found = Vec::new();
    let mut from = 0;
    while let Some(at) = haystack[from..].find(needle) {
        found.push(from + at);
        from += at + haystack[from + at..].chars().next().map_or(1, char::len_utf8);
    }
    found
}

/// Replaces the one occurrence of `find` in the body's plain text with `replace`, inside the text
/// node that holds it. The replacement is inserted at the end of the passage it replaces, so it
/// takes the formatting the passage had, and the old text is then removed. Returns a short
/// passage of the document where the change landed. Refuses, changing nothing, when `find` is
/// empty, absent, ambiguous or spans more than one paragraph.
pub fn replace_once(doc: &QuillDoc, find: &str, replace: &str) -> Result<String, Failure> {
    if find.is_empty() {
        return Err("`find` is empty: give the exact text to replace.".into());
    }
    let mut nodes = Vec::new();
    text_nodes(&doc.doc().transact(), doc.fragment(), &mut nodes);
    let joined = nodes.iter().map(|(_, text)| text.as_str()).collect::<Vec<_>>().join("\n");
    let at = match occurrences(&joined, find).as_slice() {
        [] => {
            return Err("`find` does not occur in the document. It must match the document's plain text exactly, \
                        without Markdown markers such as ** or #. Read the document again and copy the passage. \
                        Nothing was written."
                .into());
        }
        [at] => *at,
        many => {
            return Err(format!(
                "`find` occurs {} times in the document. Include more of the text around it so it matches exactly \
                 once, or use write_document. Nothing was written.",
                many.len()
            )
            .into());
        }
    };

    let mut start = 0;
    for (text, plain) in &nodes {
        let end = start + plain.len();
        if at >= start && at + find.len() <= end {
            let offset = at - start;
            if find != replace {
                let units = |s: &str| u32::try_from(s.encode_utf16().count()).unwrap_or(u32::MAX);
                let begin = units(&plain[..offset]);
                let mut txn = doc.doc().transact_mut();
                text.insert(&mut txn, begin + units(find), replace);
                text.remove_range(&mut txn, begin, units(find));
            }
            let (before, after) = (&plain[..offset], &plain[offset + find.len()..]);
            return Ok([opening(replace), closing(before), opening(after)]
                .into_iter()
                .find(|passage| !passage.is_empty())
                .unwrap_or_default());
        }
        start = end + 1;
    }
    Err("`find` runs across more than one paragraph or block. Use a smaller `find` inside one paragraph, or use \
         write_document. Nothing was written."
        .into())
}
