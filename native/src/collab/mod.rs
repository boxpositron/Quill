//! Collaboration mode: following an agent (or another kahku window) editing the open
//! document. A watcher on the backend's runtime reads the document's new update rows and
//! the agents' presence; the window merges the updates through Yjs, marks the words they
//! added and where they removed some, draws the agent's cursor with its name, can keep it
//! in view, and lists everything that changed since the agent started for review.

pub mod diff;
pub mod review;

use std::sync::{Arc, Mutex};

use quill_core::collab::{self, Presence, StoredUpdate};
use rune::{Color, El, Span, TextHighlight, Tx, row, text};
use serde_json::Value;

use crate::app::App;
use crate::theme::Theme;
use crate::ui::{self, Pressable};

pub use review::view as review_view;

/// How long after its last change an agent still counts as editing, in seconds.
const ACTIVE_FOR: f64 = 8.0;
const POLL: std::time::Duration = std::time::Duration::from_millis(350);

/// One burst of changes from another writer: who, when, and how many words.
#[derive(Clone, Debug, PartialEq)]
pub struct Activity {
    pub who: String,
    pub at: f64,
    pub added: usize,
    pub removed: usize,
}

/// Everything changed by others since the window started following them in this document.
pub struct Session {
    pub document: String,
    /// The body before their first change, which "Revert all" goes back to.
    pub baseline: Value,
    pub tracker: diff::Tracker,
    pub activity: Vec<Activity>,
    pub last_at: f64,
}

#[derive(Default)]
pub struct Collab {
    /// The document the watcher follows; None stops it following.
    target: Arc<Mutex<Option<String>>>,
    started: bool,
    /// Rows that arrived while the document was still opening.
    backlog: Vec<StoredUpdate>,
    pub session: Option<Session>,
    pub presence: Vec<Presence>,
    /// Keep the agent's cursor in view as it moves.
    pub follow: bool,
    /// Where the agent's cursor was drawn, in window points, for its name tag.
    pub caret_rect: Option<[f32; 4]>,
    pub hunks: Vec<review::Hunk>,
    reveal: bool,
}

/// Starts following `document` (and the watcher, the first time).
pub fn watch(app: &mut App, document: &str) {
    if let Ok(mut t) = app.collab.target.lock() {
        *t = Some(document.to_string());
    }
    if app.collab.session.as_ref().is_some_and(|s| s.document != document) {
        app.collab.session = None;
    }
    app.collab.presence.clear();
    app.collab.backlog.clear();
    app.collab.caret_rect = None;
    if app.collab.started || app.backend.is_none() {
        return;
    }
    app.collab.started = true;
    let target = app.collab.target.clone();
    app.run(move |ctx| {
        let (pool, outbox) = (ctx.pool.clone(), ctx.outbox.clone());
        ctx.rt.spawn(async move {
            let mut at: Option<(String, i64)> = None;
            let mut seen: Vec<Presence> = Vec::new();
            loop {
                tokio::time::sleep(POLL).await;
                let Some(id) = target.lock().ok().and_then(|t| t.clone()) else {
                    at = None;
                    continue;
                };
                if at.as_ref().is_none_or(|(d, _)| d != &id) {
                    at = Some((id.clone(), 0));
                    seen.clear();
                }
                let after = at.as_ref().map_or(0, |(_, s)| *s);
                if let Ok(rows) = collab::updates_after(&pool, &id, after, 500).await
                    && let Some(last) = rows.last()
                {
                    at = Some((id.clone(), last.seq));
                    let doc = id.clone();
                    outbox.post(Box::new(move |app: &mut App| receive(app, &doc, rows)));
                }
                if let Ok(mut here) = collab::presence(&pool, &id).await {
                    here.iter_mut().for_each(|p| p.age = 0);
                    if here != seen {
                        seen = here.clone();
                        let doc = id.clone();
                        outbox.post(Box::new(move |app: &mut App| {
                            if app.editor.as_ref().is_some_and(|e| e.id == doc) {
                                app.collab.presence = here;
                                app.collab.reveal |= app.collab.follow;
                            }
                        }));
                    }
                }
            }
        });
        Box::new(|_: &mut App| {})
    });
}

fn ready(app: &App, document: &str) -> bool {
    app.editor.as_ref().is_some_and(|e| e.id == document && matches!(e.body, crate::editor::Body::Editable { .. }))
}

