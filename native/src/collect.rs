//! What a writer collects around their documents: saved links and the knowledge bank.
//! The same panels serve the library's Links and Knowledge pages (everything) and a
//! document's Notes view (what belongs to it, plus the shared pool).

use quill_core::workspace::{self, Knowledge, Link, MindMap, Scope};
use rune::{El, TextEdit, Tx, col, row, text};
use rune_kit::{Kit, TextInput};

use crate::app::App;
use crate::theme::Theme;
use crate::ui::{self, Pressable};

/// Which knowledge a list shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Filter {
    #[default]
    All,
    Shared,
}

#[derive(Default)]
pub struct Collect {
    pub links: Vec<Link>,
    pub knowledge: Vec<Knowledge>,
    pub maps: Vec<MindMap>,
    pub loaded: bool,
    pub link_query: TextEdit,
    pub note_query: TextEdit,
    pub filter: Filter,
    pub new_map: Option<crate::maps::NewMap>,
    /// The guided link or knowledge form, while it is open.
    pub form: Option<crate::forms::Form>,
}

/// Loads every link, knowledge entry and mind map.
pub fn reload(app: &App) {
    app.run(|ctx| {
        let links = ctx.block(workspace::list_links(&ctx.pool, None, "")).unwrap_or_default();
        let knowledge = ctx.block(workspace::list_knowledge(&ctx.pool, Scope::All, "")).unwrap_or_default();
        let maps = ctx.block(workspace::list_maps(&ctx.pool, None)).unwrap_or_default();
        Box::new(move |app: &mut App| {
            app.collect.links = links;
            app.collect.knowledge = knowledge;
            app.collect.maps = maps;
            app.collect.loaded = true;
        })
    });
}

/// Runs a change, toasting what went wrong, then reloads.
fn change(app: &mut App, job: impl FnOnce(&crate::backend::Ctx) -> Result<(), String> + Send + 'static) {
    app.run(move |ctx| {
        let result = job(ctx);
        Box::new(move |app: &mut App| {
            if let Err(e) = result {
                app.toast(format!("Could not save it: {e}"), true);
            }
            reload(app);
        })
    });
}

fn title_of(app: &App, id: &str) -> String {
    app.library.docs.iter().find(|d| d.id == id).map(|d| d.title.clone()).unwrap_or_else(|| "A document".into())
}

fn search_field(k: &Kit, key: &str, edit: &TextEdit, placeholder: &str, get: fn(&mut App) -> &mut TextEdit) -> El {
    TextInput::new(edit).placeholder(placeholder).label(placeholder).width(None).on_edit(get).build(k).key(key)
}

fn matches(words: &str, hay: &[&str]) -> bool {
    let hay = hay.join(" ").to_lowercase();
    words.split_whitespace().all(|w| hay.contains(&w.to_lowercase()))
}

// Links

/// Saved links with a form to add one: every link, or those saved for `document`.
pub fn links_panel(app: &App, document: Option<&str>) -> El {
    let t = &app.theme;
    let k = Kit::neutral(t.dark);
    let c = &app.collect;
    let doc = document.map(str::to_string);
    let add_doc = doc.clone();
    let add = ui::primary(t, "link-add", "Add link", move |app, _| crate::forms::add_link(app, add_doc.clone()));
    let query = c.link_query.text.trim();
    let shown: Vec<&Link> = c
        .links
        .iter()
        .filter(|l| document.is_none_or(|d| l.document_id.as_deref() == Some(d)))
        .filter(|l| matches(query, &[&l.url, &l.title, &l.note, &l.tags.join(" ")]))
        .collect();
    if !c.links.iter().any(|l| document.is_none_or(|d| l.document_id.as_deref() == Some(d))) {
        return ui::empty_state(
            t,
            "links-empty",
            &crate::icons::LINK,
            crate::theme::css("#0e7f9e").unwrap_or(t.accent),
            if document.is_some() { "No links for this document yet" } else { "Keep your references together" },
            "Save the pages, papers and sources you come back to. The assistant can use them when it writes with you.",
            Some(add),
        );
    }
    let mut list = col().key("link-list").role("list").label("Links").w_full().gap(8.0);
    if shown.is_empty() {
        list = list.child(text("No links match.").font(ui::BODY).color(t.text3).py(12.0));
    }
    for l in shown {
        list = list.child(link_row(app, l, document.is_none()));
    }
    col()
        .key("links-panel")
        .w_full()
        .gap(16.0)
        .child(
            row()
                .w_full()
                .gap(10.0)
                .center_y()
                .child(col().grow(1.0).min_w(0.0).child(search_field(
                    &k,
                    "link-search",
                    &c.link_query,
                    "Search links",
                    |a| &mut a.collect.link_query,
                )))
                .child(add),
        )
        .child(list)
}

