//! Mind maps: ideas laid out around a central one, each joined to the idea it branches
//! from. Drag an idea to move it, drag the background to pan, and grow the map from the
//! selected idea. Every change is saved as it happens.

use quill_core::workspace::{self, MindMap};
use rune::{El, TextEdit, col, el, row, text};
use rune_kit::{Kit, TextInput};

use crate::app::App;
use crate::theme::Theme;
use crate::ui::{self, Pressable};

/// The map being edited: the map, the selected idea and its name field, how far the
/// canvas is panned, and where a dragged idea or the pan started.
pub struct Editor {
    pub map: MindMap,
    pub selected: Option<String>,
    pub title: TextEdit,
    pub pan: (f32, f32),
    drag_origin: Option<(f32, f32)>,
    /// The canvas's size as last laid out, so the central idea sits in its middle.
    size: std::cell::Cell<(f32, f32)>,
}

impl Editor {
    pub fn new(map: MindMap) -> Editor {
        let selected = map.nodes.first().map(|n| n.id.clone());
        let title = TextEdit::new(&map.title);
        Editor { map, selected, title, pan: (0.0, 0.0), drag_origin: None, size: std::cell::Cell::new((880.0, 560.0)) }
    }
}

fn save(app: &mut App) {
    let Some(ed) = &app.map_editor else { return };
    let map = ed.map.clone();
    app.run(move |ctx| {
        let saved = ctx.block(workspace::save_map(&ctx.pool, map));
        Box::new(move |app: &mut App| match saved {
            Ok(map) => {
                if let Some(ed) = &mut app.map_editor {
                    ed.map.id = map.id;
                }
                crate::collect::reload(app);
            }
            Err(e) => app.toast(format!("Could not save the map: {e}"), true),
        })
    });
}

pub fn open(app: &mut App, map: MindMap) {
    app.map_editor = Some(Editor::new(map));
}

/// Starts a new map, for `document` when one is given, and opens it.
pub fn create(app: &mut App, document: Option<String>) {
    let title = match &document {
        Some(id) => app.library.docs.iter().find(|d| &d.id == id).map(|d| d.title.clone()).unwrap_or_default(),
        None => "Untitled map".into(),
    };
    open(app, MindMap::starter(&title, document));
    save(app);
}

fn select(app: &mut App, id: &str) {
    if let Some(ed) = &mut app.map_editor {
        ed.selected = Some(id.to_string());
    }
}

fn add_idea(app: &mut App) {
    let Some(ed) = &app.map_editor else { return };
    let parent = ed.selected.clone().or_else(|| ed.map.nodes.first().map(|n| n.id.clone()));
    crate::cards::new_idea(app, parent);
}

fn edit_selected(app: &mut App) {
    if let Some(id) = app.map_editor.as_ref().and_then(|ed| ed.selected.clone()) {
        crate::cards::edit_idea(app, &id);
    }
}

/// Saves an idea from the modal: changes the idea `id`, or branches a new one from `parent`.
pub fn put_idea(
    app: &mut App,
    id: Option<String>,
    parent: Option<String>,
    text: String,
    note: String,
    color: Option<String>,
    image: Option<String>,
) {
    let Some(ed) = &mut app.map_editor else { return };
    let id = match id {
        Some(id) => id,
        None => {
            let Some(parent) = parent.or_else(|| ed.map.nodes.first().map(|n| n.id.clone())) else { return };
            let Some(id) = ed.map.branch(&parent, &text) else { return };
            id
        }
    };
    if let Some(n) = ed.map.nodes.iter_mut().find(|n| n.id == id) {
        n.text = text;
        n.note = note;
        n.color = color;
        n.image = image;
    }
    ed.selected = Some(id);
    save(app);
}

pub fn remove_idea_by_id(app: &mut App, id: &str) {
    let Some(ed) = &mut app.map_editor else { return };
    let root = ed.map.nodes.first().map(|n| n.id.clone());
    if root.as_deref() == Some(id) {
        app.toast("The central idea stays. Rename it instead.", true);
        return;
    }
    let parent = ed.map.nodes.iter().find(|n| n.id == id).and_then(|n| n.parent.clone());
    ed.map.prune(id);
    ed.selected = parent.or(root);
    save(app);
}

fn retitle(app: &mut App) {
    let Some(ed) = &mut app.map_editor else { return };
    let title = ed.title.text.trim().to_string();
    if title.is_empty() {
        return;
    }
    ed.map.title = title;
    save(app);
}

