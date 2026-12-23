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
    /// The documents edited last, newest first: where the library opens.
    #[default]
    Recent,
    All,
    Status(&'static str),
    Label(String),
    Trash,
    Links,
    Knowledge,
    Maps,
}

const STATUSES: [&str; 3] = ["Drafts", "Revising", "Published"];

/// How many documents Recent shows: two rows of the grid at a usual window size.
const RECENT: usize = 8;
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
    /// Every tag with its colour and document count (`workspace::list_tags`).
    pub tags: Vec<quill_core::workspace::Tag>,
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
            nav: Nav::Recent,
            search: TextEdit::new(""),
            oldest_first: false,
            list_layout: false,
            compact: false,
            loaded: false,
            selecting: false,
            selected: BTreeSet::new(),
            menu: None,
            reveal_at: None,
            tags: Vec::new(),
        }
    }
}

/// Starts the grid's entrance the first time the library shows, and keeps the frames
/// coming while it runs. Switching views, filters or Trash shows the grid at once.
pub fn tick(app: &mut App, now: f64, tx: &mut Tx) -> bool {
    if app.screen != crate::app::Screen::Library {
        return false;
    }
    let lib = &mut app.library;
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
    app.library.tags = ctx.block(quill_core::workspace::list_tags(&ctx.pool)).unwrap_or_default();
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
        let tags = ctx.block(quill_core::workspace::list_tags(&ctx.pool)).unwrap_or_default();
        Box::new(move |app: &mut App| {
            app.library.tags = tags;
            crate::tags::follow(app);
            match listed {
                Ok(all) => {
                    let before = app.library.docs.len();
                    (app.library.docs, app.library.trashed) = split(all);
                    app.library.loaded = true;
                    if app.library.docs.len() != before {
                        crate::profile::automatic(app);
                    }
                }
                Err(e) => app.toast(format!("Could not read the library: {e}"), true),
            }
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
        crate::preview::open(app, id);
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
            Nav::Recent | Nav::All | Nav::Trash => true,
            Nav::Links | Nav::Knowledge | Nav::Maps => false,
            Nav::Status(s) => d.status == *s,
            Nav::Label(l) => d.collections.iter().any(|c| c == l),
        })
        .filter(|d| matches(d, query))
        .collect();
    if lib.nav == Nav::Recent {
        docs.truncate(RECENT);
    } else if lib.oldest_first {
        docs.reverse();
    }
    docs
}

fn nav_title(nav: &Nav) -> String {
    match nav {
        Nav::Recent => "Recent".into(),
        Nav::All => "All documents".into(),
        Nav::Status(s) => s.to_string(),
        Nav::Label(l) => l.clone(),
        Nav::Trash => "Trash".into(),
        Nav::Links => "Links".into(),
        Nav::Knowledge => "Knowledge".into(),
        Nav::Maps => "Mind maps".into(),
    }
}

/// One place in the sidebar: what marks it (an icon, or a status's dot), its name, and how
/// many documents it holds when that is worth saying (never for Recent, never zero).
fn nav_item(app: &App, key: String, mark: El, label: String, count: Option<usize>, nav: Nav, current: &Nav) -> El {
    let (t, rail) = (&app.theme, crate::layout::rail(app));
    let on = *current == nav;
    let item = row()
        .key(key)
        .role("tab")
        .label(label.clone())
        .checked(on)
        .focusable(true)
        .h(32.0)
        .px(10.0)
        .gap(10.0)
        .center_y()
        .radius(6.0)
        .fill(if on { t.active } else { rune::Color::TRANSPARENT })
        .hover(t.hover)
        .press(t.active)
        .focus_ring(2.0, 1.0, t.focus)
        .pressable_app(move |app: &mut App| {
            app.library.nav = nav.clone();
            app.library.menu = None;
            end_selection(&mut app.library);
        })
        .child(row().size(16.0, 16.0).center().a11y_hidden().child(mark));
    if rail {
        return item.w(40.0).h(36.0).px(0.0).center().help(label);
    }
    item.child(text(label).font(ui::LABEL).color(if on { t.text1 } else { t.text2 }).grow(1.0).truncate().a11y_hidden())
        .children(count.filter(|n| *n > 0).map(|n| text(n.to_string()).font(ui::SMALL).color(t.text3).a11y_hidden()))
}

