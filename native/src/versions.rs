//! Version history (`versionHistory.js` and `VersionHistoryDialog.jsx`): the
//! last few distinct snapshots of a document, newest first, kept on this
//! machine. The web keeps its ring in WebView storage, which this app cannot
//! read, so the native ring is a file per document in the app's data folder,
//! in the same entry shape plus the exact ProseMirror body, so a restore puts
//! back tables and math the HTML mirror flattens.

use crate::ui::Pressable;
use std::path::Path;
use std::sync::LazyLock;

use regex::Regex;
use rune::{El, col, row, text};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::app::App;
use crate::theme::Theme;
use crate::ui;

const MAX_VERSIONS: usize = 25;
const MIN_GAP_MS: i64 = 60_000;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Version {
    pub id: String,
    /// Milliseconds since the Unix epoch, as `Date.now()`.
    pub at: i64,
    pub words: usize,
    pub excerpt: String,
    pub html: String,
    /// The body as ProseMirror JSON; what a restore writes back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub doc: Option<Value>,
}

static TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<[^>]+>").expect("tag"));
static SPACE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s+").expect("space"));

/// `words`: whitespace-separated words of the HTML's text.
pub fn words(html: &str) -> usize {
    TAG.replace_all(html, " ").split_whitespace().count()
}

/// `excerpt`: the first 220 characters of the text, whitespace collapsed.
pub fn excerpt(html: &str) -> String {
    let text = TAG.replace_all(html, " ");
    SPACE.replace_all(&text, " ").trim().chars().take(220).collect()
}

/// `recordVersion`: a new newest entry unless the HTML is empty, or (when not forced) the
/// same as the newest or less than a minute after it. True when the list changed.
pub fn record(list: &mut Vec<Version>, html: &str, doc: Option<&Value>, now: i64, force: bool) -> bool {
    if html.trim().is_empty() {
        return false;
    }
    if !force
        && let Some(last) = list.first()
        && (last.html == html || now - last.at < MIN_GAP_MS)
    {
        return false;
    }
    let salt = crate::local::salt(now, 5);
    list.insert(
        0,
        Version {
            id: format!("v{now}-{salt}"),
            at: now,
            words: words(html),
            excerpt: excerpt(html),
            html: html.to_string(),
            doc: doc.cloned(),
        },
    );
    list.truncate(MAX_VERSIONS);
    true
}

/// `listVersions`: unreadable or malformed history is no history.
pub fn load(dir: &Path, id: &str) -> Vec<Version> {
    crate::local::load::<Version>(dir, "versions", id).into_iter().filter(|v| v.at > 0).collect()
}

pub fn persist(app: &App, id: String, list: Vec<Version>) {
    crate::local::persist(app, "versions", "Version history", id, list);
}

/// `versionTime`: "Dec 19, 04:32 AM", in local time.
pub fn time_label(at: i64) -> String {
    use chrono::TimeZone;
    chrono::Local
        .timestamp_millis_opt(at)
        .single()
        .map(|t| t.format("%b %-d, %I:%M %p").to_string())
        .unwrap_or_default()
}

