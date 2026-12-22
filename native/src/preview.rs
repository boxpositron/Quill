//! Reading a document without editing it: the preview a library tile opens, and the
//! read-only page drawing it shares with the template thumbnails in New document.

use quill_core::documents::{self, Document, UpdateDocument};
use rune::{El, Tx, col, el, row, text};
use serde_json::Value;

use crate::app::App;
use crate::dialogs::Dialog;
use crate::theme::Theme;
use crate::ui::{self, Pressable};

/// A document body (ProseMirror JSON) drawn as a reading page: headings, paragraphs,
/// lists, quotes, code, rules and tables, at `scale` times the reading size, the first
/// `limit` blocks only when one is given. What it cannot draw as text (a picture, a
/// formula) is named in its place.
pub fn page(t: &Theme, doc: &Value, reading: rune::TextStyle, scale: f32, limit: Option<usize>) -> El {
    let blocks = doc["content"].as_array().cloned().unwrap_or_default();
    let mut out = col().w_full().gap(10.0 * scale);
    for node in blocks.iter().take(limit.unwrap_or(usize::MAX)) {
        out = out.child(block(t, node, reading, scale));
    }
    out
}

/// A body from stored HTML: exactly as the editor would seed it when it can be, else its
/// paragraphs as plain text, which is enough to read.
pub fn from_html(html: &str) -> Value {
    crate::doc::html::to_prosemirror(html).unwrap_or_else(|| {
        let paragraphs: Vec<Value> = ui::html_paragraphs(html)
            .into_iter()
            .map(|p| serde_json::json!({"type": "paragraph", "content": [{"type": "text", "text": p}]}))
            .collect();
        serde_json::json!({"type": "doc", "content": paragraphs})
    })
}

/// The body the editor would open: its Yjs history, or the stored HTML when it has none.
fn load_body(ctx: &crate::backend::Ctx, doc: &Document) -> Value {
    ctx.block(quill_core::ydoc::load(&ctx.pool, &doc.id))
        .ok()
        .and_then(|state| crate::doc::QuillDoc::from_state(&state).ok())
        .filter(|q| !q.is_empty())
        .map(|q| q.to_prosemirror())
        .unwrap_or_else(|| from_html(&doc.content))
}

fn sized(style: rune::TextStyle, size: f32, weight: f32) -> rune::TextStyle {
    rune::TextStyle { size, weight, line_height: size * 1.5, ..style }
}

/// The words of a node and everything in it, formulas as their LaTeX.
fn words_of(node: &Value) -> String {
    match node["type"].as_str() {
        Some("text") => node["text"].as_str().unwrap_or_default().to_string(),
        Some("hardBreak") => "\n".into(),
        Some("inlineMath") => node["attrs"]["latex"].as_str().unwrap_or_default().to_string(),
        Some("mention") => {
            let attrs = &node["attrs"];
            format!("@{}", attrs["label"].as_str().or(attrs["id"].as_str()).unwrap_or_default())
        }
        _ => node["content"].as_array().into_iter().flatten().map(words_of).collect(),
    }
}

fn block(t: &Theme, node: &Value, reading: rune::TextStyle, scale: f32) -> El {
    let body = sized(reading, 16.0 * scale, 400.0);
    let line = |s: String, style: rune::TextStyle, colour: rune::Color| text(s).font(style).color(colour).wrap();
    match node["type"].as_str().unwrap_or_default() {
        "heading" => {
            let level = node["attrs"]["level"].as_u64().unwrap_or(2);
            let size = match level {
                1 => 26.0,
                2 => 21.0,
                _ => 18.0,
            };
            line(words_of(node), sized(reading, size * scale, 700.0), t.text1).pt(6.0 * scale)
        }
        "bulletList" | "orderedList" => {
            let ordered = node["type"] == "orderedList";
            let start = node["attrs"]["start"].as_u64().unwrap_or(1);
            let mut list = col().w_full().gap(4.0 * scale);
            for (i, item) in node["content"].as_array().into_iter().flatten().enumerate() {
                let mark = if ordered { format!("{}.", start + i as u64) } else { "•".into() };
                list = list.child(
                    row()
                        .w_full()
                        .gap(8.0 * scale)
                        .child(text(mark).font(body).color(t.text3).w(18.0 * scale))
                        .child(line(words_of(item), body, t.prose).grow(1.0).min_w(0.0)),
                );
            }
            list
        }
        "blockquote" => row()
            .w_full()
            .gap(12.0 * scale)
            .child(el().w(3.0 * scale).h_full().min_h(18.0 * scale).radius(2.0).fill(t.border_strong))
            .child(line(words_of(node), body, t.text2).grow(1.0).min_w(0.0)),
        "codeBlock" => {
            col().w_full().padding(10.0 * scale).radius(6.0).fill(t.hover).child(
                text(words_of(node)).font(rune::TextStyle { size: 13.0 * scale, ..ui::MONO }).color(t.text1).wrap(),
            )
        }
        "horizontalRule" => el().w_full().h(1.0).fill(t.border).my(6.0 * scale),
        "table" => {
            let mut grid = col().w_full().radius(4.0).border(1.0, t.border).clip_rounded(4.0);
            for (r, tr) in node["content"].as_array().into_iter().flatten().enumerate() {
                let mut cells = row().w_full();
                for cell in tr["content"].as_array().into_iter().flatten() {
                    let head = cell["type"] == "tableHeader" || r == 0;
                    cells = cells.child(
                        col()
                            .grow(1.0)
                            .min_w(0.0)
                            .px(8.0 * scale)
                            .py(6.0 * scale)
                            .border_sides([if r == 0 { 0.0 } else { 1.0 }, 0.0, 0.0, 0.0], t.border)
                            .fill(if head { t.hover } else { rune::Color::TRANSPARENT })
                            .child(line(
                                words_of(cell),
                                sized(reading, 14.0 * scale, if head { 600.0 } else { 400.0 }),
                                t.text1,
                            )),
                    );
                }
                grid = grid.child(cells);
            }
            grid
        }
        "image" => placeholder(t, "Picture", node["attrs"]["alt"].as_str().unwrap_or_default(), scale),
        "blockMath" => placeholder(t, "Formula", node["attrs"]["latex"].as_str().unwrap_or_default(), scale),
        _ => {
            let words = words_of(node);
            if words.trim().is_empty() { el().h(4.0 * scale) } else { line(words, body, t.prose) }
        }
    }
}