fn nav_icon(t: &Theme, icon: &'static rune::Icon, on: bool) -> El {
    rune::icon(icon, 16.0).color(if on { t.text1 } else { t.text3 })
}

/// A status's colour: grey while drafting, the accent while revising, green once published.
fn status_dot(t: &Theme, status: &str) -> El {
    let colour = match status {
        "Revising" => t.accent,
        "Published" => t.publish,
        _ => t.text3,
    };
    el().size(8.0, 8.0).radius(4.0).fill(colour)
}

fn group(rail: bool, t: &Theme, title: &str) -> El {
    if rail {
        return el().w(24.0).h(1.0).mx(8.0).my(10.0).fill(t.border).a11y_hidden();
    }
    text(title.to_string()).font(ui::SMALL).color(t.text3).pl(10.0).pt(16.0).pb(4.0)
}

fn sidebar(app: &App) -> El {
    let t = &app.theme;
    let rail = crate::layout::rail(app);
    let lib = &app.library;
    let nav = &lib.nav;
    let mut items = col()
        .key("library-nav")
        .role("tablist")
        .gap(2.0)
        .child(nav_item(
            app,
            "nav-recent".into(),
            nav_icon(t, &crate::icons::CLOCK, *nav == Nav::Recent),
            "Recent".into(),
            None,
            Nav::Recent,
            nav,
        ))
        .child(nav_item(
            app,
            "nav-all".into(),
            nav_icon(t, &crate::icons::STACK, *nav == Nav::All),
            "All documents".into(),
            Some(lib.docs.len()),
            Nav::All,
            nav,
        ))
        .child(group(rail, t, "Collect"))
        .child(nav_item(
            app,
            "nav-links".into(),
            nav_icon(t, &crate::icons::LINK, *nav == Nav::Links),
            "Links".into(),
            Some(app.collect.links.len()),
            Nav::Links,
            nav,
        ))
        .child(nav_item(
            app,
            "nav-knowledge".into(),
            nav_icon(t, &crate::icons::BOOK, *nav == Nav::Knowledge),
            "Knowledge".into(),
            Some(app.collect.knowledge.len()),
            Nav::Knowledge,
            nav,
        ))
        .child(nav_item(
            app,
            "nav-maps".into(),
            nav_icon(t, &crate::icons::MAP, *nav == Nav::Maps),
            "Mind maps".into(),
            Some(app.collect.maps.len()),
            Nav::Maps,
            nav,
        ))
        .child(group(rail, t, "Status"));
    for s in STATUSES {
        let n = lib.docs.iter().filter(|d| d.status == s).count();
        items = items.child(nav_item(
            app,
            format!("nav-status-{s}"),
            status_dot(t, s),
            s.into(),
            Some(n),
            Nav::Status(s),
            nav,
        ));
    }
    items = items.child(
        row()
            .w_full()
            .center_y()
            .pr(4.0)
            .child(group(rail, t, "Labels").grow(1.0))
            .children((!rail).then(|| crate::tags::manage_button(t))),
    );
    for l in crate::tags::sidebar_labels(app, &DEFAULT_LABELS) {
        let n = lib.docs.iter().filter(|d| d.collections.contains(&l)).count();
        let on = *nav == Nav::Label(l.clone());
        let icon = match crate::tags::color_of(app, &l) {
            Some(c) => rune::icon(&crate::icons::TAG, 16.0).color(c),
            None => nav_icon(t, &crate::icons::TAG, on),
        };
        items = items.child(nav_item(app, format!("nav-label-{l}"), icon, l.clone(), Some(n), Nav::Label(l), nav));
    }
    let settings = row()
        .key("open-settings")
        .role("button")
        .label("Settings")
        .focusable(true)
        .h(32.0)
        .px(10.0)
        .gap(10.0)
        .center_y()
        .radius(6.0)
        .hover(t.hover)
        .press(t.active)
        .focus_ring(2.0, 1.0, t.focus)
        .pressable(crate::settings::open)
        .child(row().size(16.0, 16.0).center().a11y_hidden().child(nav_icon(t, &crate::icons::GEAR, false)))
        .children((!rail).then(|| text("Settings").font(ui::LABEL).color(t.text2).a11y_hidden()));
    let settings = if rail { settings.w(40.0).px(0.0).center().help("Settings") } else { settings };
    let fold = ui::icon_button(
        t,
        "sidebar-toggle",
        &crate::icons::SIDEBAR,
        if rail { "Show the sidebar" } else { "Fold the sidebar to icons" },
        |app, _| crate::layout::toggle(app),
    );
    let head = if rail {
        col()
            .items_center()
            .gap(10.0)
            .pt(4.0)
            .pb(6.0)
            .child(text("k").font(ui::DISPLAY).color(t.text1).a11y_hidden())
            .child(fold)
    } else {
        row()
            .w_full()
            .center_y()
            .pr(2.0)
            .child(text("kahku").font(ui::DISPLAY).color(t.text1).pl(10.0).pt(6.0).pb(10.0).grow(1.0))
            .child(fold)
    };
    col()
        .key("sidebar")
        .w(if rail { 64.0 } else { 256.0 })
        .h_full()
        .fill(crate::backgrounds::surface(app, t.sidebar))
        .border_sides([0.0, 1.0, 0.0, 0.0], t.border)
        .padding(12.0)
        .gap(8.0)
        .child(head)
        .child(
            col().key("nav-scroll").grow(1.0).min_h(0.0).scroll(rune::ScrollSpec { stick_bottom: false }).child(items),
        )
        .child(
            col()
                .gap(2.0)
                .pt(8.0)
                .border_sides([1.0, 0.0, 0.0, 0.0], t.border)
                .child(nav_item(
                    app,
                    "nav-trash".into(),
                    nav_icon(t, &crate::icons::TRASH, *nav == Nav::Trash),
                    "Trash".into(),
                    Some(lib.trashed.len()),
                    Nav::Trash,
                    nav,
                ))
                .child(settings),
        )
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
    let paragraphs = ui::html_paragraphs(&without_headings(&doc.content));
    let words = paragraphs.iter().map(|p| p.split_whitespace().count()).sum::<usize>();
    let excerpt =
        if paragraphs.is_empty() { "No text yet".to_string() } else { ui::excerpt(&paragraphs.join("\n"), 260) };
    let kind = if trash_view { format!("Deleted · {}", doc.kind) } else { doc.kind.clone() };
    let open_id = id.clone();
    let (w, h) = tile_size(lib);
    let centre = |y: f32| (at.0 + w / 2.0, at.1 + y);
    let lines = if lib.compact { 3 } else { 6 };
    let menu_id = open_id.clone();
    let mut body = col()
        .key(format!("open-{id}"))
        .role("button")
        .label(tile_label(lib, doc))
        .focusable(true)
        .focus_ring(2.0, -2.0, t.focus)
        .grow(1.0)
        .min_h(0.0)
        .w_full()
        .px(16.0)
        .pt(16.0)
        .pb(12.0)
        .gap(10.0)
        .pressable(move |app: &mut App, tx| press_tile(app, &open_id, tx))
        .on_secondary_press(move |app: &mut App, p, _| open_menu(app, &menu_id, p.x, p.y))
        .child(
            row()
                .gap(8.0)
                .center_y()
                .a11y_hidden()
                .child(el().w(18.0).h(4.0).radius(2.0).fill(cover(doc)))
                .child(status_dot(t, &doc.status))
                .child(wave.text(kind, centre(24.0), ui::SMALL, t.text3, |e| e.truncate()).grow(1.0))
                .children((!trash_view).then(|| wave.text(edited(doc), centre(24.0), ui::SMALL, t.text3, |e| e))),
        )
        .child(wave.text(doc.title.clone(), centre(56.0), ui::COVER, t.text1, |e| e.wrap().max_lines(3)))
        .child(wave.text(excerpt, centre(h / 2.0), ui::SMALL, t.text3, |e| e.wrap().max_lines(lines)).grow(1.0));
    if lib.selecting {
        body = body.checked(chosen);
    }
    let meta = if words == 1 { "1 word".to_string() } else { format!("{words} words") };
    let mut footer = row()
        .key(format!("tile-actions-{id}"))
        .w_full()
        .h(40.0)
        .pl(16.0)
        .pr(6.0)
        .gap(2.0)
        .center_y()
        .border_sides([1.0, 0.0, 0.0, 0.0], t.border)
        .child(wave.text(meta, centre(h - 20.0), ui::SMALL, t.text3, |e| e.truncate()).grow(1.0));
    if trash_view {
        let (r, p) = (id.clone(), id.clone());
        footer = footer
            .child(ui::quiet(t, &format!("restore-{id}"), "Restore", move |app, _| restore(app, r.clone())))
            .child(ui::quiet(t, &format!("purge-{id}"), "Delete forever", move |app, _| {
                crate::dialogs::confirm_purge(app, &p)
            }));
    } else {
        let (d, info) = (id.clone(), id.clone());
        footer = footer
            .child(ui::icon_button(
                t,
                &format!("details-{id}"),
                &crate::icons::DOTS_THREE_OUTLINE,
                "Details",
                move |app, _| crate::dialogs::open_details(app, &info),
            ))
            .child(ui::icon_button(t, &format!("trash-{id}"), &crate::icons::TRASH, "Move to Trash", move |app, _| {
                trash(app, d.clone())
            }));
    }
    col()
        .key(format!("doc-{id}"))
        .w(w)
        .h(h)
        .radius(10.0)
        .fill(t.main)
        .border(if chosen { 2.0 } else { 1.0 }, if chosen { t.accent } else { t.border })
        .hover(t.hover)
        .press_scale(0.99)
        .clip_rounded(10.0)
        .child(body)
        .child(footer)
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
        .child(wave.text(
            if lib.nav == Nav::Recent {
                format!("{} · Edited {}", doc.kind, edited(doc))
            } else {
                format!("{} · {} words", doc.kind, words)
            },
            (600.0, y + 24.0),
            ui::SMALL,
            t.text3,
            |e| e,
        ));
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

/// When a document was last edited, as Recent says it: "just now", "5m ago", or a date.
pub fn edited(doc: &Document) -> String {
    let at = chrono::NaiveDateTime::parse_from_str(&doc.updated_at, "%Y-%m-%d %H:%M:%S")
        .map(|t| t.and_utc().timestamp_millis())
        .unwrap_or_default();
    crate::chats::age(at, chrono::Utc::now().timestamp_millis())
}

/// Recent's last row: start something new, where the grid has its dashed tile.
fn new_row(t: &Theme, wave: Wave, y: f32) -> El {
    row()
        .key("new-doc-tile")
        .role("button")
        .label("New document")
        .focusable(true)
        .w_full()
        .h(48.0)
        .px(14.0)
        .gap(12.0)
        .center_y()
        .radius(6.0)
        .border(1.0, t.border)
        .border_dash(4.0, 4.0)
        .hover(t.hover)
        .press(t.active)
        .focus_ring(2.0, 1.0, t.focus)
        .pressable_app(|app: &mut App| app.dialog = crate::dialogs::Dialog::Templates)
        .child(rune::icon(&crate::icons::PLUS, 16.0).color(t.text3).a11y_hidden())
        .child(wave.text("New document".into(), (200.0, y + 24.0), ui::LABEL, t.text2, |e| e).a11y_hidden())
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
        .radius(10.0)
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

fn empty(t: &Theme, lib: &Library) -> El {
    let hex = |h: &str| crate::theme::css(h).unwrap_or(t.accent);
    if !lib.search.text.trim().is_empty() {
        return ui::empty_state(
            t,
            "empty",
            &crate::icons::SEARCH,
            hex("#0e7f9e"),
            "Nothing matches",
            "Try another word, or clear the search to see everything here.",
            Some(ui::button(t, "empty-clear-search", "Clear search", |app, _| {
                app.library.search = rune::TextEdit::new("")
            })),
        );
    }
    let (icon, hue, title, body) = match &lib.nav {
        Nav::Trash => (
            &crate::icons::TRASH,
            hex("#8a8a8a"),
            "Trash is empty",
            "Documents you move to Trash wait here until you delete them for good.",
        ),
        Nav::Status(_) => (
            &crate::icons::STACK,
            hex("#d0661a"),
            "Nothing with this status",
            "Set a document's status from its preview or details to see it here.",
        ),
        Nav::Label(_) => (
            &crate::icons::TAG,
            hex("#6d4ee6"),
            "Nothing with this label",
            "Add this label to a document from its preview or details to see it here.",
        ),
        _ => (
            &crate::icons::PEN,
            t.accent,
            "Your library is empty",
            "Start a document with New document, or bring in one you already have with Open a file.",
        ),
    };
    ui::empty_state(t, "empty", icon, hue, title, body, None)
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
        .children(matches!(lib.nav, Nav::Recent | Nav::All | Nav::Status(_) | Nav::Label(_)).then(|| {
            row()
                .gap(8.0)
                .center_y()
                .child(ui::button(t, "import", "Open a file", crate::transfer::choose_import))
                .child(ui::primary(t, "new-doc", "New document", |app, _| {
                    app.dialog = crate::dialogs::Dialog::Templates
                }))
        }));

    let toolbar = row()
        .key("library-toolbar")
        .instant_changes()
        .w_full()
        .min_h(60.0)
        .px(28.0)
        .pb(16.0)
        .gap(8.0)
        .center_y()
        .flex_wrap();
    let toolbar = if lib.selecting {
        toolbar.child(selection_bar(t, lib))
    } else {
        toolbar
            .child(
                col().grow(1.0).min_w(200.0).max_w(340.0).child(
                    TextInput::new(&lib.search)
                        .placeholder("Search titles, labels and text")
                        .label("Search the library")
                        .width(None)
                        .on_edit(|app: &mut App| &mut app.library.search)
                        .build(&k.with_fill_fields(true)),
                ),
            )
            .child(el().grow(1.0))
            .children((lib.nav != Nav::Recent).then(|| {
                ui::toggle(
                    t,
                    "sort",
                    if lib.oldest_first { "Oldest first" } else { "Newest first" },
                    "Sort order",
                    false,
                    |app, _| app.library.oldest_first = !app.library.oldest_first,
                )
            }))
            // Recent is always a short list, so the view controls belong to the other views.
            .children((lib.nav != Nav::Recent).then(|| {
                row()
                    .gap(8.0)
                    .center_y()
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
                    .children((!lib.list_layout).then(|| {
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
                                ui::segment(
                                    t,
                                    "density-toggle",
                                    "density-compact",
                                    "Compact",
                                    lib.compact,
                                    |app, _| app.library.compact = true,
                                ),
                            ],
                        )
                    }))
            }))
    };

    let recent = lib.nav == Nav::Recent;
    let content = if docs.is_empty()
        && (trash_view || !lib.search.text.trim().is_empty() || !matches!(lib.nav, Nav::Recent | Nav::All))
    {
        empty(t, lib)
    } else if lib.list_layout || recent {
        let mut list = col().key("doc-list").w_full().px(20.0).gap(2.0);
        for (i, d) in docs.iter().enumerate() {
            list = list.child(list_row(t, lib, d, wave, i as f32 * 50.0));
        }
        if recent && !lib.selecting && lib.search.text.trim().is_empty() {
            list = list.child(new_row(t, wave, docs.len() as f32 * 50.0));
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

    let collecting = match lib.nav {
        Nav::Links => Some(crate::collect::page(crate::collect::links_panel(app, None))),
        Nav::Knowledge => Some(crate::collect::page(crate::collect::knowledge_panel(app, None))),
        Nav::Maps => Some(crate::maps::page(app)),
        _ => None,
    };
    let scroll = |body: El| {
        col()
            .key("library-scroll")
            .instant_changes()
            .grow(1.0)
            .min_h(0.0)
            .w_full()
            .scroll(rune::ScrollSpec { stick_bottom: false })
            .child(body)
    };
    let main = col()
        .key("library-main")
        .grow(1.0)
        .h_full()
        .min_w(0.0)
        .fill(crate::backgrounds::surface(app, t.main))
        .child(header);
    let main = match collecting {
        Some(page) if lib.nav == Nav::Maps && app.map_editor.is_some() => {
            main.child(col().key("library-scroll").instant_changes().grow(1.0).min_h(0.0).w_full().child(page))
        }
        Some(page) => main.child(scroll(page)),
        None => {
            let body = if lib.nav == Nav::Recent && lib.search.text.trim().is_empty() {
                col().w_full().child(crate::collect::quick_start(app)).child(content)
            } else {
                content
            };
            main.child(toolbar).child(scroll(body.pb(40.0).layer_opacity(wave.opacity())))
        }
    };

    let mut root = row().key("library").w_full().h_full().child(sidebar(app)).child(main);
    if let Some(menu) = &lib.menu {
        root = root.child(menu_view(t, menu, trash_view));
    }
    root
}
