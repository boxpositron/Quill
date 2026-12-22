//! The Markdown view of the open document. Applying it replaces the body in one Yjs change,
//! after the draft is kept as a version. A body Markdown cannot hold exactly is shown
//! read-only, so the view never drops formatting it cannot write back.

use rune::{El, TextEdit, Tx, col, row, text};
use rune_kit::{Kit, TextArea};

use crate::app::App;
use crate::doc::{html, markdown};
use crate::editor::Body;
use crate::ui;

pub struct Source {
    pub edit: TextEdit,
    pub loaded: String,
    pub lossless: bool,
}

pub fn round_trips(body: &serde_json::Value) -> bool {
    let md = markdown::to_markdown(body);
    html::to_prosemirror(&crate::import::markdown_to_html(&md)).is_some_and(|back| settled(&back) == settled(body))
}

/// The body without trailing hard breaks or empty paragraphs: spacing Markdown has no way
/// to write, and which the version kept before applying still holds.
fn settled(node: &serde_json::Value) -> serde_json::Value {
    let mut node = node.clone();
    if let Some(children) = node.get_mut("content").and_then(|c| c.as_array_mut()) {
        while children.last().is_some_and(|c| c["type"] == "hardBreak") {
            children.pop();
        }
        for child in children.iter_mut() {
            *child = settled(child);
        }
        children.retain(|c| c["type"] != "paragraph" || c["content"].as_array().is_some_and(|k| !k.is_empty()));
    }
    node
}

pub fn load_link(app: &App, document: &str) {
    let id = document.to_string();
    app.run(move |ctx| {
        let path = ctx.block(quill_core::workspace::linked_file(&ctx.pool, &id)).ok().flatten();
        Box::new(move |app: &mut App| {
            if path.is_some() && app.editor.as_ref().is_some_and(|e| e.id == id) {
                app.linked_file = path;
            }
        })
    });
}

pub fn link(app: &mut App, document: String, path: String) {
    app.linked_file = Some(path.clone());
    app.run(move |ctx| {
        let done = ctx.block(quill_core::workspace::link_file(&ctx.pool, &document, &path));
        Box::new(move |app: &mut App| match done {
            Ok(()) => write_back(app),
            Err(e) => app.toast(format!("Could not link the file: {e}"), true),
        })
    });
}

fn unlink(app: &mut App) {
    let Some(id) = app.editor.as_ref().map(|e| e.id.clone()) else { return };
    app.linked_file = None;
    app.run(move |ctx| {
        let done = ctx.block(quill_core::workspace::unlink_file(&ctx.pool, &id));
        Box::new(move |app: &mut App| match done {
            Ok(()) => app.toast("The file is no longer kept in step", false),
            Err(e) => app.toast(format!("Could not unlink the file: {e}"), true),
        })
    });
}

fn choose_file(app: &mut App, tx: &mut Tx) {
    let Some(ed) = app.editor.as_ref() else { return };
    let (id, title) = (ed.id.clone(), ed.title.clone());
    let options = rune::FileDialogOptions {
        title: "Keep this document in a Markdown file".into(),
        file_name: Some(format!("{}.md", quill_core::documents::slugify(&title))),
        ..Default::default()
    }
    .filter("Markdown", &["md", "markdown"]);
    tx.save_file(options, move |app: &mut App, answer: rune::FileDialogResult, _| match answer {
        Ok(Some(path)) => link(app, id.clone(), path.to_string_lossy().into_owned()),
        Ok(None) => {}
        Err(e) => app.toast(format!("No file chooser is available: {e}"), true),
    });
}

