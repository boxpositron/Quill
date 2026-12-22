use crate::ui::Pressable;
use std::collections::BTreeSet;

use quill_core::documents::{self, Document};
use rune::{Cx, El, TextEdit, Tx, col, el, row, text};
use rune_kit::{Kit, TextInput};

use crate::app::App;
use crate::backend::Ctx;
use crate::editor;
use crate::reveal::{self, Wave};
use crate::theme::Theme;
use crate::ui;

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub enum Nav {
    #[default]
    Home,
    All,
    Status(&'static str),
    Label(String),
    Trash,
}

const STATUSES: [&str; 3] = ["Drafts", "Revising", "Published"];
const DEFAULT_LABELS: [&str; 3] = ["Essays", "Chapters", "Notes"];

pub struct Library {
    pub docs: Vec<Document>,
    pub trashed: Vec<Document>,
    pub nav: Nav,
    pub search: TextEdit,
    pub oldest_first: bool,
    pub list_layout: bool,
    /// The grid's density: the saved `density` setting, which the toolbar's toggle
    /// overrides until the next launch, as the web's does.
    pub compact: bool,
    pub loaded: bool,
    pub selecting: bool,
    pub selected: BTreeSet<String>,
    pub menu: Option<TileMenu>,
    /// When the grid's entrance (`crate::reveal`) started; `None` starts it on the next
    /// frame, as the web's grid remounting on its key does.
    pub reveal_at: Option<f64>,
    /// The web's remount key: the layout, the density and whether this is the trash.
    pub reveal_key: (bool, bool, bool),
}

#[derive(Clone, Debug, PartialEq)]
pub struct TileMenu {
    pub id: String,
    pub title: String,
    pub x: f32,
    pub y: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bulk {
    Trash,
    Restore,
    Purge,
}

impl Default for Library {
    fn default() -> Self {
        Library {
            docs: Vec::new(),
            trashed: Vec::new(),
            nav: Nav::Home,
            search: TextEdit::new(""),
            oldest_first: false,
            list_layout: false,
            compact: false,
            loaded: false,
            selecting: false,
            selected: BTreeSet::new(),
            menu: None,
            reveal_at: None,
            reveal_key: (false, false, false),
        }
    }
}

/// Starts the grid's entrance when the library comes back or its key changes, and
/// keeps the frames coming while it runs.
pub fn tick(app: &mut App, now: f64, tx: &mut Tx) -> bool {
    if app.screen != crate::app::Screen::Library {
        return false;
    }
    let lib = &mut app.library;
    let key = (lib.list_layout, lib.compact, lib.nav == Nav::Trash);
    if key != lib.reveal_key {
        lib.reveal_key = key;
        lib.reveal_at = None;
    }
    let since = now - *lib.reveal_at.get_or_insert(now);
    if since < reveal::LENGTH {
        tx.wake_at(now + 1.0 / 30.0);
        true
    } else {
        since < reveal::LENGTH + 0.1
    }
}

fn split(all: Vec<Document>) -> (Vec<Document>, Vec<Document>) {
    all.into_iter().partition(|d| d.deleted_at.is_none())
}

pub fn load_now(app: &mut App, ctx: &Ctx) {
    match ctx.block(documents::list(&ctx.pool, true)) {
        Ok(all) => {
            (app.library.docs, app.library.trashed) = split(all);
            app.library.loaded = true;
        }
        Err(e) => app.toast(format!("Could not read the library: {e}"), true),
    }
}

pub fn refresh(app: &App) {
    app.run(|ctx| {
        let listed = ctx.block(documents::list(&ctx.pool, true));
        Box::new(move |app: &mut App| match listed {
            Ok(all) => {
                let before = app.library.docs.len();
                (app.library.docs, app.library.trashed) = split(all);
                app.library.loaded = true;
                if app.library.docs.len() != before {
                    crate::profile::automatic(app);
                }
            }
            Err(e) => app.toast(format!("Could not read the library: {e}"), true),
        })
    });
}

pub fn trash(app: &mut App, id: String) {
    app.run(move |ctx| {
        let done = ctx.block(documents::soft_delete(&ctx.pool, &id));
        Box::new(move |app: &mut App| {
            match done {
                Ok(()) => app.toast("Moved to Trash", false),
                Err(e) => app.toast(format!("Could not move it to Trash: {e}"), true),
            }
            refresh(app);
        })
    });
}

fn restore(app: &mut App, id: String) {
    app.run(move |ctx| {
        let done = ctx.block(documents::restore(&ctx.pool, &id));
        Box::new(move |app: &mut App| {
            match done {
                Ok(_) => app.toast("Restored", false),
                Err(e) => app.toast(format!("Could not restore it: {e}"), true),
            }
            refresh(app);
        })
    });
}

pub fn purge(app: &mut App, id: String) {
    app.run(move |ctx| {
        let done = ctx.block(documents::purge(&ctx.pool, &id));
        Box::new(move |app: &mut App| {
            match done {
                Ok(()) => app.toast("Deleted forever", false),
                Err(e) => app.toast(format!("Could not delete it: {e}"), true),
            }
            refresh(app);
        })
    });
}

pub fn end_selection(lib: &mut Library) {
    lib.selecting = false;
    lib.selected.clear();
}

fn select_only(app: &mut App, id: &str) {
    app.library.selecting = true;
    app.library.selected = BTreeSet::from([id.to_string()]);
}

fn documents_phrase(n: usize) -> String {
    format!("{n} document{}", if n == 1 { "" } else { "s" })
}

/// `runBulk` in Library.jsx: Restore runs at once, the others ask first.
fn ask_bulk(app: &mut App, op: Bulk) {
    let ids: Vec<String> = app.library.selected.iter().cloned().collect();
    if ids.is_empty() {
        return;
    }
    let message = match op {
        Bulk::Restore => {
            end_selection(&mut app.library);
            return run_bulk(app, ids, op);
        }
        Bulk::Trash => format!("Move {} to Trash?", documents_phrase(ids.len())),
        Bulk::Purge => format!("Delete {} forever?", documents_phrase(ids.len())),
    };
    app.dialog = crate::dialogs::Dialog::ConfirmBulk { ids, op, message };
}

pub fn run_bulk(app: &mut App, ids: Vec<String>, op: Bulk) {
    app.run(move |ctx| {
        let failed: Vec<String> = ids
            .iter()
            .filter_map(|id| {
                match op {
                    Bulk::Trash => ctx.block(documents::soft_delete(&ctx.pool, id)),
                    Bulk::Restore => ctx.block(documents::restore(&ctx.pool, id)).map(drop),
                    Bulk::Purge => ctx.block(documents::purge(&ctx.pool, id)),
                }
                .err()
                .map(|e| e.to_string())
            })
            .collect();
        let done = ids.len() - failed.len();
        Box::new(move |app: &mut App| {
            match failed.first() {
                Some(e) => app.toast(format!("{} could not be changed: {e}", documents_phrase(failed.len())), true),
                None => app.toast(
                    match op {
                        Bulk::Trash => format!("Moved {} to Trash", documents_phrase(done)),
                        Bulk::Restore => format!("Restored {}", documents_phrase(done)),
                        Bulk::Purge => format!("Deleted {} forever", documents_phrase(done)),
                    },
                    false,
                ),
            }
            refresh(app);
        })
    });
}

fn press_tile(app: &mut App, id: &str, tx: &mut Tx) {
    let lib = &mut app.library;
    if lib.selecting {
        if !lib.selected.remove(id) {
            lib.selected.insert(id.to_string());
        }
    } else if lib.nav == Nav::Trash {
        restore(app, id.to_string());
    } else {
        tx.instant();
        editor::open(app, id.to_string());
    }
}

fn tile_label(lib: &Library, doc: &Document) -> String {
    if lib.selecting {
        format!("{} {}", if lib.selected.contains(&doc.id) { "Deselect" } else { "Select" }, doc.title)
    } else if lib.nav == Nav::Trash {
        format!("Restore {}", doc.title)
    } else {
        format!("Open {}", doc.title)
    }
}

fn open_menu(app: &mut App, id: &str, x: f32, y: f32) {
    if app.library.selecting {
        return;
    }
    let title = app.library.docs.iter().chain(&app.library.trashed).find(|d| d.id == id).map(|d| d.title.clone());
    app.library.menu = title.map(|title| TileMenu { id: id.to_string(), title, x, y });
}

fn menu_item(t: &Theme, key: &str, label: &str, danger: bool, run: impl Fn(&mut App, &mut Tx) + 'static) -> El {
    row()
        .key(key)
        .role("menuitem")
        .label(label)
        .focusable(true)
        .w_full()
        .h(30.0)
        .px(10.0)
        .center_y()
        .radius(3.0)
        .hover(t.hover)
        .press(t.active)
        .focus_ring(2.0, 1.0, t.focus)
        .pressable(move |app: &mut App, tx| {
            app.library.menu = None;
            run(app, tx)
        })
        .child(text(label.to_string()).font(ui::BODY).color(if danger { t.danger } else { t.text1 }).a11y_hidden())
}

/// The tile's context menu (`tile-context` in Library.jsx), drawn by the app: Linux has no
/// native pop-up menu in Rune.
fn menu_view(t: &Theme, menu: &TileMenu, trash: bool) -> El {
    let id = menu.id.clone();
    let mut list = col()
        .key("tile-menu")
        .role("menu")
        .label(format!("Actions for {}", menu.title))
        .absolute(menu.x, menu.y)
        .w(184.0)
        .padding(4.0)
        .gap(2.0)
        .radius(4.0)
        .fill(t.main)
        .border(1.0, t.border_strong)
        .modal(true, |app: &mut App| app.library.menu = None);
    let (a, b, c) = (id.clone(), id.clone(), id.clone());
    if trash {
        list = list
            .child(menu_item(t, "menu-select", "Select", false, move |app, _| select_only(app, &a)))
            .child(menu_item(t, "menu-restore", "Restore", false, move |app, _| restore(app, b.clone())))
            .child(menu_item(t, "menu-purge", "Delete forever", true, move |app, _| {
                crate::dialogs::confirm_purge(app, &c)
            }));
    } else {
        let (d, e, title) = (id.clone(), id.clone(), menu.title.clone());
        list = list
            .child(menu_item(t, "menu-open", "Open", false, move |app, tx| {
                tx.instant();
                editor::open(app, a.clone())
            }))
            .child(menu_item(t, "menu-details", "Details", false, move |app, _| crate::dialogs::open_details(app, &b)))
            .child(menu_item(t, "menu-download", "Download", false, move |app, tx| {
                tx.instant();
                editor::open(app, c.clone());
                app.dialog = crate::dialogs::Dialog::Export { id: c.clone() };
            }))
            .child(menu_item(t, "menu-select", "Select", false, move |app, _| select_only(app, &d)))
            .child(menu_item(t, "menu-trash", "Move to Trash", true, move |app, _| {
                app.dialog = crate::dialogs::Dialog::ConfirmBulk {
                    ids: vec![e.clone()],
                    op: Bulk::Trash,
                    message: format!("Move “{title}” to Trash?"),
                }
            }));
    }
    el().key("menu-layer")
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .on_press(|app: &mut App| app.library.menu = None)
        .on_secondary_press(|app: &mut App, _, _| app.library.menu = None)
        .child(list)
}

fn selection_bar(t: &Theme, lib: &Library) -> El {
    let mut bar = row()
        .key("library-selection")
        .role("toolbar")
        .label("Selected documents")
        .gap(8.0)
        .center_y()
        .child(text(format!("{} selected", lib.selected.len())).key("selected-count").font(ui::LABEL).color(t.text1))
        .child(ui::button(t, "select-all", "Select all", |app, _| {
            let ids: BTreeSet<String> = visible(&app.library).iter().map(|d| d.id.clone()).collect();
            app.library.selected = ids;
        }));
    if lib.nav == Nav::Trash {
        bar = bar
            .child(ui::button(t, "bulk-restore", "Restore", |app, _| ask_bulk(app, Bulk::Restore)))
            .child(ui::danger(t, "bulk-purge", "Delete forever", |app, _| ask_bulk(app, Bulk::Purge)));
    } else {
        bar = bar.child(ui::danger(t, "bulk-trash", "Move to Trash", |app, _| ask_bulk(app, Bulk::Trash)));
    }
    bar.child(ui::button(t, "select-cancel", "Cancel", |app, _| end_selection(&mut app.library)))
}

pub fn labels(lib: &Library) -> Vec<String> {
    let mut set: BTreeSet<String> = DEFAULT_LABELS.iter().map(|s| s.to_string()).collect();
    for d in &lib.docs {
        set.extend(d.collections.iter().cloned());
    }
    set.into_iter().collect()
}

/// `html` with its headings taken out, for a card's excerpt: a heading run into the text
/// after it reads as one sentence, and the first one usually repeats the title.
fn without_headings(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(at) = rest.find("<h").filter(|&i| rest.as_bytes().get(i + 2).is_some_and(u8::is_ascii_digit)) {
        out.push_str(&rest[..at]);
        let level = rest.as_bytes()[at + 2] as char;
        let close = format!("</h{level}>");
        match rest[at..].find(&close) {
            Some(end) => rest = &rest[at + end + close.len()..],
            None => {
                rest = "";
            }
        }
    }
    out.push_str(rest);
    out
}

pub fn plain_text(doc: &Document) -> String {
    ui::strip_html(&doc.content)
}

fn matches(doc: &Document, query: &str) -> bool {
    if query.is_empty() {
        return true;
    }
    let q = query.to_lowercase();
    doc.title.to_lowercase().contains(&q)
        || doc.kind.to_lowercase().contains(&q)
        || doc.collections.iter().any(|c| c.to_lowercase().contains(&q))
        || plain_text(doc).to_lowercase().contains(&q)
}

pub fn visible(lib: &Library) -> Vec<&Document> {
    let source = if lib.nav == Nav::Trash { &lib.trashed } else { &lib.docs };
    let query = lib.search.text.trim();
    let mut docs: Vec<&Document> = source
        .iter()
        .filter(|d| match &lib.nav {
            Nav::Home | Nav::All | Nav::Trash => true,
            Nav::Status(s) => d.status == *s,
            Nav::Label(l) => d.collections.iter().any(|c| c == l),
        })
        .filter(|d| matches(d, query))
        .collect();
    if lib.oldest_first {
        docs.reverse();
    }
    docs
}

fn nav_title(nav: &Nav) -> String {
    match nav {
        Nav::Home => "Library".into(),
        Nav::All => "All documents".into(),
        Nav::Status(s) => s.to_string(),
        Nav::Label(l) => l.clone(),
        Nav::Trash => "Trash".into(),
    }
}

fn nav_item(t: &Theme, key: String, label: String, count: usize, nav: Nav, current: &Nav) -> El {
    let on = *current == nav;
    row()
        .key(key)
        .role("tab")
        .label(label.clone())
        .checked(on)
        .focusable(true)
        .h(30.0)
        .px(10.0)
        .center_y()
        .justify_between()
        .radius(3.0)
        .fill(if on { t.active } else { rune::Color::TRANSPARENT })
        .hover(t.hover)
        .press(t.active)
        .focus_ring(2.0, 1.0, t.focus)
        .pressable_app(move |app: &mut App| {
            app.library.nav = nav.clone();
            app.library.menu = None;
            end_selection(&mut app.library);
        })
        .child(text(label).font(ui::LABEL).color(if on { t.text1 } else { t.text2 }).a11y_hidden())
        .child(text(count.to_string()).font(ui::SMALL).color(t.text3).a11y_hidden())
}

fn group(t: &Theme, title: &str) -> El {
    text(title.to_uppercase()).font(ui::SMALL).color(t.text3).pl(10.0).pt(14.0).pb(4.0)
}

fn sidebar(app: &App) -> El {
    let t = &app.theme;
    let lib = &app.library;
    let nav = &lib.nav;
    let mut items = col()
        .key("library-nav")
        .role("tablist")
        .gap(2.0)
        .child(nav_item(t, "nav-home".into(), "Library".into(), lib.docs.len(), Nav::Home, nav))
        .child(nav_item(t, "nav-all".into(), "All documents".into(), lib.docs.len(), Nav::All, nav))
        .child(group(t, "Status"));
    for s in STATUSES {
        let n = lib.docs.iter().filter(|d| d.status == s).count();
        items = items.child(nav_item(t, format!("nav-status-{s}"), s.into(), n, Nav::Status(s), nav));
    }
    items = items.child(group(t, "Labels"));
    for l in labels(lib) {
        let n = lib.docs.iter().filter(|d| d.collections.contains(&l)).count();
        items = items.child(nav_item(t, format!("nav-label-{l}"), l.clone(), n, Nav::Label(l), nav));
    }
    col()
        .key("sidebar")
        .w(256.0)
        .h_full()
        .fill(crate::backgrounds::surface(app, t.sidebar))
        .border_sides([0.0, 1.0, 0.0, 0.0], t.border)
        .padding(12.0)
        .gap(8.0)
        .child(text("kahku").font(ui::DISPLAY).color(t.text1).pl(10.0).pt(6.0).pb(10.0))
        .child(
            col().key("nav-scroll").grow(1.0).min_h(0.0).scroll(rune::ScrollSpec { stick_bottom: false }).child(items),
        )
        .child(nav_item(t, "nav-trash".into(), "Trash".into(), lib.trashed.len(), Nav::Trash, nav))
        .child(ui::button(t, "open-settings", "Settings", crate::settings::open))
}

fn cover(doc: &Document) -> rune::Color {
    if let Some(c) = doc.color.as_deref().and_then(crate::theme::css) {
        return c;
    }
    let hash = doc.id.bytes().fold(0u32, |h, b| h.wrapping_mul(31).wrapping_add(b as u32));
    rune::oklch(0.55, 0.05, (hash % 360) as f32)
}

fn tile(t: &Theme, lib: &Library, doc: &Document, wave: Wave, at: (f32, f32)) -> El {
    let trash_view = lib.nav == Nav::Trash;
    let chosen = lib.selected.contains(&doc.id);
    let id = doc.id.clone();
    let words = ui::strip_html(&without_headings(&doc.content));
    let excerpt = if words.trim().is_empty() { "No text yet".to_string() } else { ui::excerpt(&words, 240) };
    let edition = if trash_view { format!("Deleted · {}", doc.kind) } else { doc.kind.clone() };
    let open_id = id.clone();
    let (w, h) = tile_size(lib);
    let centre = |y: f32| (at.0 + w / 2.0, at.1 + y);
    let lines = if lib.compact { 4 } else { 7 };
    let body = col()
        .key(format!("sheet-{id}"))
        .grow(1.0)
        .min_h(0.0)
        .padding(14.0)
        .gap(8.0)
        .child(el().h(3.0).w(36.0).radius(2.0).fill(cover(doc)).a11y_hidden())
        .child(wave.text(doc.title.clone(), centre(40.0), ui::COVER, t.text1, |e| e.wrap().max_lines(3)))
        .child(wave.text(excerpt, centre(h / 2.0), ui::SMALL, t.text3, |e| e.wrap().max_lines(lines)).grow(1.0))
        .child(wave.text(edition, centre(h - 60.0), ui::SMALL, t.text2, |e| e));
    let mut actions = row().key(format!("tile-actions-{id}")).gap(2.0).px(6.0).pb(6.0);
    if trash_view {
        let (r, p) = (id.clone(), id.clone());
        actions = actions
            .child(ui::button(t, &format!("restore-{id}"), "Restore", move |app, _| restore(app, r.clone())))
            .child(ui::button(t, &format!("purge-{id}"), "Delete forever", move |app, _| {
                crate::dialogs::confirm_purge(app, &p)
            }));
    } else {
        let (d, info) = (id.clone(), id.clone());
        actions = actions
            .child(ui::quiet(t, &format!("details-{id}"), "Details", move |app, _| {
                crate::dialogs::open_details(app, &info)
            }))
            .child(ui::quiet(t, &format!("trash-{id}"), "Trash", move |app, _| trash(app, d.clone())));
    }
    let mut card = col()
        .key(format!("doc-{id}"))
        .w(w)
        .h(h)
        .radius(3.0)
        .fill(t.main)
        .border(if chosen { 2.0 } else { 1.0 }, if chosen { t.accent } else { t.border })
        .clip_rounded(3.0)
        .child(body)
        .child(actions);
    let menu_id = open_id.clone();
    let mut press = el()
        .key(format!("open-{}", doc.id))
        .absolute(0.0, 0.0)
        .w_full()
        .h(h - 46.0)
        .role("button")
        .label(tile_label(lib, doc))
        .focusable(true)
        .focus_ring(2.0, 1.0, t.focus)
        .hover(t.hover)
        .press(t.active)
        .pressable(move |app: &mut App, tx| press_tile(app, &open_id, tx))
        .on_secondary_press(move |app: &mut App, p, _| open_menu(app, &menu_id, p.x, p.y));
    if lib.selecting {
        press = press.checked(chosen);
    }
    card = card.child(press);
    card
}

fn list_row(t: &Theme, lib: &Library, doc: &Document, wave: Wave, y: f32) -> El {
    let trash_view = lib.nav == Nav::Trash;
    let chosen = lib.selected.contains(&doc.id);
    let id = doc.id.clone();
    let words = plain_text(doc).split_whitespace().count();
    let mut r = row()
        .key(format!("doc-{id}"))
        .w_full()
        .h(48.0)
        .px(14.0)
        .gap(12.0)
        .center_y()
        .radius(3.0)
        .border(if chosen { 2.0 } else { 0.0 }, t.accent)
        .hover(t.hover)
        .role("button")
        .label(tile_label(lib, doc))
        .focusable(true)
        .focus_ring(2.0, 1.0, t.focus)
        .pressable({
            let id = id.clone();
            move |app: &mut App, tx| press_tile(app, &id, tx)
        })
        .on_secondary_press({
            let id = id.clone();
            move |app: &mut App, p, _| open_menu(app, &id, p.x, p.y)
        })
        .child(el().w(4.0).h(24.0).radius(2.0).fill(cover(doc)).a11y_hidden())
        .child(wave.text(doc.title.clone(), (200.0, y + 24.0), ui::LABEL, t.text1, |e| e.truncate()).grow(1.0))
        .child(wave.text(format!("{} · {} words", doc.kind, words), (600.0, y + 24.0), ui::SMALL, t.text3, |e| e));
    if trash_view {
        let (a, b) = (id.clone(), id.clone());
        r = r.child(ui::button(t, &format!("restore-{id}"), "Restore", move |app, _| restore(app, a.clone()))).child(
            ui::button(t, &format!("purge-{id}"), "Delete forever", move |app, _| {
                crate::dialogs::confirm_purge(app, &b)
            }),
        );
    }
    if lib.selecting {
        r = r.checked(chosen);
    }
    r
}

/// A tile's width and height. Compact is the web's 150px column against its 186px one.
fn tile_size(lib: &Library) -> (f32, f32) {
    if lib.compact { (162.0, 224.0) } else { (200.0, 276.0) }
}

fn new_tile(t: &Theme, lib: &Library, wave: Wave, at: (f32, f32)) -> El {
    let (w, h) = tile_size(lib);
    col()
        .key("new-doc-tile")
        .role("button")
        .label("New document")
        .focusable(true)
        .w(w)
        .h(h)
        .center()
        .gap(8.0)
        .radius(3.0)
        .border(1.0, t.border_strong)
        .border_dash(4.0, 4.0)
        .hover(t.hover)
        .press(t.active)
        .focus_ring(2.0, 1.0, t.focus)
        .pressable_app(|app: &mut App| app.dialog = crate::dialogs::Dialog::Templates)
        .child(
            wave.text("+".into(), (at.0 + w / 2.0, at.1 + h / 2.0 - 14.0), ui::DISPLAY, t.text2, |e| e).a11y_hidden(),
        )
        .child(
            wave.text("New document".into(), (at.0 + w / 2.0, at.1 + h / 2.0 + 14.0), ui::LABEL, t.text2, |e| e)
                .a11y_hidden(),
        )
}

fn empty(t: &Theme, lib: &Library, wave: Wave) -> El {
    let (title, hint) = if lib.nav == Nav::Trash {
        ("Trash is empty", "Documents you move to Trash stay here until you delete them forever.")
    } else if !lib.search.text.trim().is_empty() {
        ("Nothing matches", "Try another word, or clear the search.")
    } else {
        ("Nothing here yet", "Documents with this status or label appear here.")
    };
    col()
        .key("empty")
        .w_full()
        .pt(80.0)
        .items_center()
        .gap(8.0)
        .child(wave.text(title.into(), (400.0, 90.0), ui::HEADING, t.text1, |e| e))
        .child(wave.text(hint.into(), (400.0, 120.0), ui::BODY, t.text3, |e| e))
}

pub fn view(app: &App, cx: &mut Cx<App>) -> El {
    let t = &app.theme;
    let lib = &app.library;
    let wave = Wave::of(app);
    let k = Kit::neutral(app.theme.dark);
    let docs = visible(lib);
    let trash_view = lib.nav == Nav::Trash;

    let header = row()
        .key("library-header")
        .w_full()
        .h(56.0)
        .px(28.0)
        .center_y()
        .justify_between()
        .child(text(nav_title(&lib.nav)).font(ui::DISPLAY).color(t.text1))
        .child(
            row()
                .gap(8.0)
                .center_y()
                .child(ui::button(t, "import", "Open a file", crate::transfer::choose_import))
                .child(ui::primary(t, "new-doc", "New document", |app, _| {
                    app.dialog = crate::dialogs::Dialog::Templates
                })),
        );

    let toolbar = row().key("library-toolbar").w_full().h(60.0).px(28.0).pb(16.0).gap(8.0).center_y();
    let toolbar = if lib.selecting {
        toolbar.child(selection_bar(t, lib))
    } else {
        toolbar
            .child(
                TextInput::new(&lib.search)
                    .placeholder("Search titles, labels and text")
                    .label("Search the library")
                    .width(Some(340.0))
                    .on_edit(|app: &mut App| &mut app.library.search)
                    .build(&k),
            )
            .child(el().grow(1.0))
            .child(ui::toggle(
                t,
                "sort",
                if lib.oldest_first { "Oldest" } else { "Recent" },
                "Sort order",
                false,
                |app, _| app.library.oldest_first = !app.library.oldest_first,
            ))
            .child(ui::segmented(
                t,
                "layout-toggle",
                "Layout",
                [
                    ui::segment(t, "layout-toggle", "layout-grid", "Grid", !lib.list_layout, |app, _| {
                        app.library.list_layout = false
                    }),
                    ui::segment(t, "layout-toggle", "layout-list", "List", lib.list_layout, |app, _| {
                        app.library.list_layout = true
                    }),
                ],
            ))
            // Density only changes the grid, so it shows only there.
            .child(if lib.list_layout {
                el()
            } else {
                ui::segmented(
                    t,
                    "density-toggle",
                    "Grid density",
                    [
                        ui::segment(
                            t,
                            "density-toggle",
                            "density-comfortable",
                            "Comfortable",
                            !lib.compact,
                            |app, _| app.library.compact = false,
                        ),
                        ui::segment(t, "density-toggle", "density-compact", "Compact", lib.compact, |app, _| {
                            app.library.compact = true
                        }),
                    ],
                )
            })
    };

    let content = if docs.is_empty()
        && (trash_view || !lib.search.text.trim().is_empty() || !matches!(lib.nav, Nav::Home | Nav::All))
    {
        empty(t, lib, wave)
    } else if lib.list_layout {
        let mut list = col().key("doc-list").w_full().px(20.0).gap(2.0);
        for (i, d) in docs.iter().enumerate() {
            list = list.child(list_row(t, lib, d, wave, i as f32 * 50.0));
        }
        list
    } else {
        let gap = if lib.compact { 14.0 } else { 18.0 };
        let (w, h) = tile_size(lib);
        let across = ((cx.window_size().0 - 256.0 - 56.0 + gap) / (w + gap)).floor().max(1.0) as usize;
        let place = |i: usize| ((i % across) as f32 * (w + gap), (i / across) as f32 * (h + gap));
        let mut grid = row().key("doc-grid").w_full().px(28.0).gap(gap).flex_wrap();
        for (i, d) in docs.iter().enumerate() {
            grid = grid.child(tile(t, lib, d, wave, place(i)));
        }
        if !trash_view && !lib.selecting {
            grid = grid.child(new_tile(t, lib, wave, place(docs.len())));
        }
        grid
    };

    let main = col()
        .key("library-main")
        .grow(1.0)
        .h_full()
        .min_w(0.0)
        .fill(crate::backgrounds::surface(app, t.main))
        .child(header)
        .child(toolbar)
        .child(
            col()
                .key("library-scroll")
                .grow(1.0)
                .min_h(0.0)
                .w_full()
                .scroll(rune::ScrollSpec { stick_bottom: false })
                .child(content.pb(40.0).layer_opacity(wave.opacity())),
        );

    let mut root = row().key("library").w_full().h_full().child(sidebar(app)).child(main);
    if let Some(menu) = &lib.menu {
        root = root.child(menu_view(t, menu, trash_view));
    }
    root
}
