//! Adding or editing a link or a knowledge entry, as a guided modal: a link's address,
//! then why it matters and its tags, then a review; an entry's kind, then its text, then
//! where it came from.

use quill_core::workspace::{self, Knowledge, Link};
use rune::{El, TextEdit, col, row, text};
use rune_kit::{Kit, TextArea, TextInput};

use crate::app::App;
use crate::guided::{self, labelled, summary};
use crate::ui::{self, Pressable};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum What {
    Link,
    Note,
}

pub struct Form {
    pub what: What,
    pub step: usize,
    pub editing: Option<String>,
    pub document: Option<String>,
    pub url: TextEdit,
    pub title: TextEdit,
    pub body: TextEdit,
    pub source: TextEdit,
    pub tags: TextEdit,
    pub kind: &'static str,
    pub shared: bool,
}

const LINK_STEPS: [&str; 3] = ["Address", "Details", "Review"];
const NOTE_STEPS: [&str; 3] = ["Kind", "Write", "Source"];

fn blank(what: What, document: Option<String>) -> Form {
    Form {
        what,
        step: 0,
        editing: None,
        shared: document.is_none(),
        document,
        url: TextEdit::new(""),
        title: TextEdit::new(""),
        body: TextEdit::new(""),
        source: TextEdit::new(""),
        tags: TextEdit::new(""),
        kind: "note",
    }
}

pub fn add_link(app: &mut App, document: Option<String>) {
    app.collect.form = Some(blank(What::Link, document));
}

pub fn add_note(app: &mut App, document: Option<String>) {
    app.collect.form = Some(blank(What::Note, document));
}

pub fn edit_link(app: &mut App, id: &str) {
    let Some(l) = app.collect.links.iter().find(|l| l.id == id).cloned() else { return };
    let mut f = blank(What::Link, l.document_id.clone());
    f.editing = Some(l.id);
    f.url = TextEdit::new(&l.url);
    f.title = TextEdit::new(&l.title);
    f.body = TextEdit::new(&l.note);
    f.tags = TextEdit::new(l.tags.join(", "));
    app.collect.form = Some(f);
}

pub fn edit_note(app: &mut App, id: &str) {
    let Some(k) = app.collect.knowledge.iter().find(|k| k.id == id).cloned() else { return };
    let mut f = blank(What::Note, k.document_id.clone());
    f.editing = Some(k.id);
    f.kind = workspace::KNOWLEDGE_KINDS.into_iter().find(|kind| *kind == k.kind).unwrap_or("note");
    f.title = TextEdit::new(&k.title);
    f.body = TextEdit::new(&k.body);
    f.source = TextEdit::new(&k.source);
    f.tags = TextEdit::new(k.tags.join(", "));
    f.shared = k.global;
    f.step = 1;
    app.collect.form = Some(f);
}

fn tags_of(field: &TextEdit) -> Vec<String> {
    field.text.split(',').map(|t| t.trim().to_string()).filter(|t| !t.is_empty()).collect()
}

/// An address as typed, with `https://` added when it has no scheme.
pub fn normalise(url: &str) -> String {
    let url = url.trim();
    if url.is_empty() || url.contains("://") || url.starts_with("mailto:") {
        url.to_string()
    } else {
        format!("https://{url}")
    }
}

fn close(app: &mut App) {
    app.collect.form = None;
}

fn back(app: &mut App) {
    if let Some(f) = app.collect.form.as_mut() {
        f.step = f.step.saturating_sub(1);
    }
}

fn goto(app: &mut App, i: usize) {
    if let Some(f) = app.collect.form.as_mut() {
        f.step = i;
    }
}