/// After a save, writes the body to the linked file. A body Markdown cannot hold exactly
/// leaves the file as it was, once with a note, rather than writing a lossy copy.
pub fn write_back(app: &mut App) {
    let Some(path) = app.linked_file.clone() else { return };
    let Some(Body::Editable { ydoc, .. }) = app.editor.as_ref().map(|e| &e.body) else { return };
    let body = ydoc.to_prosemirror();
    if !round_trips(&body) {
        if !app.linked_file_warned {
            app.linked_file_warned = true;
            app.toast("This document now has formatting Markdown cannot hold, so its file was left as it was", true);
        }
        return;
    }
    app.linked_file_warned = false;
    let mut text = markdown::to_markdown(&body);
    if !text.ends_with('\n') {
        text.push('\n');
    }
    app.run(move |_| {
        let written = std::fs::write(&path, text).map_err(|e| e.to_string());
        Box::new(move |app: &mut App| {
            if let Err(e) = written {
                app.toast(format!("Could not write {path}: {e}"), true);
            }
        })
    });
}

pub fn open(app: &mut App) {
    let Some(ed) = app.editor.as_ref() else { return };
    let Body::Editable { ydoc, .. } = &ed.body else {
        app.source = None;
        return;
    };
    let body = ydoc.to_prosemirror();
    let md = markdown::to_markdown(&body);
    app.source = Some(Source { edit: TextEdit::new(&md), loaded: md, lossless: round_trips(&body) });
}

fn apply(app: &mut App, tx: &mut Tx) {
    let Some(s) = &app.source else { return };
    if !s.lossless || s.edit.text == s.loaded {
        return;
    }
    let Some(body) = html::to_prosemirror(&crate::import::markdown_to_html(&s.edit.text)) else {
        app.toast("This Markdown has formatting the editor cannot store yet, so nothing changed.", true);
        return;
    };
    crate::editor::replace_body(app, &body, tx);
    open(app);
    app.toast("Markdown applied", false);
}

pub fn view(app: &App) -> El {
    let t = &app.theme;
    let k = Kit::neutral(t.dark).with_fill_fields(true);
    let Some(s) = &app.source else {
        return col()
            .w_full()
            .pt(80.0)
            .items_center()
            .child(text("This document cannot be shown as Markdown.").font(ui::BODY).color(t.text3));
    };
    let changed = s.edit.text != s.loaded;
    let note = if s.lossless {
        "Edit the Markdown, then apply it. The draft before is kept as a version."
    } else {
        "This document has formatting Markdown cannot hold, such as citations or merged table cells, so this view is read-only."
    };
    let mut bar = row()
        .w_full()
        .gap(10.0)
        .center_y()
        .child(text(note).font(ui::SMALL).color(t.text3).wrap().grow(1.0).min_w(0.0));
    bar = bar.child(ui::icon_button(
        t,
        "source-copy",
        &crate::icons::FILE_TEXT,
        "Copy as Markdown",
        |app, tx: &mut Tx| {
            if let Some(s) = &app.source {
                tx.copy(s.edit.text.clone());
                app.toast("Markdown copied", false);
            }
        },
    ));
    if s.lossless {
        bar = bar
            .child(if changed { ui::button(t, "source-revert", "Revert", |app, _| open(app)) } else { rune::el() })
            .child(ui::primary(t, "source-apply", "Apply", apply));
    }
    let file = match &app.linked_file {
        Some(path) => row()
            .key("source-file")
            .w_full()
            .gap(10.0)
            .center_y()
            .child(
                text(format!("Kept in step with {path}"))
                    .font(ui::SMALL)
                    .color(t.text2)
                    .truncate()
                    .grow(1.0)
                    .min_w(0.0),
            )
            .child(ui::button(t, "source-unlink", "Stop", |app, _| unlink(app))),
        None => row()
            .key("source-file")
            .w_full()
            .gap(10.0)
            .center_y()
            .child(
                text("Keep a Markdown file on disk in step with this document.")
                    .font(ui::SMALL)
                    .color(t.text3)
                    .grow(1.0)
                    .min_w(0.0),
            )
            .child(ui::button(t, "source-link", "Save as a .md file", choose_file)),
    };
    col().key("source-view").w_full().h_full().padding(24.0).gap(12.0).max_w(860.0).child(bar).child(file).child(
        TextArea::new(&s.edit)
            .return_inserts_newline(true)
            .label("Markdown")
            .rows(28)
            .disabled(!s.lossless)
            .on_edit(|app: &mut App| &mut app.source.as_mut().expect("source").edit)
            .build(&k)
            .key("source-text"),
    )
}
