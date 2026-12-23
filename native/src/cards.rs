//! The card and idea modal: one form for a board card or a mind map idea, with its title,
//! notes, link, colour and a picture. Pictures are read into data URLs, as pictures in a
//! document are, so a board or map carries them with it.

use rune::{El, FileDialogOptions, FileDialogResult, TextEdit, Tx, col, el, row, text};
use rune_kit::{Kit, TextArea, TextInput};

use crate::app::App;
use crate::dialogs::Dialog;
use crate::theme::Theme;
use crate::ui::{self, Pressable};

/// Label colours a card or idea can take.
pub const COLORS: [&str; 6] = ["#c2367a", "#d0661a", "#b89412", "#2e8a55", "#0e7f9e", "#6d4ee6"];

/// Pictures larger than this are refused, so a board stays quick to load and save.
const MAX_PICTURE: usize = 6 * 1024 * 1024;

/// What the form edits: a card in a board column, or an idea on the open map.
#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    Card { column: usize, id: Option<String> },
    Idea { id: Option<String>, parent: Option<String> },
}

pub struct Form {
    pub target: Target,
    pub step: usize,
    pub title: TextEdit,
    pub note: TextEdit,
    pub url: TextEdit,
    pub color: Option<String>,
    pub image: Option<String>,
}

impl Form {
    fn new(target: Target) -> Form {
        Form {
            target,
            step: 0,
            title: TextEdit::new(""),
            note: TextEdit::new(""),
            url: TextEdit::new(""),
            color: None,
            image: None,
        }
    }
}

pub fn new_card(app: &mut App, column: usize) {
    app.card_form = Some(Form::new(Target::Card { column, id: None }));
    app.dialog = Dialog::Card;
}

pub fn edit_card(app: &mut App, id: &str) {
    let Some(s) = &app.board else { return };
    let Some((column, card)) = s
        .board
        .columns
        .iter()
        .enumerate()
        .find_map(|(c, col)| col.cards.iter().find(|k| k.id == id).map(|k| (c, k.clone())))
    else {
        return;
    };
    app.card_form = Some(Form {
        target: Target::Card { column, id: Some(card.id) },
        step: 0,
        title: TextEdit::new(&card.title),
        note: TextEdit::new(&card.note),
        url: TextEdit::new(&card.url),
        color: card.color,
        image: card.image,
    });
    app.dialog = Dialog::Card;
}

pub fn new_idea(app: &mut App, parent: Option<String>) {
    app.card_form = Some(Form::new(Target::Idea { id: None, parent }));
    app.dialog = Dialog::Card;
}

pub fn edit_idea(app: &mut App, id: &str) {
    let Some(node) = app.map_editor.as_ref().and_then(|ed| ed.map.nodes.iter().find(|n| n.id == id)).cloned() else {
        return;
    };
    app.card_form = Some(Form {
        target: Target::Idea { id: Some(node.id), parent: node.parent },
        step: 0,
        title: TextEdit::new(&node.text),
        note: TextEdit::new(&node.note),
        url: TextEdit::new(""),
        color: node.color,
        image: node.image,
    });
    app.dialog = Dialog::Card;
}

fn close(app: &mut App) {
    app.card_form = None;
    app.dialog = Dialog::None;
}

fn save(app: &mut App) {
    let Some(form) = app.card_form.take() else { return };
    let title = form.title.text.trim().to_string();
    if title.is_empty() {
        app.toast("Give it a title first", true);
        app.card_form = Some(form);
        return;
    }
    let note = form.note.text.trim().to_string();
    match form.target {
        Target::Card { column, id } => {
            let before = id.as_deref().and_then(|id| {
                app.board.as_ref()?.board.columns.iter().flat_map(|c| &c.cards).find(|k| k.id == id).cloned()
            });
            let card = quill_core::workspace::Card {
                id: id.unwrap_or_default(),
                title,
                note,
                url: form.url.text.trim().to_string(),
                color: form.color,
                image: form.image,
                ..before.unwrap_or_default()
            };
            crate::board::put(app, column, card);
        }
        Target::Idea { id, parent } => crate::maps::put_idea(app, id, parent, title, note, form.color, form.image),
    }
    app.dialog = Dialog::None;
}

fn remove(app: &mut App) {
    let Some(form) = app.card_form.take() else { return };
    match form.target {
        Target::Card { id: Some(id), .. } => crate::board::remove_card(app, &id),
        Target::Idea { id: Some(id), .. } => crate::maps::remove_idea_by_id(app, &id),
        _ => {}
    }
    app.dialog = Dialog::None;
}