fn next(app: &mut App) {
    let Some(f) = app.collect.form.as_mut() else { return };
    let problem = match (f.what, f.step) {
        (What::Link, 0) if f.url.text.trim().is_empty() => Some("Add the link's address first"),
        (What::Link, 0) if normalise(&f.url.text).contains(' ') => Some("That address has a space in it"),
        (What::Note, 1) if f.title.text.trim().is_empty() && f.body.text.trim().is_empty() => {
            Some("Write a title or some text first")
        }
        _ => None,
    };
    if let Some(p) = problem {
        app.toast(p, true);
        return;
    }
    if f.what == What::Link && f.step == 0 {
        f.url = TextEdit::new(normalise(&f.url.text));
    }
    if f.step + 1 < 3 {
        f.step += 1;
        return;
    }
    save(app);
}

type Job = Box<dyn FnOnce(&crate::backend::Ctx) -> Result<(), String> + Send>;

fn save(app: &mut App) {
    let Some(f) = app.collect.form.take() else { return };
    let job: Job = match f.what {
        What::Link => {
            let link = Link {
                id: f.editing.clone().unwrap_or_default(),
                url: normalise(&f.url.text),
                title: f.title.text.trim().to_string(),
                note: f.body.text.trim().to_string(),
                tags: tags_of(&f.tags),
                document_id: f.document.clone(),
                ..Default::default()
            };
            Box::new(move |ctx| ctx.block(workspace::save_link(&ctx.pool, link)).map(|_| ()).map_err(|e| e.to_string()))
        }
        What::Note => {
            let entry = Knowledge {
                id: f.editing.clone().unwrap_or_default(),
                document_id: f.document.clone(),
                global: f.shared || f.document.is_none(),
                kind: f.kind.into(),
                title: f.title.text.trim().to_string(),
                body: f.body.text.trim().to_string(),
                source: f.source.text.trim().to_string(),
                tags: tags_of(&f.tags),
                ..Default::default()
            };
            Box::new(move |ctx| {
                ctx.block(workspace::save_knowledge(&ctx.pool, entry)).map(|_| ()).map_err(|e| e.to_string())
            })
        }
    };
    let saved = match (f.what, f.editing.is_some()) {
        (What::Link, false) => "Link saved",
        (What::Note, false) => "Added to your knowledge",
        _ => "Changes saved",
    };
    app.run(move |ctx| {
        let done = job(ctx);
        Box::new(move |app: &mut App| {
            match done {
                Ok(()) => app.toast(saved, false),
                Err(e) => app.toast(format!("Could not save it: {e}"), true),
            }
            crate::collect::reload(app);
        })
    })
}

fn input(
    k: &Kit,
    key: &str,
    edit: &TextEdit,
    label: &str,
    placeholder: &str,
    get: fn(&mut App) -> &mut TextEdit,
) -> El {
    TextInput::new(edit).label(label).placeholder(placeholder).width(None).on_edit(get).build(k).key(key)
}

fn area(
    k: &Kit,
    key: &str,
    edit: &TextEdit,
    label: &str,
    placeholder: &str,
    rows: usize,
    get: fn(&mut App) -> &mut TextEdit,
) -> El {
    TextArea::new(edit)
        .label(label)
        .placeholder(placeholder)
        .rows(rows)
        .return_inserts_newline(true)
        .on_edit(get)
        .build(k)
        .key(key)
}

fn form(app: &mut App) -> &mut Form {
    app.collect.form.as_mut().expect("form")
}

