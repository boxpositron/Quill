//! The review: every passage that changed since another writer started on this document,
//! as a word diff. Their changes are kept, or undone (the last batch or all of them)
//! through a Yjs undo of only their operations, so the writer's own edits made meanwhile
//! stay. The undo is stored like any edit, after the draft is kept as a version.

use std::ops::Range;

use rune::{Color, El, Span, Tx, col, row, text};
use serde_json::{Value, json};

use super::diff::{self, Op};
use crate::app::App;
use crate::editor::{Body, DocView};
use crate::ui;

#[derive(Clone, Debug, PartialEq)]
pub struct Hunk {
    /// The blocks of the body before the agent started that this replaces.
    pub old: Range<usize>,
    /// The blocks of the current body that stand in their place.
    pub new: Range<usize>,
    pub before: String,
    pub after: String,
}

fn body(app: &App) -> Option<Value> {
    match app.editor.as_ref().map(|e| &e.body) {
        Some(Body::Editable { ydoc, .. }) => Some(ydoc.to_prosemirror()),
        _ => None,
    }
}

fn blocks(v: &Value) -> Vec<Value> {
    v["content"].as_array().cloned().unwrap_or_default()
}

fn as_markdown(blocks: &[Value]) -> String {
    crate::doc::markdown::to_markdown(&json!({"type": "doc", "content": blocks})).trim().to_string()
}

/// The changed runs of blocks between `old` and `new`, aligned by their longest common
/// subsequence of identical blocks.
pub fn hunks(old: &[Value], new: &[Value]) -> Vec<Hunk> {
    let (n, m) = (old.len(), new.len());
    let mut lcs = vec![0u32; (n + 1) * (m + 1)];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            lcs[i * (m + 1) + j] = if old[i] == new[j] {
                lcs[(i + 1) * (m + 1) + j + 1] + 1
            } else {
                lcs[(i + 1) * (m + 1) + j].max(lcs[i * (m + 1) + j + 1])
            };
        }
    }
    let (mut i, mut j, mut out) = (0, 0, Vec::new());
    let mut open: Option<(usize, usize)> = None;
    let close = |open: &mut Option<(usize, usize)>, i: usize, j: usize, out: &mut Vec<Hunk>| {
        if let Some((a, b)) = open.take() {
            out.push(Hunk { old: a..i, new: b..j, before: as_markdown(&old[a..i]), after: as_markdown(&new[b..j]) });
        }
    };
    while i < n || j < m {
        if i < n && j < m && old[i] == new[j] {
            close(&mut open, i, j, &mut out);
            i += 1;
            j += 1;
        } else {
            open.get_or_insert((i, j));
            if j < m && (i == n || lcs[i * (m + 1) + j + 1] >= lcs[(i + 1) * (m + 1) + j]) {
                j += 1;
            } else {
                i += 1;
            }
        }
    }
    close(&mut open, i, j, &mut out);
    out
}

pub fn refresh(app: &mut App) {
    let current = body(app);
    let Some(s) = app.collab.session.as_ref() else {
        app.collab.hunks.clear();
        return;
    };
    app.collab.hunks = current.map(|c| hunks(&blocks(&s.baseline), &blocks(&c))).unwrap_or_default();
}

pub fn open(app: &mut App) {
    refresh(app);
    app.doc_view = DocView::Review;
}

fn keep_all(app: &mut App) {
    app.collab.session = None;
    app.collab.hunks.clear();
    app.doc_view = DocView::Write;
    app.toast("Their changes are kept", false);
}

fn revert(app: &mut App, all: bool, tx: &mut Tx) {
    let undone = crate::editor::undo_theirs(app, all, tx);
    if undone == 0 {
        app.toast("There is nothing of theirs left to undo", true);
        return;
    }
    refresh(app);
    if all || app.collab.hunks.is_empty() {
        app.collab.session = None;
        app.collab.hunks.clear();
        app.doc_view = DocView::Write;
    } else if let Some(s) = app.collab.session.as_mut() {
        s.activity.pop();
    }
    app.toast(
        if all { "Their changes are undone. Your own edits stay." } else { "Their last change is undone" },
        false,
    );
}

/// One passage, old and new interleaved: removed words underlined in red before the words
/// that replace them, added words on the agent's colour.
fn word_diff(app: &App, before: &str, after: &str, tint: Color) -> El {
    let t = &app.theme;
    let (mut shown, mut spans) = (String::new(), Vec::new());
    let mut ops = diff::diff(before, after);
    for i in 1..ops.len() {
        if matches!((&ops[i - 1], &ops[i]), (Op::Added(..), Op::Removed(..))) {
            ops.swap(i - 1, i);
        }
    }
    let mut last_removed = false;
    for op in ops {
        if last_removed && matches!(op, Op::Added(..)) && !shown.ends_with(' ') {
            shown.push(' ');
        }
        last_removed = matches!(op, Op::Removed(..));
        let start = shown.len();
        match op {
            Op::Same(_, n) => shown.push_str(&after[n]),
            Op::Added(_, n) => {
                shown.push_str(&after[n]);
                let mut s = Span::new(start, shown.len());
                s.bg = Some(Color { a: if t.dark { 0.32 } else { 0.22 }, ..tint });
                s.bg_pad = 1.0;
                spans.push(s);
            }
            Op::Removed(o, _) => {
                shown.push_str(&before[o]);
                let mut s = Span::new(start, shown.len()).color(t.danger);
                s.bg = Some(Color { a: 0.12, ..t.danger });
                s.underline = Some(t.danger);
                spans.push(s);
            }
        }
    }
    text(shown).font(ui::BODY).color(t.text1).wrap().decorations(spans).selectable(true)
}