fn link_row(app: &App, l: &Link, show_document: bool) -> El {
    let t = &app.theme;
    let (open, copy, edit, gone) = (l.url.clone(), l.url.clone(), l.id.clone(), l.id.clone());
    let mut meta = row().gap(6.0).flex_wrap().center_y();
    for tag in &l.tags {
        meta = meta.child(ui::pill(t, &format!("link-{}-tag-{tag}", l.id), tag, None));
    }
    if show_document && let Some(d) = &l.document_id {
        meta = meta.child(ui::pill(t, &format!("link-{}-doc", l.id), &title_of(app, d), None));
    }
    let title = if l.title.is_empty() { l.url.clone() } else { l.title.clone() };
    row()
        .key(format!("link-{}", l.id))
        .role("listitem")
        .label(title.clone())
        .w_full()
        .padding(14.0)
        .gap(12.0)
        .radius(12.0)
        .fill(t.main)
        .border(1.0, t.border)
        .shadow(1.0, 3.0, rune::Color::BLACK.alpha(if t.dark { 0.3 } else { 0.06 }))
        .hover_border(t.border_strong)
        .hover_scale(1.004)
        .child(
            row()
                .size(36.0, 36.0)
                .center()
                .radius(10.0)
                .fill(t.link().alpha(0.12))
                .child(rune::icon(&crate::icons::LINK, 17.0).color(t.link())),
        )
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(4.0)
                .child(text(title).font(ui::LABEL).color(t.text1).truncate())
                .child(text(l.url.clone()).font(ui::SMALL).color(t.link()).truncate())
                .children((!l.note.is_empty()).then(|| text(l.note.clone()).font(ui::SMALL).color(t.text2).wrap()))
                .child(meta),
        )
        .child(ui::icon_button(
            t,
            &format!("link-open-{}", l.id),
            &crate::icons::ARROWS_OUT,
            "Open link",
            move |app, tx: &mut Tx| {
                if let Err(e) = tx.open_url(&open) {
                    app.toast(format!("Could not open the link: {e}"), true);
                }
            },
        ))
        .child(ui::icon_button(
            t,
            &format!("link-copy-{}", l.id),
            &crate::icons::FILE_TEXT,
            "Copy address",
            move |app, tx: &mut Tx| {
                tx.copy(copy.clone());
                app.toast("Address copied", false);
            },
        ))
        .child(ui::icon_button(t, &format!("link-edit-{}", l.id), &crate::icons::PEN, "Edit link", move |app, _| {
            crate::forms::edit_link(app, &edit)
        }))
        .child(ui::icon_button(
            t,
            &format!("link-delete-{}", l.id),
            &crate::icons::TRASH,
            "Delete link",
            move |app, _| {
                let id = gone.clone();
                change(app, move |ctx| ctx.block(workspace::delete_link(&ctx.pool, &id)).map_err(|e| e.to_string()))
            },
        ))
}

// Knowledge

fn kind_color(t: &Theme, kind: &str) -> rune::Color {
    let hex = match kind {
        "source" => "#2e8a55",
        "quote" => "#d0661a",
        _ => "#0e7f9e",
    };
    crate::theme::css(hex).unwrap_or(t.accent)
}

fn kind_name(kind: &str) -> &'static str {
    match kind {
        "source" => "Source",
        "quote" => "Quote",
        _ => "Note",
    }
}