/// The tags already in use, as chips that add or remove themselves from the field.
fn tag_chips(app: &App, f: &Form) -> El {
    let t = &app.theme;
    let mut known: Vec<String> = app.library.tags.iter().map(|tag| tag.name.clone()).collect();
    for l in &app.collect.links {
        known.extend(l.tags.iter().cloned());
    }
    for k in &app.collect.knowledge {
        known.extend(k.tags.iter().cloned());
    }
    known.sort_by_key(|s| s.to_lowercase());
    known.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
    let chosen = tags_of(&f.tags);
    let mut chips = row().key("form-tag-chips").w_full().gap(6.0).flex_wrap();
    for name in known.into_iter().take(24) {
        let on = chosen.iter().any(|c| c.eq_ignore_ascii_case(&name));
        let flip = name.clone();
        chips = chips.child(
            row()
                .key(format!("form-tag-{name}"))
                .role("checkbox")
                .label(name.clone())
                .checked(on)
                .focusable(true)
                .h(28.0)
                .px(10.0)
                .gap(6.0)
                .center_y()
                .radius(14.0)
                .fill(if on { t.accent.alpha(0.16) } else { t.hover })
                .border(1.0, if on { t.accent } else { rune::Color::TRANSPARENT })
                .press_scale(0.96)
                .focus_ring(2.0, 1.0, t.focus)
                .pressable_app(move |app: &mut App| {
                    let f = form(app);
                    let mut tags = tags_of(&f.tags);
                    match tags.iter().position(|t| t.eq_ignore_ascii_case(&flip)) {
                        Some(i) => {
                            tags.remove(i);
                        }
                        None => tags.push(flip.clone()),
                    }
                    f.tags = TextEdit::new(tags.join(", "));
                })
                .children(on.then(|| rune::icon(&crate::icons::CHECK, 12.0).color(t.accent).a11y_hidden()))
                .child(text(name).font(ui::SMALL).color(t.text1).a11y_hidden()),
        );
    }
    chips
}

fn tags_field(app: &App, f: &Form, k: &Kit) -> El {
    col()
        .w_full()
        .gap(8.0)
        .child(input(k, "form-tags", &f.tags, "Tags", "Tags, separated by commas", |a| &mut form(a).tags))
        .child(tag_chips(app, f))
}

fn kind_card(app: &App, f: &Form, id: &'static str) -> El {
    let t = &app.theme;
    let (name, about, icon, hue) = match id {
        "source" => ("Source", "A paper, book or page to draw facts from", &crate::icons::BOOK, "#2e8a55"),
        "quote" => ("Quote", "Words worth keeping exactly as they were said", &crate::icons::QUOTES, "#d0661a"),
        _ => ("Note", "A thought, a fact, something to remember", &crate::icons::PEN, "#0e7f9e"),
    };
    let hue = crate::theme::css(hue).unwrap_or(t.accent);
    let on = f.kind == id;
    row()
        .key(format!("form-kind-{id}"))
        .role("radio")
        .label(name)
        .checked(on)
        .focusable(true)
        .w_full()
        .padding(14.0)
        .gap(14.0)
        .center_y()
        .radius(12.0)
        .border(if on { 2.0 } else { 1.0 }, if on { hue } else { t.border })
        .fill(if on { hue.alpha(0.08) } else { t.main })
        .hover_border(hue)
        .press_scale(0.98)
        .focus_ring(2.0, 1.0, t.focus)
        .pressable_app(move |app: &mut App| {
            let f = form(app);
            f.kind = id;
            f.step = 1;
        })
        .child(guided::icon_mark(t, icon, hue))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(text(name).font(ui::LABEL).color(t.text1))
                .child(text(about).font(ui::SMALL).color(t.text3).wrap()),
        )
        .child(ui::radio(t, on))
}

fn link_body(app: &App, f: &Form, k: &Kit) -> El {
    let t = &app.theme;
    match f.step {
        0 => col()
            .w_full()
            .gap(16.0)
            .child(labelled(
                t,
                "Address",
                Some("Paste the page's address."),
                input(k, "form-url", &f.url, "Address", "https://", |a| &mut form(a).url),
            ))
            .child(labelled(
                t,
                "Title",
                Some("Optional. The address is shown if you leave it empty."),
                input(k, "form-title", &f.title, "Title", "What the page is", |a| &mut form(a).title),
            )),
        1 => col()
            .w_full()
            .gap(16.0)
            .child(labelled(
                t,
                "Why it matters",
                Some("A line for future you, and for the assistant."),
                area(k, "form-body", &f.body, "Why it matters", "e.g. The survey's numbers for March", 3, |a| {
                    &mut form(a).body
                }),
            ))
            .child(labelled(t, "Tags", None, tags_field(app, f, k))),
        _ => col()
            .key("form-review")
            .w_full()
            .gap(2.0)
            .child(summary(t, "Address", f.url.text.trim().to_string()))
            .child(summary(t, "Title", f.title.text.trim().to_string()))
            .child(summary(t, "Why", f.body.text.trim().to_string()))
            .child(summary(t, "Tags", tags_of(&f.tags).join(", ")))
            .children(f.document.as_ref().map(|_| summary(t, "Saved for", "This document".into()))),
    }
}

