//! The tag manager: every label with its colour and document count, renamed in place
//! (onto an existing label to merge the two), recoloured from a small palette, or removed
//! from every document after a second press.

use quill_core::workspace::{self, Tag};
use rune::{El, TextEdit, Tx, col, el, row, text};
use rune_kit::{Kit, TextInput};

use crate::app::App;
use crate::dialogs::Dialog;
use crate::theme::Theme;
use crate::ui::{self, Pressable};

/// The colours a tag can take, readable as a dot on every theme.
pub const PALETTE: [&str; 8] = ["#d1495b", "#e07a2f", "#c9a227", "#4c9a52", "#2a9d8f", "#3d6fd1", "#7b5bd6", "#8a8f98"];

/// The tag manager's edits in progress: each tag's name field, the new tag's name, and the
/// tag waiting for its removal to be confirmed.
#[derive(Default)]
pub struct Editor {
    pub names: Vec<(String, TextEdit)>,
    pub new_name: TextEdit,
    pub confirm: Option<String>,
    pub picking: Option<String>,
}

pub fn open(app: &mut App) {
    app.tags = Editor { names: fields(&app.library.tags), ..Default::default() };
    app.dialog = Dialog::Tags;
}

fn fields(tags: &[Tag]) -> Vec<(String, TextEdit)> {
    tags.iter().map(|t| (t.name.clone(), TextEdit::new(&t.name))).collect()
}

/// The colour a label is drawn in, when it has one.
pub fn color_of(app: &App, name: &str) -> Option<rune::Color> {
    app.library.tags.iter().find(|t| t.name == name).and_then(|t| t.color.as_deref()).and_then(crate::theme::css)
}

/// Runs a tag change, then reloads the library and the manager's fields.
fn change(
    app: &mut App,
    done: Option<&'static str>,
    job: impl FnOnce(&crate::backend::Ctx) -> Result<(), String> + Send + 'static,
) {
    app.run(move |ctx| {
        let result = job(ctx);
        Box::new(move |app: &mut App| {
            match result {
                Ok(()) => {
                    if let Some(done) = done {
                        app.toast(done, false)
                    }
                }
                Err(e) => app.toast(format!("Could not change the tags: {e}"), true),
            }
            app.tags.confirm = None;
            crate::library::refresh(app);
        })
    });
}

fn rename(app: &mut App, from: String) {
    let Some(to) = app.tags.names.iter().find(|(n, _)| *n == from).map(|(_, e)| e.text.trim().to_string()) else {
        return;
    };
    if to.is_empty() || to == from {
        return;
    }
    let merging = app.library.tags.iter().any(|t| t.name == to);
    change(app, Some(if merging { "Tags merged" } else { "Tag renamed" }), move |ctx| {
        ctx.block(workspace::rename_tag(&ctx.pool, &from, &to)).map(|_| ()).map_err(|e| e.to_string())
    });
}

fn recolor(app: &mut App, name: String, color: Option<&'static str>) {
    app.tags.picking = None;
    change(app, None, move |ctx| ctx.block(workspace::save_tag(&ctx.pool, &name, color)).map_err(|e| e.to_string()));
}

fn remove(app: &mut App, name: String) {
    if app.tags.confirm.as_deref() != Some(&name) {
        app.tags.confirm = Some(name);
        return;
    }
    change(app, Some("Tag removed"), move |ctx| {
        ctx.block(workspace::delete_tag(&ctx.pool, &name)).map(|_| ()).map_err(|e| e.to_string())
    });
}

fn add(app: &mut App) {
    let name = app.tags.new_name.text.trim().to_string();
    if name.is_empty() {
        return;
    }
    app.tags.new_name = TextEdit::new("");
    change(app, Some("Tag added"), move |ctx| {
        ctx.block(workspace::save_tag(&ctx.pool, &name, None)).map_err(|e| e.to_string())
    });
}

/// Keeps the manager's fields in step with the tags the library last loaded.
pub fn follow(app: &mut App) {
    if !matches!(app.dialog, Dialog::Tags) {
        return;
    }
    let names: Vec<&str> = app.library.tags.iter().map(|t| t.name.as_str()).collect();
    let shown: Vec<&str> = app.tags.names.iter().map(|(n, _)| n.as_str()).collect();
    if names != shown {
        app.tags.names = fields(&app.library.tags);
    }
}

fn swatch(t: &Theme, color: Option<rune::Color>, size: f32) -> El {
    match color {
        Some(c) => el().size(size, size).radius(size / 2.0).fill(c),
        None => el().size(size, size).radius(size / 2.0).border(1.5, t.border_strong),
    }
}