/// Reads a picture file into the form, refusing what is not a picture or is too large.
pub fn take_picture(app: &mut App, path: &std::path::Path) {
    let Some(mime) = crate::images::mime_for(path) else {
        return app.toast("Choose a picture file (PNG, JPEG, GIF, WebP, BMP, SVG or AVIF)", true);
    };
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) => return app.toast(format!("{} could not be read: {e}", path.display()), true),
    };
    if bytes.len() > MAX_PICTURE {
        return app.toast("That picture is over 6 MB. Choose a smaller one.", true);
    }
    if let Some(form) = app.card_form.as_mut() {
        form.image = Some(crate::images::data_url(mime, &bytes));
    }
}

fn choose_picture(_: &mut App, tx: &mut Tx) {
    const PICTURES: [&str; 9] = ["png", "jpg", "jpeg", "jfif", "gif", "webp", "bmp", "svg", "avif"];
    let options =
        FileDialogOptions { title: "Choose a picture".into(), ..Default::default() }.filter("Pictures", &PICTURES);
    tx.open_file(options, |app: &mut App, answer: FileDialogResult, _| match answer {
        Ok(Some(path)) => take_picture(app, &path),
        Ok(None) => {}
        Err(e) => app.toast(format!("No file chooser is available: {e}"), true),
    });
}

/// A picture from a data URL filling `w` by `h` points, cropped to cover, or None when it
/// cannot be shown.
pub fn picture(app: &App, src: &str, w: Option<f32>, h: f32, radius: f32) -> Option<El> {
    match app.images.get(src) {
        crate::images::Picture::Shown(pixels, _) => {
            let image =
                el().pixels_fit(&pixels, rune::SurfaceFit::Fill).h(h).radius(radius).clip_rounded(radius).a11y_hidden();
            Some(match w {
                Some(w) => image.w(w),
                None => image.w_full(),
            })
        }
        crate::images::Picture::Unavailable(_) => None,
    }
}

fn swatches(t: &Theme, chosen: Option<&str>) -> El {
    let mut group = row().key("card-colors").role("radiogroup").label("Colour").gap(8.0).center_y();
    let none = chosen.is_none();
    group = group.child(
        row()
            .key("card-color-none")
            .role("radio")
            .label("No colour")
            .checked(none)
            .focusable(true)
            .size(28.0, 28.0)
            .center()
            .radius(14.0)
            .border(if none { 2.0 } else { 1.0 }, if none { t.text1 } else { t.border_strong })
            .focus_ring(2.0, 1.0, t.focus)
            .pressable_app(|app: &mut App| {
                if let Some(f) = app.card_form.as_mut() {
                    f.color = None;
                }
            })
            .child(el().w(14.0).h(1.5).fill(t.text3).rotate(-0.785).a11y_hidden()),
    );
    for hex in COLORS {
        let on = chosen == Some(hex);
        let c = crate::theme::css(hex).unwrap_or(t.accent);
        group = group.child(
            row()
                .key(format!("card-color-{}", &hex[1..]))
                .role("radio")
                .label(format!("Colour {hex}"))
                .checked(on)
                .focusable(true)
                .size(28.0, 28.0)
                .center()
                .radius(14.0)
                .fill(c)
                .border(if on { 3.0 } else { 0.0 }, t.main)
                .outline(if on { 2.0 } else { 0.0 }, 2.0, c)
                .press_scale(0.9)
                .focus_ring(2.0, 1.0, t.focus)
                .pressable_app(move |app: &mut App| {
                    if let Some(f) = app.card_form.as_mut() {
                        f.color = Some(hex.to_string());
                    }
                }),
        );
    }
    group
}

fn picture_field(app: &App, form: &Form) -> El {
    let t = &app.theme;
    let shown = form.image.as_deref().and_then(|src| picture(app, src, None, 180.0, 10.0));
    let drop = |area: El| {
        area.on_drop_files(|app: &mut App, paths: &[std::path::PathBuf], _| {
            if let Some(path) = paths.first() {
                take_picture(app, path);
            }
        })
        .accepts_extensions(&["png", "jpg", "jpeg", "jfif", "gif", "webp", "bmp", "svg", "avif"])
    };
    match shown {
        Some(image) => drop(col().key("card-picture").w_full().gap(8.0).child(image).child(
            row().gap(8.0).child(ui::button(t, "card-picture-change", "Change picture", choose_picture)).child(
                ui::button(t, "card-picture-remove", "Remove picture", |app, _| {
                    if let Some(f) = app.card_form.as_mut() {
                        f.image = None;
                    }
                }),
            ),
        )),
        None => drop(
            col()
                .key("card-picture-empty")
                .role("button")
                .label("Add a picture")
                .focusable(true)
                .w_full()
                .h(110.0)
                .center()
                .gap(6.0)
                .radius(10.0)
                .border(1.0, t.border_strong)
                .border_dash(5.0, 4.0)
                .hover(t.hover)
                .focus_ring(2.0, 1.0, t.focus)
                .pressable(choose_picture)
                .child(rune::icon(&crate::icons::IMAGE, 22.0).color(t.text2).a11y_hidden())
                .child(text("Add a picture").font(ui::LABEL).color(t.text1).a11y_hidden())
                .child(text("Choose a file or drop one here").font(ui::SMALL).color(t.text3).a11y_hidden()),
        ),
    }
}