/// A thin bar from `a` to `b`: the line joining an idea to the one it branches from.
fn link(t: &Theme, a: (f32, f32), b: (f32, f32)) -> El {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let length = (dx * dx + dy * dy).sqrt();
    let (mx, my) = ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
    el().absolute(mx - length / 2.0, my - 1.0)
        .w(length)
        .h(2.0)
        .radius(1.0)
        .fill(t.border_strong)
        .rotate(dy.atan2(dx))
        .a11y_hidden()
}

fn canvas(app: &App, ed: &Editor) -> El {
    let t = &app.theme;
    let (w, h) = ed.size.get();
    let origin = (w / 2.0 + ed.pan.0, h / 2.0 + ed.pan.1);
    let at = |x: f32, y: f32| (origin.0 + x, origin.1 + y);
    let mut area = col()
        .key("map-canvas")
        .role("group")
        .label("Mind map")
        .w_full()
        .h_full()
        .min_h(420.0)
        .fill(t.backdrop)
        .radius(10.0)
        .clip_rounded(10.0)
        .on_layout(|app: &mut App, r| {
            if let Some(ed) = &app.map_editor {
                ed.size.set((r[2], r[3]));
            }
        })
        .on_drag(|app: &mut App, d: &mut rune::Drag, _| {
            let Some(ed) = &mut app.map_editor else { return };
            match d.phase {
                rune::Phase::Down => ed.drag_origin = Some(ed.pan),
                _ => {
                    if let Some(start) = ed.drag_origin {
                        ed.pan = (start.0 + d.dx, start.1 + d.dy);
                    }
                }
            }
        });
    for n in &ed.map.nodes {
        if let Some(p) = n.parent.as_ref().and_then(|p| ed.map.nodes.iter().find(|m| &m.id == p)) {
            area = area.child(link(t, at(p.x, p.y), at(n.x, n.y)));
        }
    }
    let root = ed.map.nodes.first().map(|n| n.id.clone());
    for n in &ed.map.nodes {
        area = area.child(idea(app, n, ed, at(n.x, n.y), root.as_deref() == Some(&n.id)));
    }
    area
}

/// `base` with `k` of `over` laid on it, opaque.
fn mix(base: rune::Color, over: rune::Color, k: f32) -> rune::Color {
    rune::Color {
        r: base.r + (over.r - base.r) * k,
        g: base.g + (over.g - base.g) * k,
        b: base.b + (over.b - base.b) * k,
        a: 1.0,
    }
}

fn idea(app: &App, n: &quill_core::workspace::MapNode, ed: &Editor, (x, y): (f32, f32), central: bool) -> El {
    let t = &app.theme;
    let on = ed.selected.as_deref() == Some(&n.id);
    let (pick, open, drag) = (n.id.clone(), n.id.clone(), n.id.clone());
    let tint = n.color.as_deref().and_then(crate::theme::css);
    let picture = n.image.as_deref().and_then(|src| crate::cards::picture(app, src, None, 104.0, 0.0));
    let (fill, ink) = match (central, tint) {
        (true, Some(c)) => (c, rune::Color::WHITE),
        (true, None) => (t.accent, t.on_accent),
        (false, Some(c)) => (mix(t.main, c, if t.dark { 0.32 } else { 0.18 }), t.text1),
        (false, None) => (t.main, t.text1),
    };
    let edge = if on { t.focus } else { tint.unwrap_or(t.border_strong) };
    let label = text(n.text.clone()).font(if central { ui::LABEL } else { ui::SMALL }).color(ink).a11y_hidden();
    let has_note = !n.note.trim().is_empty();
    let base = |e: El| {
        e.key(format!("map-node-{}", n.id))
            .role("button")
            .label(n.text.clone())
            .checked(on)
            .focusable(true)
            .fill(fill)
            .border(if on { 2.0 } else { 1.0 }, edge)
            .shadow(2.0, 10.0, rune::Color::BLACK.alpha(if t.dark { 0.35 } else { 0.1 }))
            .hover_scale(1.03)
            .focus_ring(2.0, 1.0, t.focus)
            .pressable_app(move |app: &mut App| select(app, &pick))
            .on_double_press(move |app: &mut App, _: &mut rune::Tx| crate::cards::edit_idea(app, &open))
    };
    let node = match picture {
        Some(image) => {
            let width = 200.0;
            base(col()).absolute(x - width / 2.0, y - 76.0).w(width).radius(14.0).clip_rounded(14.0).child(image).child(
                row()
                    .w_full()
                    .px(12.0)
                    .py(10.0)
                    .gap(6.0)
                    .center_y()
                    .child(label.wrap().max_lines(2).grow(1.0))
                    .children(
                        has_note.then(|| rune::icon(&crate::icons::FILE_TEXT, 13.0).color(t.text3).a11y_hidden()),
                    ),
            )
        }
        None => {
            let width = (n.text.chars().count() as f32 * 7.6 + if has_note { 54.0 } else { 34.0 }).clamp(84.0, 260.0);
            base(row())
                .absolute(x - width / 2.0, y - 19.0)
                .w(width)
                .h(38.0)
                .px(14.0)
                .gap(6.0)
                .center()
                .radius(19.0)
                .child(label.truncate())
                .children(
                    has_note.then(|| rune::icon(&crate::icons::FILE_TEXT, 13.0).color(ink.alpha(0.6)).a11y_hidden()),
                )
        }
    };
    node.on_drag(move |app: &mut App, d: &mut rune::Drag, _| {
        let Some(ed) = &mut app.map_editor else { return };
        let Some(node) = ed.map.nodes.iter_mut().find(|m| m.id == drag) else { return };
        match d.phase {
            rune::Phase::Down => ed.drag_origin = Some((node.x, node.y)),
            rune::Phase::Move => {
                if let Some(start) = ed.drag_origin {
                    node.x = start.0 + d.dx;
                    node.y = start.1 + d.dy;
                }
            }
            _ => {
                ed.drag_origin = None;
                save(app);
            }
        }
    })
}