/// New update rows for `document`: merged now, or kept until the document has opened.
pub fn receive(app: &mut App, document: &str, rows: Vec<StoredUpdate>) {
    if app.editor.as_ref().is_none_or(|e| e.id != document) {
        return;
    }
    if !ready(app, document) {
        app.collab.backlog.extend(rows);
        return;
    }
    let before_text = crate::editor::joined_text(app).map(|(t, _)| t).unwrap_or_default();
    let Some((before_body, writers)) = crate::editor::merge_remote(app, &rows) else { return };
    let after_text = crate::editor::joined_text(app).map(|(t, _)| t).unwrap_or_default();
    let now = app.now;
    let session = app.collab.session.get_or_insert_with(|| Session {
        document: document.to_string(),
        baseline: before_body,
        tracker: diff::Tracker::new(&before_text),
        activity: Vec::new(),
        last_at: now,
    });
    session.tracker.follow(&before_text);
    let (added, removed) = session.tracker.theirs(&after_text);
    let who = writers.join(", ");
    match session.activity.last_mut() {
        Some(last) if last.who == who && now - last.at < ACTIVE_FOR => {
            last.added += added;
            last.removed += removed;
            last.at = now;
        }
        _ => session.activity.push(Activity { who, at: now, added, removed }),
    }
    session.last_at = now;
    app.collab.reveal |= app.collab.follow;
    review::refresh(app);
}

/// Per frame: merges rows that waited for the document to open, keeps the marks in step
/// with the writer's own typing, measures the agent's cursor for its name tag and keeps it
/// in view when following.
pub fn tick(app: &mut App, tx: &mut Tx) -> bool {
    let id = app.editor.as_ref().map(|e| e.id.clone());
    if let Some(id) = &id
        && !app.collab.backlog.is_empty()
        && ready(app, id)
    {
        let rows = std::mem::take(&mut app.collab.backlog);
        receive(app, id, rows);
    }
    let Some(text) = crate::editor::joined_text(app).map(|(t, _)| t) else { return false };
    let mut changed = false;
    if let Some(s) = app.collab.session.as_mut()
        && s.tracker.text() != text
    {
        s.tracker.follow(&text);
        changed = true;
    }
    if caret(app).is_some() {
        tx.read_layout(CARET_KEY, |app: &mut App, rect, _| app.collab.caret_rect = rect);
        if std::mem::take(&mut app.collab.reveal) {
            tx.scroll_center_unless_visible_in("page-scroll", CARET_KEY);
        }
    } else {
        app.collab.caret_rect = None;
    }
    let active = app.collab.session.as_ref().is_some_and(|s| app.now - s.last_at < ACTIVE_FOR);
    if active {
        tx.wake_at(app.now + 1.0);
    }
    changed
}

const CARET_KEY: &str = "agent-caret";

/// The name drawn by the cursor: the present agent's, or whoever wrote last.
pub fn agent_name(app: &App) -> Option<String> {
    app.collab
        .presence
        .first()
        .map(|p| p.agent.clone())
        .or_else(|| app.collab.session.as_ref().and_then(|s| s.activity.last()).map(|a| a.who.clone()))
}

/// A steady colour per agent name, readable on the page in both modes.
pub fn color(t: &Theme, name: &str) -> Color {
    const LIGHT: [&str; 5] = ["#6d4ee6", "#0e7f9e", "#c2367a", "#2e8a55", "#b86512"];
    const DARK: [&str; 5] = ["#a58fff", "#4cc3e0", "#f07ab3", "#64c98d", "#f0a54f"];
    let h = name.bytes().fold(7u32, |h, b| h.wrapping_mul(31).wrapping_add(b as u32)) as usize;
    let hex = if t.dark { DARK[h % DARK.len()] } else { LIGHT[h % LIGHT.len()] };
    crate::theme::css(hex).unwrap_or(t.accent)
}

/// Where the agent's cursor is in the joined text: at the passage it said it is near,
/// or just after its latest change.
fn caret(app: &App) -> Option<usize> {
    let (text, _) = crate::editor::joined_text(app)?;
    if let Some(near) = app.collab.presence.first().map(|p| p.near.trim()).filter(|n| !n.is_empty())
        && let Some(at) = text.find(near)
    {
        return Some(at + near.len());
    }
    let s = app.collab.session.as_ref()?;
    if app.now - s.last_at > 60.0 && app.collab.presence.is_empty() {
        return None;
    }
    s.tracker.caret.filter(|&c| c <= text.len())
}

/// The spans that mark another writer's changes inside piece `index`.
pub fn spans(app: &App, index: usize, len: usize) -> Vec<Span> {
    let Some(s) = app.collab.session.as_ref() else { return Vec::new() };
    let Some(start) = piece_start(app, index) else { return Vec::new() };
    let tint = color(&app.theme, &agent_name(app).unwrap_or_default());
    let mut out = Vec::new();
    for r in &s.tracker.added {
        let (a, b) = (r.start.saturating_sub(start), r.end.saturating_sub(start).min(len));
        if r.end > start && r.start < start + len && b > a {
            let mut span = Span::new(a, b);
            span.bg = Some(Color { a: if app.theme.dark { 0.32 } else { 0.2 }, ..tint });
            span.bg_pad = 1.0;
            out.push(span);
        }
    }
    out
}