fn hunk_card(app: &App, i: usize, h: &Hunk, tint: Color) -> El {
    let t = &app.theme;
    let what = match (h.before.is_empty(), h.after.is_empty()) {
        (true, _) => "Added",
        (_, true) => "Removed",
        _ => "Changed",
    };
    col()
        .key(format!("review-hunk-{i}"))
        .role("listitem")
        .label(format!("{what} passage"))
        .w_full()
        .padding(16.0)
        .gap(10.0)
        .radius(10.0)
        .fill(t.main)
        .border(1.0, t.border)
        .border_sides([0.0, 0.0, 0.0, 3.0], tint)
        .child(text(what).font(ui::LABEL).color(t.text2))
        .child(word_diff(app, &h.before, &h.after, tint))
}

pub fn view(app: &App) -> El {
    let t = &app.theme;
    let Some(s) = app.collab.session.as_ref() else {
        return col()
            .key("review-empty")
            .w_full()
            .pt(80.0)
            .items_center()
            .gap(8.0)
            .child(text("Nothing to review").font(ui::HEADING).color(t.text1))
            .child(text("When an agent edits this document, its changes show up here.").font(ui::BODY).color(t.text3));
    };
    let name = super::agent_name(app).unwrap_or_else(|| "The agent".into());
    let tint = super::color(t, &name);
    let (added, removed) = s.activity.iter().fold((0, 0), |(a, r), x| (a + x.added, r + x.removed));
    let mut activity = col().key("review-activity").role("list").label("What happened").w_full().gap(4.0);
    for a in s.activity.iter().rev().take(6) {
        activity = activity.child(
            row()
                .role("listitem")
                .gap(8.0)
                .center_y()
                .child(rune::el().size(6.0, 6.0).radius(3.0).fill(super::color(t, &a.who)).a11y_hidden())
                .child(
                    text(format!("{}: +{} −{} words, {}", a.who, a.added, a.removed, super::ago(app.now - a.at)))
                        .font(ui::SMALL)
                        .color(t.text2),
                ),
        );
    }
    let mut list = col().key("review-hunks").role("list").label("Changed passages").w_full().gap(12.0);
    if app.collab.hunks.is_empty() {
        list = list.child(text("Nothing differs from the draft before anymore.").font(ui::BODY).color(t.text3));
    }
    for (i, h) in app.collab.hunks.iter().enumerate() {
        list = list.child(hunk_card(app, i, h, tint));
    }
    col()
        .key("review-view")
        .w_full()
        .max_w(860.0)
        .padding(24.0)
        .gap(18.0)
        .child(
            row()
                .w_full()
                .gap(10.0)
                .center_y()
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(2.0)
                        .child(text(format!("Changes by {name}")).font(ui::HEADING).color(t.text1))
                        .child(
                            text(format!(
                                "{} passage{} changed: +{added} −{removed} words since it started.",
                                app.collab.hunks.len(),
                                if app.collab.hunks.len() == 1 { "" } else { "s" }
                            ))
                            .key("review-summary")
                            .font(ui::SMALL)
                            .color(t.text3),
                        ),
                )
                .child(ui::button(t, "review-undo-last", "Undo their last change", |app, tx| revert(app, false, tx)))
                .child(ui::button(t, "review-revert-all", "Revert all", |app, tx| revert(app, true, tx)))
                .child(ui::primary(t, "review-keep-all", "Keep all", |app, _| keep_all(app))),
        )
        .child(activity)
        .child(list)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(s: &str) -> Value {
        json!({"type": "paragraph", "content": [{"type": "text", "text": s}]})
    }

    #[test]
    fn hunks_pair_what_changed_and_leave_the_rest() {
        let old = vec![p("One"), p("Two"), p("Three"), p("Four")];
        let new = vec![p("One"), p("Two, rewritten"), p("Three"), p("Four"), p("Five")];
        let found = hunks(&old, &new);
        assert_eq!(found.len(), 2);
        assert_eq!((found[0].old.clone(), found[0].new.clone()), (1..2, 1..2));
        assert_eq!((found[0].before.as_str(), found[0].after.as_str()), ("Two", "Two, rewritten"));
        assert_eq!((found[1].old.clone(), found[1].new.clone(), found[1].after.as_str()), (4..4, 4..5, "Five"));
        assert!(hunks(&old, &old).is_empty());
    }
}