/// The map editor: its title, the selected idea's name, the tools to grow and prune it,
/// and the canvas.
pub fn editor(app: &App, back: Option<El>) -> El {
    let t = &app.theme;
    let k = Kit::neutral(t.dark);
    let Some(ed) = &app.map_editor else { return el() };
    let root = ed.map.nodes.first().map(|n| n.id.clone());
    let can_remove = ed.selected.is_some() && ed.selected != root;
    let tools = row()
        .key("map-tools")
        .w_full()
        .gap(10.0)
        .center_y()
        .children(back)
        .child(
            col().w(220.0).child(
                TextInput::new(&ed.title)
                    .label("Map title")
                    .width(None)
                    .on_edit(|app: &mut App| &mut app.map_editor.as_mut().expect("map").title)
                    .on_submit(|app: &mut App, _| retitle(app))
                    .build(&k)
                    .key("map-title"),
            ),
        )
        .child(el().grow(1.0))
        .child(ui::primary(t, "map-add", "Add idea", |app, _| add_idea(app)))
        .children(ed.selected.is_some().then(|| ui::button(t, "map-edit", "Edit idea", |app, _| edit_selected(app))))
        .child(if can_remove {
            ui::button(t, "map-remove", "Remove", |app, _| {
                if let Some(id) = app.map_editor.as_ref().and_then(|ed| ed.selected.clone()) {
                    remove_idea_by_id(app, &id)
                }
            })
        } else {
            el()
        })
        .child(ui::icon_button(t, "map-centre", &crate::icons::ARROWS_OUT, "Centre the map", |app, _| {
            if let Some(ed) = &mut app.map_editor {
                ed.pan = (0.0, 0.0);
            }
        }));
    col()
        .key("map-editor")
        .w_full()
        .h_full()
        .gap(12.0)
        .child(tools)
        .child(
            text("Drag an idea to move it, drag the background to look around, double-click an idea to open it.")
                .font(ui::SMALL)
                .color(t.text3),
        )
        .child(col().w_full().grow(1.0).min_h(420.0).child(canvas(app, ed)))
}

/// A map card's cover: its first picture, or the map drawn small, ideas as dots in their
/// colours joined as on the canvas.
fn miniature(app: &App, m: &MindMap) -> El {
    let t = &app.theme;
    let (w, h) = (260.0, 110.0);
    if let Some(cover) =
        m.nodes.iter().find_map(|n| n.image.as_deref()).and_then(|src| crate::cards::picture(app, src, None, h, 0.0))
    {
        return cover;
    }
    let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for n in &m.nodes {
        (x0, y0, x1, y1) = (x0.min(n.x), y0.min(n.y), x1.max(n.x), y1.max(n.y));
    }
    let scale = ((w - 40.0) / (x1 - x0).max(1.0)).min((h - 30.0) / (y1 - y0).max(1.0)).min(0.4);
    let (cx, cy) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
    let at = |x: f32, y: f32| (w / 2.0 + (x - cx) * scale, h / 2.0 + (y - cy) * scale);
    let mut area = col().w_full().h(h).fill(t.backdrop).a11y_hidden();
    for n in &m.nodes {
        if let Some(p) = n.parent.as_ref().and_then(|p| m.nodes.iter().find(|q| &q.id == p)) {
            area = area.child(link(t, at(p.x, p.y), at(n.x, n.y)));
        }
    }
    for (i, n) in m.nodes.iter().enumerate() {
        let (x, y) = at(n.x, n.y);
        let r = if i == 0 { 8.0 } else { 5.5 };
        let c = n.color.as_deref().and_then(crate::theme::css).unwrap_or(if i == 0 { t.accent } else { t.text3 });
        area = area.child(el().absolute(x - r, y - r).size(r * 2.0, r * 2.0).radius(r).fill(c));
    }
    area
}