fn note_body(app: &App, f: &Form, k: &Kit) -> El {
    let t = &app.theme;
    match f.step {
        0 => col()
            .key("form-kinds")
            .role("radiogroup")
            .label("Kind")
            .w_full()
            .gap(8.0)
            .children(workspace::KNOWLEDGE_KINDS.map(|id| kind_card(app, f, id))),
        1 => col()
            .w_full()
            .gap(16.0)
            .child(labelled(
                t,
                "Title",
                None,
                input(k, "form-title", &f.title, "Title", "A few words", |a| &mut form(a).title),
            ))
            .child(labelled(
                t,
                if f.kind == "quote" { "The quote" } else { "Text" },
                Some("The assistant reads this when it writes with you."),
                area(k, "form-body", &f.body, "Text", "What you want to remember", 5, |a| &mut form(a).body),
            )),
        _ => {
            let mut body = col()
                .w_full()
                .gap(16.0)
                .child(labelled(
                    t,
                    "Source",
                    Some("Where it came from: a link, a citation, a page."),
                    input(k, "form-source", &f.source, "Source", "Optional", |a| &mut form(a).source),
                ))
                .child(labelled(t, "Tags", None, tags_field(app, f, k)));
            if f.document.is_some() {
                body = body.child(
                    row()
                        .key("form-shared")
                        .role("switch")
                        .label("Share with every document")
                        .checked(f.shared)
                        .focusable(true)
                        .gap(10.0)
                        .center_y()
                        .pressable_app(|app: &mut App| {
                            let f = form(app);
                            f.shared = !f.shared;
                        })
                        .child(ui::switch(t, f.shared))
                        .child(
                            col()
                                .gap(2.0)
                                .child(text("Share with every document").font(ui::LABEL).color(t.text1))
                                .child(
                                    text("Otherwise only this document's assistant sees it.")
                                        .font(ui::SMALL)
                                        .color(t.text3),
                                ),
                        ),
                );
            }
            body
        }
    }
}

pub fn view(app: &App) -> Option<El> {
    let f = app.collect.form.as_ref()?;
    let t = &app.theme;
    let k = Kit::neutral(t.dark).with_fill_fields(true);
    let editing = f.editing.is_some();
    let (key, title, subtitle, mark, steps, finish, body) = match f.what {
        What::Link => (
            "link-form",
            if editing { "Edit link" } else { "Save a link" },
            "A reference to come back to, kept with your research.",
            guided::icon_mark(t, &crate::icons::LINK, crate::theme::css("#0e7f9e").unwrap_or(t.accent)),
            &LINK_STEPS,
            if editing { "Save" } else { "Save link" },
            link_body(app, f, &k),
        ),
        What::Note => (
            "note-form",
            if editing { "Edit knowledge" } else { "Add to your knowledge" },
            "Notes, sources and quotes the assistant can draw on.",
            guided::icon_mark(t, &crate::icons::BOOK, crate::theme::css("#2e8a55").unwrap_or(t.accent)),
            &NOTE_STEPS,
            if editing { "Save" } else { "Add it" },
            note_body(app, f, &k),
        ),
    };
    Some(guided::view(
        t,
        guided::Wizard {
            key,
            title: title.into(),
            subtitle: subtitle.into(),
            mark,
            steps,
            at: f.step,
            busy: false,
            finish,
            free: editing,
            width: 560.0,
        },
        body,
        None,
        guided::Actions { back, next, close, goto },
    ))
}