/// The knowledge bank with a form to add to it: everything, or for `document` its own
/// entries and the shared pool.
pub fn knowledge_panel(app: &App, document: Option<&str>) -> El {
    let t = &app.theme;
    let k = Kit::neutral(t.dark);
    let c = &app.collect;
    let doc = document.map(str::to_string);
    let add_doc = doc.clone();
    let add = ui::primary(t, "note-add", "Add knowledge", move |app, _| crate::forms::add_note(app, add_doc.clone()));
    let query = c.note_query.text.trim();
    let shown: Vec<&Knowledge> = c
        .knowledge
        .iter()
        .filter(|e| document.is_none_or(|d| e.global || e.document_id.as_deref() == Some(d)))
        .filter(|e| c.filter == Filter::All || e.global)
        .filter(|e| matches(query, &[&e.title, &e.body, &e.source, &e.tags.join(" ")]))
        .collect();
    let filters = [(Filter::All, "All"), (Filter::Shared, "Shared")].map(|(f, name)| {
        ui::segment(
            t,
            "note-filter",
            &format!("note-filter-{}", name.to_lowercase()),
            name,
            c.filter == f,
            move |app, _| app.collect.filter = f,
        )
    });
    if !c.knowledge.iter().any(|e| document.is_none_or(|d| e.global || e.document_id.as_deref() == Some(d))) {
        return ui::empty_state(
            t,
            "knowledge-empty",
            &crate::icons::BOOK,
            crate::theme::css("#2e8a55").unwrap_or(t.accent),
            if document.is_some() { "Nothing known about this document yet" } else { "Build your knowledge bank" },
            "Notes, sources and quotes you add here are what the assistant draws on, so it writes from your research.",
            Some(add),
        );
    }
    let mut list = col().key("note-list").role("list").label("Knowledge").w_full().gap(10.0);
    if shown.is_empty() {
        list = list.child(text("Nothing matches.").font(ui::BODY).color(t.text3).py(12.0));
    }
    for e in shown {
        list = list.child(note_card(app, e, document));
    }
    col()
        .key("knowledge-panel")
        .w_full()
        .gap(16.0)
        .child(
            row()
                .w_full()
                .gap(10.0)
                .center_y()
                .flex_wrap()
                .child(col().grow(1.0).min_w(200.0).child(search_field(
                    &k,
                    "note-search",
                    &c.note_query,
                    "Search knowledge",
                    |a| &mut a.collect.note_query,
                )))
                .child(ui::segmented(t, "note-filter", "Show", filters))
                .child(add),
        )
        .child(list)
}

fn note_card(app: &App, e: &Knowledge, document: Option<&str>) -> El {
    let t = &app.theme;
    let (share, edit, gone) = (e.id.clone(), e.id.clone(), e.id.clone());
    let global = e.global;
    let mut badges =
        row().gap(6.0).center_y().child(ui::pill(t, &format!("note-{}-kind", e.id), kind_name(&e.kind), None));
    if e.global {
        badges = badges.child(ui::pill(t, &format!("note-{}-shared", e.id), "Shared", Some(true)));
    }
    if let Some(d) = e.document_id.as_deref().filter(|d| document != Some(*d)) {
        badges = badges.child(ui::pill(t, &format!("note-{}-doc", e.id), &title_of(app, d), None));
    }
    for tag in &e.tags {
        badges = badges.child(ui::pill(t, &format!("note-{}-tag-{tag}", e.id), tag, None));
    }
    let can_unshare = e.document_id.is_some();
    col()
        .key(format!("note-{}", e.id))
        .role("listitem")
        .label(if e.title.is_empty() { e.body.clone() } else { e.title.clone() })
        .w_full()
        .padding(16.0)
        .pl(18.0)
        .gap(8.0)
        .radius(12.0)
        .fill(t.main)
        .border(1.0, t.border)
        .border_sides([0.0, 0.0, 0.0, 4.0], kind_color(t, &e.kind))
        .shadow(1.0, 3.0, rune::Color::BLACK.alpha(if t.dark { 0.3 } else { 0.06 }))
        .hover_border(t.border_strong)
        .child(
            row()
                .w_full()
                .gap(8.0)
                .center_y()
                .child(badges.grow(1.0))
                .children(can_unshare.then(|| {
                    row()
                        .key(format!("note-share-{}", e.id))
                        .role("switch")
                        .label("Shared with every document")
                        .checked(global)
                        .focusable(true)
                        .gap(8.0)
                        .center_y()
                        .pressable_app(move |app: &mut App| {
                            let id = share.clone();
                            change(app, move |ctx| {
                                ctx.block(workspace::set_knowledge_global(&ctx.pool, &id, !global))
                                    .map_err(|e| e.to_string())
                            })
                        })
                        .child(text("Shared").font(ui::SMALL).color(t.text3))
                        .child(ui::switch(t, global))
                }))
                .child(ui::icon_button(
                    t,
                    &format!("note-edit-{}", e.id),
                    &crate::icons::PEN,
                    "Edit entry",
                    move |app, _| crate::forms::edit_note(app, &edit),
                ))
                .child(ui::icon_button(
                    t,
                    &format!("note-delete-{}", e.id),
                    &crate::icons::TRASH,
                    "Delete entry",
                    move |app, _| {
                        let id = gone.clone();
                        change(app, move |ctx| {
                            ctx.block(workspace::delete_knowledge(&ctx.pool, &id)).map_err(|e| e.to_string())
                        })
                    },
                )),
        )
        .children((!e.title.is_empty()).then(|| text(e.title.clone()).font(ui::LABEL).color(t.text1).wrap()))
        .children((!e.body.is_empty()).then(|| {
            let style = if e.kind == "quote" { rune::TextStyle { italic: true, ..ui::BODY } } else { ui::BODY };
            text(e.body.clone()).font(style).color(t.text2).wrap().max_lines(6)
        }))
        .children((!e.source.is_empty()).then(|| text(e.source.clone()).font(ui::SMALL).color(t.text3).truncate()))
}