/// The library's Mind maps page: the open map, or every map as a card.
pub fn page(app: &App) -> El {
    let t = &app.theme;
    if app.map_editor.is_some() {
        let back = ui::button(t, "map-back", "All maps", |app, _| app.map_editor = None);
        return col().w_full().h_full().px(28.0).pb(24.0).child(editor(app, Some(back)));
    }
    let mut grid = row().key("map-grid").w_full().gap(16.0).flex_wrap();
    grid = grid.child(
        col()
            .key("map-new")
            .role("button")
            .label("New map")
            .focusable(true)
            .w(260.0)
            .h(192.0)
            .center()
            .gap(8.0)
            .radius(10.0)
            .border(1.0, t.border_strong)
            .border_dash(4.0, 4.0)
            .hover(t.hover)
            .press_scale(0.98)
            .focus_ring(2.0, 1.0, t.focus)
            .pressable_app(|app: &mut App| create(app, None))
            .child(rune::icon(&crate::icons::PLUS, 20.0).color(t.text2).a11y_hidden())
            .child(text("New map").font(ui::LABEL).color(t.text1).a11y_hidden()),
    );
    for m in &app.collect.maps {
        let open_map = m.clone();
        let doc =
            m.document_id.as_ref().and_then(|d| app.library.docs.iter().find(|x| &x.id == d)).map(|d| d.title.clone());
        let ideas = m.nodes.len();
        grid = grid.child(
            col()
                .key(format!("map-{}", m.id))
                .role("button")
                .label(m.title.clone())
                .focusable(true)
                .w(260.0)
                .radius(14.0)
                .fill(t.main)
                .border(1.0, t.border)
                .clip_rounded(14.0)
                .shadow(1.0, 4.0, rune::Color::BLACK.alpha(if t.dark { 0.3 } else { 0.07 }))
                .hover_border(t.border_strong)
                .hover_scale(1.015)
                .press_scale(0.98)
                .focus_ring(2.0, 1.0, t.focus)
                .pressable_app(move |app: &mut App| open(app, open_map.clone()))
                .child(miniature(app, m))
                .child(
                    col()
                        .w_full()
                        .padding(14.0)
                        .gap(4.0)
                        .child(text(m.title.clone()).font(ui::LABEL).color(t.text1).wrap().max_lines(2).a11y_hidden())
                        .child(
                            text(if ideas == 1 { "1 idea".to_string() } else { format!("{ideas} ideas") })
                                .font(ui::SMALL)
                                .color(t.text3)
                                .a11y_hidden(),
                        )
                        .children(doc.map(|d| text(d).font(ui::SMALL).color(t.text3).truncate().a11y_hidden())),
                ),
        );
    }
    col().w_full().px(28.0).pb(40.0).child(grid)
}

/// A document's map: the first map made for it, opened, or a way to start one.
pub fn for_document(app: &App, document: &str) -> El {
    let t = &app.theme;
    if app.map_editor.as_ref().is_some_and(|ed| ed.map.document_id.as_deref() == Some(document)) {
        return editor(app, None);
    }
    let existing = app.collect.maps.iter().find(|m| m.document_id.as_deref() == Some(document)).cloned();
    let doc = document.to_string();
    col()
        .key("map-start")
        .w_full()
        .pt(80.0)
        .items_center()
        .gap(12.0)
        .child(rune::icon(&crate::icons::MAP, 28.0).color(t.text3))
        .child(text("Lay the ideas for this document out as a map.").font(ui::BODY).color(t.text2))
        .child(match existing {
            Some(map) => ui::primary(t, "map-open-doc", "Open its map", move |app, _| open(app, map.clone())),
            None => ui::primary(t, "map-create-doc", "Start a map", move |app, _| create(app, Some(doc.clone()))),
        })
}