/// The agent's cursor and the points where it removed text, inside piece `index`.
pub fn marks(app: &App, index: usize, len: usize) -> Vec<TextHighlight> {
    let Some(start) = piece_start(app, index) else { return Vec::new() };
    let t = &app.theme;
    let mut out: Vec<TextHighlight> = Vec::new();
    if let Some(s) = app.collab.session.as_ref() {
        for &p in &s.tracker.removed {
            if p >= start && p <= start + len {
                out.push(
                    TextHighlight::caret(p - start, Color { a: 0.85, ..t.danger }).caret_width(1.5).caret_inset(4.0),
                );
            }
        }
    }
    if let Some(c) = caret(app)
        && c >= start
        && c <= start + len
    {
        let name = agent_name(app).unwrap_or_default();
        out.push(TextHighlight::caret(c - start, color(t, &name)).caret_width(2.5).key(CARET_KEY));
    }
    out
}

fn piece_start(app: &App, index: usize) -> Option<usize> {
    crate::editor::joined_text(app)?.1.into_iter().find(|(i, _)| *i == index).map(|(_, s)| s)
}

/// The name tag above the agent's cursor, for the window's floating layer.
pub fn caret_tag(app: &App) -> Option<El> {
    let [x, y, _, _] = app.collab.caret_rect?;
    if y < 120.0 || app.doc_view != crate::editor::DocView::Write {
        return None;
    }
    let name = agent_name(app)?;
    let c = color(&app.theme, &name);
    let label = match app.collab.presence.first().map(|p| p.status.trim()).filter(|s| !s.is_empty()) {
        Some(status) => format!("{name} · {status}"),
        None => name,
    };
    Some(
        row()
            .key("agent-tag")
            .role("status")
            .label(format!("{label} is here"))
            .absolute(x - 1.0, y - 22.0)
            .px(7.0)
            .h(20.0)
            .center_y()
            .radius(5.0)
            .fill(c)
            .shadow(1.0, 4.0, Color::BLACK.alpha(0.18))
            .child(text(label).font(ui::SMALL).color(Color::WHITE).truncate().max_w(260.0)),
    )
}

fn ago(seconds: f64) -> String {
    match seconds as i64 {
        s if s < 10 => "just now".into(),
        s if s < 60 => format!("{s} s ago"),
        s if s < 3600 => format!("{} min ago", s / 60),
        s => format!("{} h ago", s / 3600),
    }
}

/// The top bar's chip: who is editing (or edited) this document, what they are doing,
/// a switch to keep their cursor in view, and the way to the review.
pub fn chip(app: &App) -> Option<El> {
    let t = &app.theme;
    let session = app.collab.session.as_ref();
    let present = app.collab.presence.first();
    let name = agent_name(app)?;
    let c = color(t, &name);
    let active = present.is_some() || session.is_some_and(|s| app.now - s.last_at < ACTIVE_FOR);
    let what = match (present.map(|p| p.status.trim()).filter(|s| !s.is_empty()), session) {
        (Some(status), _) => status.to_string(),
        (None, Some(s)) if active => {
            let a = s.activity.last().map_or((0, 0), |a| (a.added, a.removed));
            format!("+{} −{} words", a.0, a.1)
        }
        (None, Some(s)) => format!("edited {}", ago(app.now - s.last_at)),
        (None, None) => "reading".into(),
    };
    let pulse = if active { 1.0 } else { 0.45 };
    let follow = app.collab.follow;
    Some(
        row()
            .key("collab-chip")
            .gap(6.0)
            .center_y()
            .child(
                row()
                    .key("collab-review")
                    .role("button")
                    .label(format!("{name}: {what}. Review the changes"))
                    .focusable(true)
                    .h(30.0)
                    .px(10.0)
                    .gap(8.0)
                    .center_y()
                    .radius(15.0)
                    .fill(Color { a: if t.dark { 0.22 } else { 0.12 }, ..c })
                    .hover(Color { a: if t.dark { 0.3 } else { 0.18 }, ..c })
                    .focus_ring(2.0, 1.0, t.focus)
                    .pressable(|app: &mut App, _| review::open(app))
                    .child(rune::el().size(8.0, 8.0).radius(4.0).fill(c).opacity(pulse).a11y_hidden())
                    .child(text(name).font(ui::LABEL).color(t.text1).a11y_hidden())
                    .children((app.width >= 820.0).then(|| {
                        text(what.clone()).font(ui::SMALL).color(t.text2).truncate().max_w(220.0).a11y_hidden()
                    })),
            )
            .child(ui::toggle(t, "collab-follow", "Follow", "Keep the agent's cursor in view", follow, |app, tx| {
                app.collab.follow = !app.collab.follow;
                app.collab.reveal = app.collab.follow;
                tx.blur();
            })),
    )
}