pub fn view(app: &App) -> El {
    let t = &app.theme;
    let k = Kit::neutral(t.dark);
    let mut list = col().key("tag-list").w_full().gap(2.0);
    if app.library.tags.is_empty() {
        list = list.child(
            text("No tags yet. Add one below, or give a document labels in its details.").font(ui::BODY).color(t.text3),
        );
    }
    for tag in &app.library.tags {
        let name = tag.name.clone();
        let Some((_, edit)) = app.tags.names.iter().find(|(n, _)| *n == name) else { continue };
        let color = tag.color.as_deref().and_then(crate::theme::css);
        let (pick, rn, rm) = (name.clone(), name.clone(), name.clone());
        let confirming = app.tags.confirm.as_deref() == Some(&name);
        let count = match tag.documents {
            0 => "No documents".to_string(),
            1 => "1 document".to_string(),
            n => format!("{n} documents"),
        };
        let mut line = row()
            .key(format!("tag-{name}"))
            .w_full()
            .h(48.0)
            .px(8.0)
            .gap(12.0)
            .center_y()
            .radius(8.0)
            .hover(t.hover)
            .child(
                row()
                    .key(format!("tag-color-{name}"))
                    .role("button")
                    .label(format!("Colour of {name}"))
                    .focusable(true)
                    .size(28.0, 28.0)
                    .center()
                    .radius(14.0)
                    .hover(t.active)
                    .focus_ring(2.0, 1.0, t.focus)
                    .pressable_app(move |app: &mut App| {
                        app.tags.picking =
                            if app.tags.picking.as_deref() == Some(&pick) { None } else { Some(pick.clone()) }
                    })
                    .child(swatch(t, color, 14.0)),
            )
            .child(
                col().grow(1.0).min_w(0.0).child(
                    TextInput::new(edit)
                        .label(format!("Name of {name}"))
                        .width(None)
                        .on_edit({
                            let name = name.clone();
                            move |app: &mut App| {
                                let i = app.tags.names.iter().position(|(n, _)| *n == name).unwrap_or(0);
                                &mut app.tags.names[i].1
                            }
                        })
                        .on_submit(move |app: &mut App, _| rename(app, rn.clone()))
                        .build(&k)
                        .key(format!("tag-name-{name}")),
                ),
            )
            .child(text(count).font(ui::SMALL).color(t.text3).w(110.0));
        line = line.child(
            ui::button(
                t,
                &format!("tag-remove-{name}"),
                if confirming { "Remove from all?" } else { "Remove" },
                move |app, _| remove(app, rm.clone()),
            )
            .label(format!("Remove {name}")),
        );
        list = list.child(line);
        if app.tags.picking.as_deref() == Some(&name) {
            let mut palette =
                row().key(format!("tag-palette-{name}")).role("radiogroup").label("Colour").gap(8.0).pl(48.0).pb(8.0);
            let none = name.clone();
            palette = palette.child(
                row()
                    .key(format!("tag-palette-{name}-none"))
                    .role("radio")
                    .label("No colour")
                    .checked(color.is_none())
                    .focusable(true)
                    .size(26.0, 26.0)
                    .center()
                    .radius(13.0)
                    .hover(t.hover)
                    .pressable_app(move |app: &mut App| recolor(app, none.clone(), None))
                    .child(swatch(t, None, 16.0)),
            );
            for hex in PALETTE {
                let on = tag.color.as_deref() == Some(hex);
                let target = name.clone();
                palette = palette.child(
                    row()
                        .key(format!("tag-palette-{name}-{hex}"))
                        .role("radio")
                        .label(hex)
                        .checked(on)
                        .focusable(true)
                        .size(26.0, 26.0)
                        .center()
                        .radius(13.0)
                        .border(if on { 2.0 } else { 0.0 }, t.text1)
                        .hover(t.hover)
                        .press_scale(0.9)
                        .pressable_app(move |app: &mut App| recolor(app, target.clone(), Some(hex)))
                        .child(swatch(t, crate::theme::css(hex), 16.0)),
                );
            }
            list = list.child(palette);
        }
    }
    let new_tag = row()
        .w_full()
        .gap(8.0)
        .pt(12.0)
        .border_sides([1.0, 0.0, 0.0, 0.0], t.border)
        .child(
            col().grow(1.0).min_w(0.0).child(
                TextInput::new(&app.tags.new_name)
                    .placeholder("New tag")
                    .label("New tag")
                    .width(None)
                    .on_edit(|app: &mut App| &mut app.tags.new_name)
                    .on_submit(|app: &mut App, _| add(app))
                    .build(&k)
                    .key("tag-new"),
            ),
        )
        .child(ui::primary(t, "tag-add", "Add", |app, _| add(app)));
    col()
        .key("tags-body")
        .w_full()
        .gap(12.0)
        .child(
            text("Rename a tag to change it on every document. Renaming it to a tag you already have merges the two.")
                .font(ui::SMALL)
                .color(t.text3)
                .wrap(),
        )
        .child(col().w_full().max_h(440.0).scroll(rune::ScrollSpec { stick_bottom: false }).child(list))
        .child(new_tag)
}

/// The library's labels shown in the sidebar: the default ones, every label a document
/// carries, and every tag made in the manager, by name.
pub fn sidebar_labels(app: &App, defaults: &[&str]) -> Vec<String> {
    let mut set: std::collections::BTreeSet<String> = defaults.iter().map(|s| s.to_string()).collect();
    set.extend(app.library.tags.iter().map(|t| t.name.clone()));
    for d in &app.library.docs {
        set.extend(d.collections.iter().cloned());
    }
    set.into_iter().collect()
}

pub fn manage_button(t: &Theme) -> El {
    ui::icon_button(t, "manage-tags", &crate::icons::GEAR, "Manage tags", |app: &mut App, _tx: &mut Tx| open(app))
        .size(24.0, 24.0)
}
