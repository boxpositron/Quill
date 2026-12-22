use serde_json::{Map, Value, json};
use yrs::types::text::YChange;
use yrs::types::xml::{XmlDeltaPrelim, XmlIn};
use yrs::types::{Attrs, Delta};
use yrs::{
    Any, In, Out, ReadTxn, Text, TransactionMut, Xml, XmlElementPrelim, XmlElementRef, XmlFragment, XmlFragmentRef,
    XmlOut, XmlTextRef,
};

use super::json::{any_to_json, json_to_any};

/// Writes ProseMirror nodes into `parent` at `index` as y-prosemirror's
/// `createTypeFromElementNode` does: null attrs are skipped and each run of
/// text nodes becomes one `XmlText`. `mark_key` names a mark's attribute
/// (y-prosemirror adds a hash for marks that may overlap).
pub fn insert_nodes<F: XmlFragment>(
    txn: &mut TransactionMut,
    parent: &F,
    index: u32,
    nodes: &[Value],
    mark_key: &dyn Fn(&Value) -> String,
) {
    let mut at = index;
    let mut runs: Vec<Delta<In>> = Vec::new();
    let flush = |txn: &mut TransactionMut, runs: &mut Vec<Delta<In>>, at: &mut u32| {
        if !runs.is_empty() {
            parent.insert(
                txn,
                *at,
                XmlIn::from(XmlDeltaPrelim { attributes: Default::default(), delta: std::mem::take(runs) }),
            );
            *at += 1;
        }
    };
    for node in nodes {
        if node["type"] == "text" {
            let mut attrs = Attrs::new();
            for mark in node["marks"].as_array().into_iter().flatten() {
                attrs.insert(mark_key(mark).into(), json_to_any(mark.get("attrs").unwrap_or(&json!({}))));
            }
            runs.push(Delta::Inserted(
                In::Any(Any::from(node["text"].as_str().unwrap_or_default())),
                Some(Box::new(attrs)),
            ));
            continue;
        }
        flush(txn, &mut runs, &mut at);
        let element = parent.insert(txn, at, XmlElementPrelim::empty(node["type"].as_str().unwrap_or("paragraph")));
        for (key, value) in node["attrs"].as_object().into_iter().flatten() {
            if !value.is_null() {
                element.insert_attribute(txn, key.as_str(), json_to_any(value));
            }
        }
        insert_nodes(txn, &element, 0, node["content"].as_array().map(Vec::as_slice).unwrap_or_default(), mark_key);
        at += 1;
    }
    flush(txn, &mut runs, &mut at);
}

pub fn mark_type(mark: &Value) -> String {
    mark["type"].as_str().unwrap_or_default().to_string()
}

pub fn fragment_to_json<T: ReadTxn>(txn: &T, fragment: &XmlFragmentRef) -> Value {
    json!({ "type": "doc", "content": children_to_json(txn, fragment) })
}

pub fn element_to_json<T: ReadTxn>(txn: &T, element: &XmlElementRef) -> Value {
    let mut node = Map::new();
    node.insert("type".into(), Value::String(element.tag().to_string()));
    let attrs = element_attrs(txn, element);
    if !attrs.is_empty() {
        node.insert("attrs".into(), Value::Object(attrs));
    }
    let content = children_to_json(txn, element);
    if !content.is_empty() {
        node.insert("content".into(), Value::Array(content));
    }
    Value::Object(node)
}

pub fn element_attrs<T: ReadTxn>(txn: &T, element: &XmlElementRef) -> Map<String, Value> {
    let mut attrs: Vec<(String, Value)> =
        element.attributes(txn).map(|(key, value)| (key.to_string(), out_to_json(&value))).collect();
    attrs.sort_by(|a, b| a.0.cmp(&b.0));
    attrs.into_iter().collect()
}

fn children_to_json<T: ReadTxn, F: XmlFragment>(txn: &T, parent: &F) -> Vec<Value> {
    let mut out = Vec::new();
    for child in parent.children(txn) {
        match child {
            XmlOut::Element(element) => out.push(element_to_json(txn, &element)),
            XmlOut::Text(text) => out.extend(text_to_json(txn, &text)),
            XmlOut::Fragment(_) => {}
        }
    }
    out
}

/// The web schema's marks in rank order, the order ProseMirror lists a node's marks in
/// (TipTap's Superscript and Subscript, which the web adds later, follow Highlight).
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

/// One `{"type":"text"}` node per formatting run, marks in the schema's order.
pub fn text_to_json<T: ReadTxn>(txn: &T, text: &XmlTextRef) -> Vec<Value> {
    text.diff(txn, YChange::identity)
        .into_iter()
        .filter_map(|run| {
            let Out::Any(Any::String(s)) = run.insert else { return None };
            let mut node = Map::new();
            node.insert("type".into(), Value::String("text".into()));
            node.insert("text".into(), Value::String(s.to_string()));
            let marks = marks_to_json(run.attributes.as_deref());
            if !marks.is_empty() {
                node.insert("marks".into(), Value::Array(marks));
            }
            Some(Value::Object(node))
        })
        .collect()
}

fn marks_to_json(attrs: Option<&Attrs>) -> Vec<Value> {
    let Some(attrs) = attrs else { return Vec::new() };
    let mut keys: Vec<&str> = attrs.keys().map(|k| k.as_ref()).collect();
    keys.sort_unstable_by_key(|k| (MARK_RANK.iter().position(|m| *m == mark_name(k)).unwrap_or(MARK_RANK.len()), *k));
    keys.into_iter()
        .map(|key| {
            let mut mark = Map::new();
            mark.insert("type".into(), Value::String(mark_name(key).into()));
            if let Some(value) = attrs.get(key) {
                let value = any_to_json(value);
                if value.as_object().is_some_and(|o| !o.is_empty()) {
                    mark.insert("attrs".into(), value);
                }
            }
            Value::Object(mark)
        })
        .collect()
}

/// y-prosemirror keys overlapping marks as `name--<8 base64 chars>`.
pub fn mark_name(key: &str) -> &str {
    match key.rsplit_once("--") {
        Some((name, hash))
            if hash.len() == 8
                && hash.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'+' || b == b'/' || b == b'=') =>
        {
            name
        }
        _ => key,
    }
}

pub fn out_to_json(value: &Out) -> Value {
    match value {
        Out::Any(any) => any_to_json(any),
        _ => Value::Null,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hashed_overlapping_mark_keys_name_the_mark() {
        assert_eq!(mark_name("comment--Ab12+/=Z"), "comment");
        assert_eq!(mark_name("bold"), "bold");
        assert_eq!(mark_name("text--style"), "text--style");
    }
}
