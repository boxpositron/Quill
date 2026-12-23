use crate::ui::Pressable;
use quill_core::documents::{self, NewDocument, UpdateDocument};
use rune::{El, TextEdit, Tx, col, el, row, text};
use rune_kit::{Kit, TextInput};
use serde::Deserialize;

use crate::app::App;
use crate::library;
use crate::theme::Theme;
use crate::ui;

/// `templates.json` is generated from the web app's
/// `gui/src/library/templates.js` (`DOCUMENT_TEMPLATES`), so both apps offer
/// the same nine starting points.
#[derive(Clone, Debug, Deserialize)]
pub struct Template {
    pub id: String,
    pub name: String,
    pub eyebrow: String,
    pub description: String,
    pub title: String,
    pub kind: String,
    pub collections: Vec<String>,
    pub color: Option<String>,
    pub content: String,
}

pub fn templates() -> Vec<Template> {
    serde_json::from_str(include_str!("templates.json")).unwrap_or_default()
}

#[derive(Default)]
pub enum Dialog {
    #[default]
    None,
    Templates,
    Tags,
    /// A board card or mind map idea; its form is `App::card_form`.
    Card,
    /// A mind map before it is opened, and whether deleting it is being confirmed.
    MapPreview {
        id: String,
        confirm: bool,
    },
    Details {
        id: String,
        title: Box<TextEdit>,
        /// The file name, and the one last derived from the name while it still
        /// follows the name (`autoFilename`); a file name typed by hand stops that.
        filename: Box<TextEdit>,
        derived: Option<String>,
        kind: String,
        status: String,
        labels: Vec<String>,
        new_label: Box<TextEdit>,
    },
    ConfirmBulk {
        ids: Vec<String>,
        op: library::Bulk,
        message: String,
    },
    ConfirmPurge {
        id: String,
        title: String,
    },
    Export {
        id: String,
    },
    /// A document read before it is opened: its body once loaded, and when Copy as
    /// Markdown last copied it.
    Preview {
        id: String,
        copied: Option<f64>,
        body: Option<Box<serde_json::Value>>,
    },
    /// File > Share…: what was copied last and when, shown as "Copied" for 1.6 s.
    Share {
        copied: Option<(&'static str, f64)>,
    },
    Verify(Box<crate::verify::Check>),
    Prompt(Box<crate::assistant::Inspect>),
    Versions {
        selected: Option<String>,
    },
    Comments {
        quote: String,
        anchor: Option<crate::comments::Anchor>,
    },
    /// Insert > Formula…, the web's `window.prompt('LaTeX formula', 'E = mc^2')`.
    Formula {
        latex: Box<TextEdit>,
        target: Option<crate::editor::Target>,
    },
}

fn formula_latex(app: &mut App) -> &mut TextEdit {
    match &mut app.dialog {
        Dialog::Formula { latex, .. } => latex,
        _ => &mut app.scratch,
    }
}

fn insert_formula(app: &mut App, tx: &mut rune::Tx) {
    let Dialog::Formula { latex, target } = std::mem::take(&mut app.dialog) else { return };
    crate::editor::insert_formula(app, &latex.text, target, tx);
}

fn formula_view(app: &App, k: &Kit, latex: &TextEdit) -> El {
    let t = &app.theme;
    col()
        .gap(12.0)
        .child(text("LaTeX formula").font(crate::ui::SMALL).color(t.text2))
        .child(
            rune_kit::TextInput::new(latex)
                .label("LaTeX formula")
                .on_edit(formula_latex)
                .on_submit(insert_formula)
                .build(k)
                .key("formula-latex"),
        )
        .child(
            row()
                .gap(8.0)
                .child(crate::ui::button(t, "formula-cancel", "Cancel", |app, _| app.dialog = Dialog::None))
                .child(crate::ui::button(t, "formula-insert", "Insert", insert_formula)),
        )
}

pub fn create_from(app: &mut App, template: &Template) {
    let input = NewDocument {
        title: template.title.clone(),
        kind: Some(template.kind.clone()),
        collections: Some(template.collections.clone()),
        status: Some("Drafts".into()),
        color: template.color.clone(),
        content: Some(template.content.clone()),
        content_format: Some("html".into()),
        provenance: Some(format!("template:{}", template.id)),
        ..Default::default()
    };
    app.dialog = Dialog::None;
    app.create(input);
}

pub fn create_blank(app: &mut App, _tx: &mut Tx) {
    if let Some(blank) = templates().into_iter().find(|t| t.id == "blank") {
        create_from(app, &blank);
    }
}

fn derived_filename(title: &str) -> String {
    format!("{}.md", quill_core::documents::slugify(title))
}

pub fn open_details(app: &mut App, id: &str) {
    let Some(doc) = app.document(id) else { return };
    let derived = (doc.filename == derived_filename(&doc.title)).then(|| doc.filename.clone());
    app.dialog = Dialog::Details {
        id: doc.id.clone(),
        title: Box::new(TextEdit::new(doc.title.clone())),
        filename: Box::new(TextEdit::new(doc.filename.clone())),
        derived,
        kind: doc.kind.clone(),
        status: doc.status.clone(),
        labels: doc.collections.clone(),
        new_label: Box::new(TextEdit::new("")),
    };
}

/// Keeps a following file name in step with the name, and lets go of it once the
/// reader has typed their own. Run from `poll`; true when it changed the file name.
pub fn follow_filename(app: &mut App) -> bool {
    let Dialog::Details { title, filename, derived, .. } = &mut app.dialog else { return false };
    let Some(last) = derived.as_ref() else { return false };
    if filename.text != *last {
        *derived = None;
        return false;
    }
    let next = derived_filename(&title.text);
    if next == *last {
        return false;
    }
    **filename = TextEdit::new(next.clone());
    *derived = Some(next);
    true
}

/// `addLabel`: the typed label joins the chosen ones.
fn add_label(app: &mut App) {
    if let Dialog::Details { labels, new_label, .. } = &mut app.dialog {
        let value = new_label.text.trim().to_string();
        if !value.is_empty() && !labels.contains(&value) {
            labels.push(value);
        }
        new_label.clear();
    }
}

fn save_details(app: &mut App) {
    add_label(app);
    let Dialog::Details { id, title, filename, kind, status, labels, .. } = std::mem::take(&mut app.dialog) else {
        return;
    };
    let name = title.text.trim();
    let patch = UpdateDocument {
        id: id.clone(),
        title: Some(if name.is_empty() { "Untitled document".into() } else { name.to_string() }),
        filename: Some(match filename.text.trim() {
            "" => derived_filename(&title.text),
            typed => typed.to_string(),
        }),
        kind: Some(kind),
        status: Some(status),
        collections: Some(if labels.is_empty() { vec!["Notes".into()] } else { labels }),
        ..Default::default()
    };
    app.run(move |ctx| {
        let saved = ctx.block(documents::update(&ctx.pool, patch)).map_err(|e| e.to_string());
        Box::new(move |app: &mut App| match saved {
            Ok(doc) => {
                if let Some(ed) = app.editor.as_mut().filter(|e| e.id == doc.id) {
                    ed.title = doc.title.clone();
                }
                library::refresh(app);
            }
            Err(e) => app.toast(format!("Could not save the details: {e}"), true),
        })
    });
}

pub fn confirm_purge(app: &mut App, id: &str) {
    let title = app.library.trashed.iter().find(|d| d.id == id).map(|d| d.title.clone()).unwrap_or_default();
    app.dialog = Dialog::ConfirmPurge { id: id.to_string(), title };
}

/// Sheets whose body ends in its own Cancel, so they need no Close as well.
const OWN_CANCEL: [&str; 4] = ["details", "confirm-purge", "confirm-bulk", "formula"];

fn sheet(t: &Theme, key: &str, label: &str, width: f32, body: El) -> El {
    let footer = (!OWN_CANCEL.contains(&key)).then(|| {
        row().w_full().pt(4.0).justify_end().child(
            ui::button(t, &format!("{key}-close"), "Close", |app, _| app.dialog = Dialog::None)
                .label(format!("Close {label}")),
        )
    });
    let panel = col()
        .key(key)
        .role("dialog")
        .label(label)
        .w_full()
        .max_w(width)
        .max_h(720.0)
        .padding(24.0)
        .gap(16.0)
        .radius(10.0)
        .fill(t.main)
        .border(1.0, t.border_strong)
        .modal(true, |app: &mut App| app.dialog = Dialog::None)
        .child(text(label.to_string()).font(ui::HEADING).color(t.text1).w_full().wrap())
        .child(col().w_full().shrink_by(1.0).min_h(0.0).scroll(rune::ScrollSpec { stick_bottom: false }).child(body))
        .children(footer);
    col()
        .key(format!("{key}-scrim"))
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .padding(16.0)
        .center()
        .fill(t.scrim)
        .child(panel)
}

/// A template as a card: a miniature of its first page, tinted with its colour, over
/// its name and what it is for.
fn template_card(t: &Theme, reading: rune::TextStyle, template: &Template) -> El {
    let chosen = template.clone();
    let tint = template.color.as_deref().and_then(crate::theme::css).unwrap_or(t.accent);
    let body = crate::preview::from_html(&template.content);
    let page =
        col().w_full().h(150.0).padding(14.0).pb(0.0).fill(tint.alpha(0.14)).clip_rounded(0.0).a11y_hidden().child(
            col()
                .w_full()
                .h(170.0)
                .px(16.0)
                .pt(14.0)
                .radius(4.0)
                .fill(t.main)
                .shadow(2.0, 8.0, rune::Color::BLACK.alpha(if t.dark { 0.4 } else { 0.1 }))
                .clip_rounded(4.0)
                .child(el().w(24.0).h(3.0).radius(2.0).fill(tint).mb(8.0))
                .child(crate::preview::page(t, &body, reading, 0.42, Some(7))),
        );
    col()
        .key(format!("template-{}", template.id))
        .role("button")
        .label(format!("{}: {}", template.name, template.description))
        .focusable(true)
        .w(284.0)
        .radius(10.0)
        .fill(t.main)
        .border(1.0, t.border)
        .clip_rounded(10.0)
        .hover(t.hover)
        .press_scale(0.98)
        .focus_ring(2.0, 1.0, t.focus)
        .pressable(move |app: &mut App, tx| {
            tx.instant();
            create_from(app, &chosen)
        })
        .child(page)
        .child(
            col()
                .w_full()
                .padding(14.0)
                .gap(4.0)
                .border_sides([1.0, 0.0, 0.0, 0.0], t.border)
                .a11y_hidden()
                .child(text(template.eyebrow.clone()).font(ui::SMALL).color(t.text3).truncate())
                .child(text(template.name.clone()).font(ui::LABEL).color(t.text1))
                .child(text(template.description.clone()).font(ui::SMALL).color(t.text2).wrap().max_lines(2).h(36.0)),
        )
}

fn templates_view(app: &App) -> El {
    let t = &app.theme;
    let reading = ui::prose(app.writing.reading);
    let mut grid = row().key("template-grid").gap(16.0).flex_wrap().w_full().focus_group();
    for template in templates() {
        grid = grid.child(template_card(t, reading, &template));
    }
    let body = col()
        .w_full()
        .gap(16.0)
        .child(text("Pick a starting point. Everything in it can be changed.").font(ui::BODY).color(t.text2))
        .child(
            col()
                .key("template-scroll")
                .w_full()
                .max_h(600.0)
                .scroll(rune::ScrollSpec { stick_bottom: false })
                .child(grid),
        );
    sheet(t, "templates", "New document", 940.0, body)
}

#[derive(Clone, Copy)]
enum DetailsField {
    Name,
    Filename,
    NewLabel,
}

fn details_edit(app: &mut App, field: DetailsField) -> &mut TextEdit {
    match (&mut app.dialog, field) {
        (Dialog::Details { title, .. }, DetailsField::Name) => title,
        (Dialog::Details { filename, .. }, DetailsField::Filename) => filename,
        (Dialog::Details { new_label, .. }, DetailsField::NewLabel) => new_label,
        _ => &mut app.scratch,
    }
}

/// A row of toggles chosen one at a time, the web's Selects for Kind and Status.
fn choice(
    t: &Theme,
    key: &str,
    label: &str,
    options: &[&'static str],
    current: &str,
    set: fn(&mut App, &'static str),
) -> El {
    let mut group = row().key(key.to_string()).role("radiogroup").label(label).gap(4.0).focus_group();
    for &option in options {
        group =
            group.child(ui::toggle(t, &format!("{key}-{option}"), option, option, current == option, move |app, _| {
                set(app, option)
            }));
    }
    group
}

fn details_view(app: &App, k: &Kit) -> El {
    let t = &app.theme;
    let Dialog::Details { title, filename, kind, status, labels, new_label, .. } = &app.dialog else { return col() };
    let kinds = choice(t, "kind", "Kind", &["Essay", "Chapter", "Notes", "Draft"], kind, |app, value| {
        if let Dialog::Details { kind, .. } = &mut app.dialog {
            *kind = value.to_string();
        }
    });
    let statuses = choice(t, "status", "Status", &["Drafts", "Revising", "Published"], status, |app, value| {
        if let Dialog::Details { status, .. } = &mut app.dialog {
            *status = value.to_string();
        }
    });
    let mut choices: Vec<String> = ["Essays", "Chapters", "Notes"]
        .into_iter()
        .map(String::from)
        .chain(crate::tags::sidebar_labels(app, &[]))
        .chain(labels.iter().cloned())
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();
    choices.sort_by_key(|l| l.to_lowercase());
    let mut chips = row().key("label-choice").gap(4.0).flex_wrap();
    for l in choices {
        let on = labels.contains(&l);
        let name = l.clone();
        chips = chips.child(ui::toggle(t, &format!("label-{l}"), &l, &l, on, move |app, _| {
            if let Dialog::Details { labels, .. } = &mut app.dialog {
                match labels.iter().position(|x| *x == name) {
                    Some(i) => {
                        labels.remove(i);
                    }
                    None => labels.push(name.clone()),
                }
            }
        }));
    }
    let field = |name: &str| text(name.to_string()).font(ui::SMALL).color(t.text3);
    let body = col()
        .gap(12.0)
        .w_full()
        .child(field("Name"))
        .child(
            TextInput::new(title)
                .label("Name")
                .placeholder("Untitled document")
                .on_edit(|app: &mut App| details_edit(app, DetailsField::Name))
                .build(k)
                .key("details-title"),
        )
        .child(field("File name"))
        .child(
            TextInput::new(filename)
                .label("File name")
                .on_edit(|app: &mut App| details_edit(app, DetailsField::Filename))
                .build(k)
                .key("details-filename"),
        )
        .child(field("Labels"))
        .child(chips)
        .child(
            row()
                .gap(8.0)
                .center_y()
                .child(
                    TextInput::new(new_label)
                        .placeholder("New label")
                        .label("New label")
                        .width(Some(240.0))
                        .on_edit(|app: &mut App| details_edit(app, DetailsField::NewLabel))
                        .on_submit(|app: &mut App, _| add_label(app))
                        .build(k)
                        .key("details-new-label"),
                )
                .child(ui::button(t, "details-add-label", "Add", |app, _| add_label(app))),
        )
        .child(field("Kind"))
        .child(kinds)
        .child(field("Status"))
        .child(statuses)
        .child(
            row()
                .gap(8.0)
                .justify_end()
                .w_full()
                .child(ui::button(t, "details-cancel", "Cancel", |app, _| app.dialog = Dialog::None))
                .child(ui::primary(t, "details-save", "Save changes", |app, _| save_details(app))),
        );
    sheet(t, "details", "Document details", 520.0, body)
}

fn purge_view(app: &App) -> El {
    let t = &app.theme;
    let Dialog::ConfirmPurge { id, title } = &app.dialog else { return col() };
    let id = id.clone();
    let body = col()
        .gap(16.0)
        .child(
            text(format!("“{title}” will be deleted forever. This cannot be undone."))
                .font(ui::BODY)
                .color(t.text2)
                .wrap(),
        )
        .child(
            row()
                .gap(8.0)
                .justify_end()
                .w_full()
                .child(ui::button(t, "purge-cancel", "Cancel", |app, _| app.dialog = Dialog::None))
                .child(ui::danger(t, "purge-confirm", "Delete forever", move |app, _| {
                    app.dialog = Dialog::None;
                    library::purge(app, id.clone());
                })),
        );
    sheet(t, "confirm-purge", "Delete forever?", 440.0, body)
}

fn bulk_view(app: &App) -> El {
    let t = &app.theme;
    let Dialog::ConfirmBulk { ids, op, message } = &app.dialog else { return col() };
    let (ids, op) = (ids.clone(), *op);
    let verb = match op {
        library::Bulk::Trash => "Move to Trash",
        library::Bulk::Restore => "Restore",
        library::Bulk::Purge => "Delete forever",
    };
    let body = row()
        .gap(8.0)
        .justify_end()
        .w_full()
        .child(ui::button(t, "bulk-cancel", "Cancel", |app, _| app.dialog = Dialog::None))
        .child(ui::danger(t, "bulk-confirm", verb, move |app, _| {
            app.dialog = Dialog::None;
            library::end_selection(&mut app.library);
            library::run_bulk(app, ids.clone(), op);
        }));
    sheet(t, "confirm-bulk", message, 440.0, body)
}

/// ShareDialog.jsx: a local-first document has no public link, so it is copied as
/// Markdown or plain text, or exported as a file.
fn share_view(app: &App, title: &str, copied: Option<(&'static str, f64)>) -> El {
    let t = &app.theme;
    let shown = copied.filter(|(_, at)| app.now < at + 1.6).map(|(id, _)| id);
    let action = |id: &'static str, label: &str, note: &str, state: &str, run: fn(&mut App, &mut Tx)| {
        row()
            .key(format!("share-{id}"))
            .role("button")
            .label(label.to_string())
            .focusable(true)
            .w_full()
            .px(12.0)
            .py(10.0)
            .gap(12.0)
            .center_y()
            .radius(3.0)
            .border(1.0, t.border)
            .hover(t.hover)
            .press(t.active)
            .focus_ring(2.0, 1.0, t.focus)
            .pressable(run)
            .child(
                col()
                    .grow(1.0)
                    .gap(2.0)
                    .child(text(label.to_string()).font(ui::LABEL).color(t.text1).a11y_hidden())
                    .child(text(note.to_string()).font(ui::SMALL).color(t.text3).a11y_hidden()),
            )
            .child(text(state.to_string()).key(format!("share-{id}-state")).font(ui::SMALL).color(t.text2))
    };
    let state = |id: &str| if shown == Some(id) { "Copied" } else { "Copy" };
    let title = if title.is_empty() { "Untitled document" } else { title };
    col()
        .key("share-body")
        .gap(8.0)
        .w_full()
        .child(text(format!("“{title}”")).font(ui::SMALL).color(t.text3))
        .child(
            text("Documents are stored on this computer, so there is no link to share. Copy the text or export a file instead.")
                .font(ui::BODY)
                .color(t.text2)
                .wrap(),
        )
        .child(action(
            "markdown",
            "Copy as Markdown",
            "Keeps headings, lists, tables and LaTeX.",
            state("markdown"),
            |app, tx| share_copy(app, "markdown", crate::editor::markdown(app), tx),
        ))
        .child(action(
            "text",
            "Copy plain text",
            "Text only, without formatting.",
            state("text"),
            |app, tx| share_copy(app, "text", crate::editor::plain_text(app), tx),
        ))
        .child(action("export", "Export a file…", "PDF, DOCX, Markdown, HTML or plain text.", "Export", |app, _| {
            if let Some(id) = app.editor.as_ref().map(|e| e.id.clone()) {
                app.dialog = Dialog::Export { id };
            }
        }))
}

fn share_copy(app: &mut App, id: &'static str, value: String, tx: &mut Tx) {
    tx.copy(value);
    if let Dialog::Share { copied } = &mut app.dialog {
        *copied = Some((id, app.now));
    }
    tx.wake_at(app.now + 1.65);
}

pub fn view(app: &App) -> Option<El> {
    if let Some(form) = crate::maps::new_view(app).or_else(|| crate::forms::view(app)) {
        return Some(form);
    }
    let k = Kit::neutral(app.theme.dark);
    match &app.dialog {
        Dialog::None => None,
        Dialog::Templates => Some(templates_view(app)),
        Dialog::Tags => Some(sheet(&app.theme, "tags", "Tags", 640.0, crate::tags::view(app))),
        Dialog::Card => crate::cards::view(app),
        Dialog::MapPreview { id, confirm } => crate::maps::preview(app, id, *confirm),
        Dialog::Preview { id, copied, body } => crate::preview::view(app, id, *copied, body.as_deref()),
        Dialog::Formula { latex, .. } => {
            Some(sheet(&app.theme, "formula", "Formula", 420.0, formula_view(app, &k, latex)))
        }
        Dialog::Details { .. } => Some(details_view(app, &k)),
        Dialog::ConfirmPurge { .. } => Some(purge_view(app)),
        Dialog::ConfirmBulk { .. } => Some(bulk_view(app)),
        Dialog::Export { id } => {
            Some(sheet(&app.theme, "export", "Export", 560.0, crate::transfer::export_view(&app.theme, id)))
        }
        Dialog::Share { copied } => app
            .editor
            .as_ref()
            .map(|ed| sheet(&app.theme, "share", "Share", 520.0, share_view(app, &ed.title, *copied))),
        Dialog::Comments { quote, .. } => app.editor.as_ref().map(|ed| {
            let k = Kit::neutral(app.theme.dark);
            sheet(
                &app.theme,
                "comments",
                "Comments",
                560.0,
                crate::comments::view(&app.theme, &k, quote, &app.comment_draft, &ed.comments),
            )
        }),
        Dialog::Versions { selected } => app.editor.as_ref().map(|ed| {
            sheet(
                &app.theme,
                "versions",
                "Version history",
                720.0,
                crate::versions::view(&app.theme, &ed.versions, selected.as_deref()),
            )
        }),
        Dialog::Prompt(inspect) => Some(sheet(
            &app.theme,
            "prompt-inspector",
            "Prompt inspector",
            560.0,
            crate::assistant::inspector_view(&app.theme, inspect),
        )),
        Dialog::Verify(check) => Some(sheet(
            &app.theme,
            "verify",
            "Citations, plagiarism and sources",
            760.0,
            col()
                .key("verify-scroll")
                .w_full()
                .max_h(600.0)
                .scroll(rune::ScrollSpec { stick_bottom: false })
                .child(crate::verify::view(&app.theme, check)),
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doc::html;

    #[test]
    fn every_template_seeds_into_an_editable_body() {
        let all = templates();
        assert_eq!(all.len(), 9);
        for t in all {
            assert!(html::to_prosemirror(&t.content).is_some(), "template {} would open read-only", t.id);
        }
    }
}
