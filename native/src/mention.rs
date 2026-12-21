//! What `@` offers and how it narrows: the sections of the open document and
//! other documents (`mentionSources` in Editor.jsx), filtered as
//! `filterMentions` in writerMention.js does.

use crate::ui::Pressable;
use std::ops::Range;

use quill_core::documents::Document;
use rune::{El, Tx, col, row, text};
use serde_json::{Value, json};

use crate::app::App;
use crate::theme::Theme;
use crate::ui;

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub id: String,
    pub label: String,
    pub kind: &'static str,
    pub hint: String,
}

impl Item {
    /// The `mention` node the picker inserts.
    pub fn node(&self) -> Value {
        json!({ "type": "mention", "attrs": { "id": self.id, "label": self.label, "kind": self.kind } })
    }
}

/// Headings H1 to H3 as `collectHeadings` lists them, then up to 40 other documents.
pub fn sources<'a>(headings: impl Iterator<Item = (u8, String)>, docs: &'a [Document], open: &'a str) -> Vec<Item> {
    let sections = headings.filter(|(level, _)| *level <= 3).enumerate().map(|(i, (level, text))| Item {
        id: format!("section-{i}"),
        label: if text.is_empty() { "Untitled section".into() } else { text },
        kind: "section",
        hint: format!("H{level}"),
    });
    let files = docs.iter().filter(|d| d.id != open).take(40).map(|d| Item {
        id: d.id.clone(),
        label: if d.title.is_empty() { "Untitled document".into() } else { d.title.clone() },
        kind: "file",
        hint: d.collections.first().cloned().unwrap_or_else(|| "File".into()),
    });
    sections.chain(files).collect()
}

/// Case-insensitive on the label, then on the kind ("sec", "file"); at most 8.
pub fn filter(items: &[Item], query: &str) -> Vec<Item> {
    let needle = query.trim().to_lowercase();
    items
        .iter()
        .filter(|item| {
            needle.is_empty() || item.label.to_lowercase().contains(&needle) || item.kind.starts_with(&needle)
        })
        .take(8)
        .cloned()
        .collect()
}

/// The `@query` ending `before`, as the character range of `@` through the end and
/// the query. The `@` starts the text or follows whitespace. In the writer the query
/// has no spaces (the Suggestion plugin's default); in the composer it may hold
/// letters, digits, spaces, `_` and `-`.
pub fn query(before: &str, spaces: bool) -> Option<(Range<usize>, String)> {
    let chars: Vec<char> = before.chars().collect();
    let at = chars.iter().rposition(|&c| c == '@')?;
    if at > 0 && !chars[at - 1].is_whitespace() {
        return None;
    }
    let query: String = chars[at + 1..].iter().collect();
    let fits = if spaces {
        query.chars().all(|c| c.is_alphanumeric() || " _-".contains(c))
    } else {
        !query.chars().any(char::is_whitespace)
    };
    fits.then_some((at..chars.len(), query))
}

/// The picker's rows, the active one marked (`MentionMenu`, and `.chat-mention` in
/// the composer). Rows are keyed `{key}-row-{i}`.
pub fn menu(
    t: &Theme,
    key: &str,
    head: Option<&str>,
    foot: &str,
    items: &[Item],
    active: usize,
    pick: fn(&mut App, usize, &mut Tx),
) -> El {
    let mut list = col().key(format!("{key}-list")).role("listbox").label("Mention a section or file").gap(1.0);
    for (i, item) in items.iter().enumerate() {
        let mut option = row()
            .key(format!("{key}-row-{i}"))
            .role("option")
            .label(item.label.clone())
            .checked(i == active)
            .h(28.0)
            .px(8.0)
            .gap(8.0)
            .center_y()
            .radius(4.0)
            .hover(t.hover)
            .pressable(move |app: &mut App, tx| pick(app, i, tx))
            .child(text(item.label.clone()).font(ui::SMALL).color(t.text1).truncate().grow(1.0).a11y_hidden())
            .child(text(item.hint.clone()).font(ui::SMALL).color(t.text3).a11y_hidden());
        if i == active {
            option = option.fill(t.active);
        }
        list = list.child(option);
    }
    let mut menu =
        col().key(key.to_string()).w(280.0).padding(4.0).gap(4.0).fill(t.main).radius(8.0).border(1.0, t.border);
    if let Some(head) = head {
        menu = menu.child(text(head.to_string()).font(ui::SMALL).color(t.text3).px(8.0).pt(2.0));
    }
    menu.child(list).child(text(foot.to_string()).font(ui::SMALL).color(t.text3).px(8.0).pb(2.0).a11y_hidden())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_query_needs_an_at_sign_at_a_word_start() {
        assert_eq!(query("see @Tid", false), Some((4..8, "Tid".into())));
        assert_eq!(query("@", false), Some((0..1, String::new())));
        assert_eq!(query("mail@host", false), None);
        assert_eq!(query("see @two words", false), None);
        assert_eq!(query("see @two words", true), Some((4..14, "two words".into())));
        assert_eq!(query("see @a.b", true), None);
    }

    #[test]
    fn filtering_matches_label_then_kind_and_keeps_eight() {
        let item = |label: &str, kind| Item { id: label.into(), label: label.into(), kind, hint: String::new() };
        let items: Vec<Item> =
            (0..10).map(|i| item(&format!("Note {i}"), "file")).chain([item("Tides", "section")]).collect();
        assert_eq!(filter(&items, "").len(), 8);
        assert_eq!(filter(&items, " TID ").iter().map(|i| i.label.as_str()).collect::<Vec<_>>(), ["Tides"]);
        assert_eq!(filter(&items, "sec").len(), 1);
        assert_eq!(filter(&items, "fi").len(), 8);
    }
}