fn placeholder(t: &Theme, what: &str, detail: &str, scale: f32) -> El {
    let label = if detail.trim().is_empty() { what.to_string() } else { format!("{what}: {detail}") };
    row()
        .w_full()
        .padding(10.0 * scale)
        .radius(6.0)
        .border(1.0, t.border)
        .border_dash(4.0, 4.0)
        .child(text(label).font(rune::TextStyle { size: 13.0 * scale, ..ui::SMALL }).color(t.text3).truncate())
}

pub fn open(app: &mut App, id: &str) {
    app.dialog = Dialog::Preview { id: id.to_string(), copied: None, body: None };
    let Some(doc) = app.library.docs.iter().find(|d| d.id == id).cloned() else { return };
    app.run(move |ctx| {
        let body = load_body(ctx, &doc);
        Box::new(move |app: &mut App| {
            if let Dialog::Preview { id, body: slot, .. } = &mut app.dialog
                && *id == doc.id
            {
                *slot = Some(Box::new(body));
            }
        })
    });
}

fn reading_minutes(words: usize) -> usize {
    words.div_ceil(230).max(1)
}

fn set_status(app: &mut App, id: String, status: &'static str) {
    app.run(move |ctx| {
        let done = ctx.block(documents::update(
            &ctx.pool,
            UpdateDocument { id, status: Some(status.to_string()), ..Default::default() },
        ));
        Box::new(move |app: &mut App| {
            if let Err(e) = done {
                app.toast(format!("Could not change the status: {e}"), true);
            }
            crate::library::refresh(app);
        })
    });
}

fn copy_markdown(app: &mut App, tx: &mut Tx) {
    let Dialog::Preview { body: Some(body), .. } = &app.dialog else { return };
    tx.copy(crate::doc::markdown::to_markdown(body));
    if let Dialog::Preview { copied, .. } = &mut app.dialog {
        *copied = Some(app.now);
    }
    tx.wake_at(app.now + 1.65);
}

/// What an action in the preview does when pressed.
type Run = Box<dyn Fn(&mut App, &mut Tx)>;