fn thousands(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

pub fn view(t: &Theme, list: &[Version], selected: Option<&str>) -> El {
    let current = selected.and_then(|id| list.iter().position(|v| v.id == id)).or((!list.is_empty()).then_some(0));
    let mut items = col()
        .key("version-list")
        .role("listbox")
        .label("Saved versions")
        .w(220.0)
        .gap(4.0)
        .child(ui::button(t, "version-save", "Save version", |app, _| crate::editor::save_version_now(app)));
    if list.is_empty() {
        items = items.child(
            text("No versions yet. Versions are saved as you write.")
                .key("version-empty")
                .font(ui::SMALL)
                .color(t.text3)
                .wrap(),
        );
    }
    for (i, v) in list.iter().enumerate() {
        let on = Some(i) == current;
        let id = v.id.clone();
        let mut item = col()
            .key(format!("version-{i}"))
            .role("option")
            .label(time_label(v.at))
            .checked(on)
            .focusable(true)
            .w_full()
            .gap(2.0)
            .padding(8.0)
            .radius(4.0)
            .hover(t.hover)
            .focus_ring(2.0, 1.0, t.focus)
            .pressable_app(move |app: &mut App| {
                if let crate::dialogs::Dialog::Versions { selected } = &mut app.dialog {
                    *selected = Some(id.clone());
                }
            })
            .child(text(time_label(v.at)).font(ui::LABEL).color(t.text1).a11y_hidden())
            .child(text(format!("{} words", thousands(v.words))).font(ui::SMALL).color(t.text3).a11y_hidden());
        if on {
            item = item.fill(t.active);
        }
        items = items.child(item);
    }
    let preview = match current.and_then(|i| list.get(i).map(|v| (i, v))) {
        Some((i, v)) => col()
            .key("version-preview")
            .grow(1.0)
            .min_w(0.0)
            .gap(10.0)
            .child(
                row()
                    .gap(12.0)
                    .child(text(time_label(v.at)).font(ui::SMALL).color(t.text2))
                    .child(text(format!("{} words", thousands(v.words))).font(ui::SMALL).color(t.text3)),
            )
            .child(
                text(if v.excerpt.is_empty() {
                    "This version is empty.".to_string()
                } else {
                    format!("{}…", v.excerpt)
                })
                .font(ui::BODY)
                .color(t.text1)
                .wrap()
                .selectable(true),
            )
            .child(row().child(ui::primary(t, "version-restore", "Restore this version", move |app, tx| {
                crate::editor::restore_version(app, i, tx)
            }))),
        None => col().grow(1.0).child(text("Save a version to see a preview here.").font(ui::SMALL).color(t.text3)),
    };
    col().w_full().gap(12.0).child(row().w_full().gap(16.0).child(items).child(preview)).child(
        text("Versions are stored on this computer and do not include chats.").font(ui::SMALL).color(t.text3).wrap(),
    )
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn versions_are_recorded_as_record_version_keeps_them() {
        let mut list = Vec::new();
        assert!(!record(&mut list, "  ", None, 1_000, true), "an empty document is never a version");
        assert!(record(&mut list, "<p>One two</p>", Some(&json!({"type": "doc"})), 1_000, false));
        assert!(!record(&mut list, "<p>One two</p>", None, 200_000, false), "the same content again");
        assert!(!record(&mut list, "<p>One two three</p>", None, 30_000, false), "within a minute");
        assert!(record(&mut list, "<p>One two three</p>", None, 30_000, true), "unless forced");
        assert!(record(&mut list, "<p>Four</p>", None, 100_000, false));
        assert_eq!(list.iter().map(|v| v.words).collect::<Vec<_>>(), [1, 3, 2]);
        assert_eq!(list[2].doc, Some(json!({"type": "doc"})));
        for i in 0..40 {
            record(&mut list, &format!("<p>{i}</p>"), None, 200_000 + i * 60_000, false);
        }
        assert_eq!(list.len(), MAX_VERSIONS);
        assert_ne!(list[0].id, list[1].id);
    }

    #[test]
    fn words_and_excerpts_read_the_html_text() {
        assert_eq!(words("<h1>Tides</h1><p>The  band<br>follows</p>"), 4);
        assert_eq!(excerpt("<h1>Tides</h1>\n<p>The  band</p>"), "Tides The band");
        assert_eq!(excerpt(&format!("<p>{}</p>", "é".repeat(300))).chars().count(), 220);
        assert_eq!(thousands(1234567), "1,234,567");
    }

    #[test]
    fn the_ring_survives_a_round_trip_through_its_file() {
        let dir = tempfile::tempdir().expect("dir");
        let mut list = Vec::new();
        record(&mut list, "<p>Kept</p>", Some(&json!({"type": "doc", "content": []})), 5_000, true);
        crate::local::store(dir.path(), "versions", "d1", &list).expect("store");
        assert_eq!(load(dir.path(), "d1"), list);
    }
}