/// Recent's quick-start cards: where the links, the knowledge bank and the maps live,
/// with how much each holds.
pub fn quick_start(app: &App) -> El {
    let t = &app.theme;
    let c = &app.collect;
    let tile = |key: &str, icon: &'static rune::Icon, name: &str, count: usize, nav: crate::library::Nav, hue: &str| {
        let hue = crate::theme::css(hue).unwrap_or(t.accent);
        let count = match count {
            0 => "Nothing yet".to_string(),
            1 => "1 item".to_string(),
            n => format!("{n} items"),
        };
        row()
            .key(key.to_string())
            .role("button")
            .label(name.to_string())
            .focusable(true)
            .grow(1.0)
            .min_w(0.0)
            .padding(14.0)
            .gap(12.0)
            .center_y()
            .radius(12.0)
            .fill(t.main)
            .border(1.0, t.border)
            .shadow(1.0, 3.0, rune::Color::BLACK.alpha(if t.dark { 0.3 } else { 0.06 }))
            .hover_border(hue.alpha(0.6))
            .hover_scale(1.015)
            .press_scale(0.98)
            .focus_ring(2.0, 1.0, t.focus)
            .pressable_app(move |app: &mut App| app.library.nav = nav.clone())
            .child(
                row()
                    .size(38.0, 38.0)
                    .center()
                    .radius(10.0)
                    .fill(hue.alpha(if t.dark { 0.25 } else { 0.13 }))
                    .child(rune::icon(icon, 18.0).color(hue))
                    .a11y_hidden(),
            )
            .child(
                col()
                    .min_w(0.0)
                    .gap(2.0)
                    .a11y_hidden()
                    .child(text(name.to_string()).font(ui::LABEL).color(t.text1))
                    .child(text(count).font(ui::SMALL).color(t.text3)),
            )
    };
    row()
        .key("quick-start")
        .w_full()
        .gap(12.0)
        .px(28.0)
        .pb(16.0)
        .child(tile("quick-links", &crate::icons::LINK, "Links", c.links.len(), crate::library::Nav::Links, "#0e7f9e"))
        .child(tile(
            "quick-knowledge",
            &crate::icons::BOOK,
            "Knowledge",
            c.knowledge.len(),
            crate::library::Nav::Knowledge,
            "#2e8a55",
        ))
        .child(tile("quick-maps", &crate::icons::MAP, "Mind maps", c.maps.len(), crate::library::Nav::Maps, "#6d4ee6"))
}

/// A page of the library holding one panel, padded like the document grid.
pub fn page(body: El) -> El {
    col().w_full().px(28.0).pb(40.0).max_w(960.0).child(body)
}