/// The preview sheet: the page on the left, what can be done with it on the right.
pub fn view(app: &App, id: &str, copied: Option<f64>, body: Option<&Value>) -> Option<El> {
    let t = &app.theme;
    let doc = app.library.docs.iter().find(|d| d.id == id)?;
    let words = ui::strip_html(&doc.content).split_whitespace().count();
    let reading = ui::prose(app.writing.reading);
    let title = if doc.title.trim().is_empty() { "Untitled document".to_string() } else { doc.title.clone() };

    let paper = col().key("preview-page").w_full().max_w(680.0).px(56.0).py(48.0).gap(18.0).child(match body {
        Some(body) => page(t, body, reading, 1.0, None),
        None => text("Loading…").font(ui::SMALL).color(t.text3),
    });
    let left = col()
        .key("preview-scroll")
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .scroll(rune::ScrollSpec { stick_bottom: false })
        .items_center()
        .child(paper);

    let section = |label: &str, body: El| {
        col().w_full().gap(8.0).child(text(label.to_string()).font(ui::SMALL).color(t.text3)).child(body)
    };
    let mut status = Vec::new();
    for s in ["Drafts", "Revising", "Published"] {
        let doc_id = doc.id.clone();
        status.push(ui::segment(
            t,
            "preview-status",
            &format!("preview-status-{s}"),
            s,
            doc.status == s,
            move |app, _| set_status(app, doc_id.clone(), s),
        ));
    }
    let mut labels = row().w_full().gap(6.0).flex_wrap();
    if doc.collections.is_empty() {
        labels = labels.child(text("No labels").font(ui::SMALL).color(t.text3));
    }
    for l in &doc.collections {
        labels = labels.child(ui::pill(t, &format!("preview-label-{l}"), l, None));
    }
    let shown_copied = copied.is_some_and(|at| app.now < at + 1.6);
    let action = |key: &str, icon: &'static rune::Icon, label: &str, danger: bool, run: Run| {
        row()
            .key(key.to_string())
            .role("button")
            .label(label.to_string())
            .focusable(true)
            .w_full()
            .h(34.0)
            .px(10.0)
            .gap(10.0)
            .center_y()
            .radius(6.0)
            .hover(t.hover)
            .press(t.active)
            .focus_ring(2.0, 1.0, t.focus)
            .pressable(move |app: &mut App, tx| run(app, tx))
            .child(rune::icon(icon, 16.0).color(if danger { t.danger } else { t.text2 }).a11y_hidden())
            .child(text(label.to_string()).font(ui::LABEL).color(if danger { t.danger } else { t.text1 }).a11y_hidden())
    };
    let (open_id, export_id, details_id, trash_id) = (doc.id.clone(), doc.id.clone(), doc.id.clone(), doc.id.clone());
    let meta = format!(
        "{} · {} min read · Edited {}",
        if words == 1 { "1 word".to_string() } else { format!("{words} words") },
        reading_minutes(words),
        crate::library::edited(doc)
    );
    let side = col()
        .key("preview-side")
        .w(300.0)
        .h_full()
        .scroll(rune::ScrollSpec { stick_bottom: false })
        .fill(t.sidebar)
        .border_sides([0.0, 0.0, 0.0, 1.0], t.border)
        .padding(20.0)
        .gap(20.0)
        .child(row().w_full().center_y().child(ui::pill(t, "preview-kind", &doc.kind, None)))
        .child(
            col()
                .w_full()
                .gap(6.0)
                .child(text(title).font(ui::HEADING).color(t.text1).wrap())
                .child(text(meta).key("preview-meta").font(ui::SMALL).color(t.text3).wrap()),
        )
        .child(section("Status", ui::segmented(t, "preview-status", "Status", status)))
        .child(section("Labels", labels))
        .child(el().grow(1.0))
        .child(
            col()
                .w_full()
                .gap(4.0)
                .child(
                    row().w_full().pb(8.0).child(
                        ui::primary(t, "preview-open", "Open in editor", move |app, tx| {
                            app.dialog = Dialog::None;
                            tx.instant();
                            crate::editor::open(app, open_id.clone());
                        })
                        .w_full()
                        .center(),
                    ),
                )
                .child(action(
                    "preview-copy",
                    &crate::icons::FILE_TEXT,
                    if shown_copied { "Copied" } else { "Copy as Markdown" },
                    false,
                    Box::new(copy_markdown),
                ))
                .child(action(
                    "preview-export",
                    &crate::icons::DOWNLOAD_SIMPLE,
                    "Export…",
                    false,
                    Box::new(move |app, _| app.dialog = Dialog::Export { id: export_id.clone() }),
                ))
                .child(action(
                    "preview-details",
                    &crate::icons::PEN,
                    "Details…",
                    false,
                    Box::new(move |app, _| crate::dialogs::open_details(app, &details_id)),
                ))
                .child(action(
                    "preview-trash",
                    &crate::icons::TRASH,
                    "Move to Trash",
                    true,
                    Box::new(move |app, _| {
                        app.dialog = Dialog::None;
                        crate::library::trash(app, trash_id.clone());
                    }),
                ))
                .child(row().w_full().pt(10.0).child(
                    ui::button(t, "preview-close", "Close", |app, _| app.dialog = Dialog::None).w_full().center(),
                )),
        );
    let panel = row()
        .key("preview")
        .role("dialog")
        .label(format!("Preview of {}", doc.title))
        .w(1040.0)
        .max_w_frac(0.94)
        .h(700.0)
        .max_h_frac(0.92)
        .radius(14.0)
        .fill(t.main)
        .border(1.0, t.border_strong)
        .shadow(18.0, 48.0, rune::Color::BLACK.alpha(if t.dark { 0.45 } else { 0.18 }))
        .clip_rounded(14.0)
        .modal(true, |app: &mut App| app.dialog = Dialog::None)
        .child(left)
        .child(side);
    Some(col().key("preview-scrim").absolute(0.0, 0.0).w_full().h_full().center().fill(t.scrim).child(panel))
}