fn step_next(app: &mut App) {
    let Some(f) = app.card_form.as_mut() else { return };
    if f.step == 0 {
        if f.title.text.trim().is_empty() {
            app.toast("Give it a title first", true);
            return;
        }
        f.step = 1;
        return;
    }
    save(app);
}

fn step_back(app: &mut App) {
    if let Some(f) = app.card_form.as_mut() {
        f.step = 0;
    }
}

fn step_goto(app: &mut App, i: usize) {
    if let Some(f) = app.card_form.as_mut() {
        f.step = i.min(1);
    }
}

pub fn view(app: &App) -> Option<El> {
    let form = app.card_form.as_ref()?;
    let t = &app.theme;
    let k = Kit::neutral(t.dark).with_fill_fields(true);
    let (card, editing) = match &form.target {
        Target::Card { id, .. } => (true, id.is_some()),
        Target::Idea { id, .. } => (false, id.is_some()),
    };
    let named = form.title.text.trim().to_string();
    let heading = match (card, editing, named.is_empty()) {
        (_, _, false) => named,
        (true, false, true) => "New card".into(),
        (true, true, true) => "Card".into(),
        (false, false, true) => "New idea".into(),
        (false, true, true) => "Idea".into(),
    };
    let accent = form.color.as_deref().and_then(crate::theme::css).unwrap_or(t.accent);
    let body = if form.step == 0 {
        col()
            .key("card-form")
            .w_full()
            .gap(16.0)
            .child(crate::guided::labelled(
                t,
                "Title",
                None,
                TextInput::new(&form.title)
                    .placeholder(if card { "What is this card about?" } else { "The idea, in a few words" })
                    .label("Title")
                    .width(None)
                    .on_edit(|app: &mut App| &mut app.card_form.as_mut().expect("form").title)
                    .on_submit(|app: &mut App, _| step_next(app))
                    .build(&k)
                    .key("card-title"),
            ))
            .child(crate::guided::labelled(
                t,
                "Colour",
                Some("Helps it stand out at a glance."),
                swatches(t, form.color.as_deref()),
            ))
    } else {
        let mut b = col().key("card-form").w_full().gap(16.0).child(crate::guided::labelled(
            t,
            "Notes",
            None,
            TextArea::new(&form.note)
                .placeholder("Notes, a quote, what to look into")
                .label("Notes")
                .rows(4)
                .return_inserts_newline(true)
                .on_edit(|app: &mut App| &mut app.card_form.as_mut().expect("form").note)
                .build(&k)
                .key("card-note"),
        ));
        if card {
            b = b.child(crate::guided::labelled(
                t,
                "Link",
                None,
                TextInput::new(&form.url)
                    .placeholder("https:// (optional)")
                    .label("Link")
                    .width(None)
                    .on_edit(|app: &mut App| &mut app.card_form.as_mut().expect("form").url)
                    .build(&k)
                    .key("card-url"),
            ));
        }
        b.child(crate::guided::labelled(
            t,
            "Picture",
            Some("A mood board shot, a sketch, a screenshot."),
            picture_field(app, form),
        ))
    };
    let remove = editing
        .then(|| ui::button(t, "card-remove", if card { "Remove card" } else { "Remove idea" }, |app, _| remove(app)));
    Some(crate::guided::view(
        t,
        crate::guided::Wizard {
            key: "card-dialog",
            title: heading,
            subtitle: if card { "A card on this document's board.".into() } else { "An idea on the map.".into() },
            mark: crate::guided::icon_mark(t, if card { &crate::icons::BOARD } else { &crate::icons::MAP }, accent),
            steps: &[if card { "Card" } else { "Idea" }, "Details"],
            at: form.step,
            busy: false,
            finish: if editing {
                "Save"
            } else if card {
                "Add card"
            } else {
                "Add idea"
            },
            free: editing,
            width: 540.0,
        },
        body,
        remove,
        crate::guided::Actions { back: step_back, next: step_next, close, goto: step_goto },
    ))
}
