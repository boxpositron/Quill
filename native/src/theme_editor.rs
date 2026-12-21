//! The theme picker and editor: `ThemePicker.jsx`. Presets and saved themes as cards,
//! each with its line; Make a theme from the selected one; Edit and Delete for a saved
//! theme; and the editor, whose Save stays disabled while any contrast pair fails, so a
//! saved palette is always readable (`crate::contrast`).

use quill_core::account;
use rune::{El, TextEdit, col, el, row, text};
use rune_kit::{ColorPicker, Hsv, Kit};
use serde_json::Value;

use crate::app::App;
use crate::contrast::{self, Tokens};
use crate::theme::Theme;
use crate::ui::{self, Pressable};

/// `KNOBS`: the tokens the editor exposes, with their names and hints.
pub const KNOBS: [(&str, &str, &str); 8] = [
    ("--main", "Page", "The writing surface"),
    ("--sidebar", "Sidebar", "Sections and documents"),
    ("--chat", "Assistant", "The Conclave panel"),
    ("--text-1", "Body text", "What you read most"),
    ("--text-2", "Secondary text", "Labels and metadata"),
    ("--text-3", "Faint text", "Timestamps, hints"),
    ("--accent", "Accent", "Links and the focus ring"),
    ("--highlight-bg", "Highlight", "Marked-up passages"),
];

/// `THEME_NOTES`, and `noteFor` for a theme of the reader's own.
fn note_for(id: &str) -> &'static str {
    match id {
        "night" => "Four dark greys, which keeps the panels apart.",
        "midnight" => "Deep blue-black with a cool ink.",
        "nord" => "Arctic greys and a frost-blue accent.",
        "dracula" => "Purple night, high-contrast ink.",
        "rose-pine" => "Muted plum and rose, soft on the eyes.",
        "catppuccin-mocha" => "Aubergine dark with pastel ink.",
        "tokyo-night" => "City-night blues and neon accents.",
        "gruvbox-dark" => "Retro warm dark with amber ink.",
        _ => "Your own dark palette.",
    }
}

/// The theme being made or edited.
pub struct Draft {
    pub name: TextEdit,
    /// The knobs' values as `#rrggbb`.
    pub tokens: Tokens,
    pub hex: Vec<TextEdit>,
    /// The saved theme this edits in place; `None` for a copy (of Dark, or a new one).
    pub original: Option<String>,
    /// The knob whose colour picker is open.
    pub picking: Option<usize>,
}

#[derive(Default)]
pub struct Editor {
    pub draft: Option<Draft>,
    pub busy: bool,
    pub problem: Option<String>,
}

fn current(app: &App) -> String {
    app.settings.settings.as_ref().map(|s| s.theme.clone()).unwrap_or_else(|| "night".into())
}

/// A theme's resolved tokens (`resolveTheme(...).tokens`): a saved dark theme over
/// Dark, or Dark itself.
pub fn theme_tokens(app: &App, id: &str) -> Tokens {
    let saved = app.settings.themes.iter().find(|t| t.theme_id == id && t.mode == "dark");
    contrast::resolve(&saved.map(|t| tokens_of(&t.tokens)).unwrap_or_default())
}

fn tokens_of(value: &Value) -> Tokens {
    value
        .as_object()
        .map(|o| o.iter().filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string()))).collect())
        .unwrap_or_default()
}

/// `editFrom`: Dark starts as a copy, never an edit in place; a saved theme is edited.
/// The name field takes focus, as the web's `nameRef` does, which brings the editor into view.
pub fn edit_from(app: &mut App, tx: &mut rune::Tx, id: &str) {
    let saved = app.settings.themes.iter().find(|t| t.theme_id == id && t.mode == "dark");
    let (name, original) = match saved {
        Some(t) => (t.name.clone(), Some(t.theme_id.clone())),
        None => ("Dark copy".to_string(), None),
    };
    let source = theme_tokens(app, id);
    let tokens: Tokens = KNOBS
        .iter()
        .map(|(token, ..)| {
            (token.to_string(), contrast::to_hex(source.get(*token).map_or("", String::as_str), "#888888"))
        })
        .collect();
    let hex = KNOBS.iter().map(|(token, ..)| TextEdit::new(&tokens[*token])).collect();
    app.settings.theme_editor.draft = Some(Draft { name: TextEdit::new(&name), tokens, hex, original, picking: None });
    app.settings.theme_editor.problem = None;
    tx.focus("theme-name", true);
}

fn set_knob(app: &mut App, i: usize, hex: String) {
    if let Some(d) = app.settings.theme_editor.draft.as_mut() {
        d.tokens.insert(KNOBS[i].0.to_string(), hex);
    }
}

/// A typed hex code, used once it is a colour.
fn typed(app: &mut App, i: usize) {
    let Some(d) = app.settings.theme_editor.draft.as_ref() else { return };
    let text = d.hex[i].text.trim().to_string();
    if contrast::parse_color(&text).is_some() && text.starts_with('#') {
        set_knob(app, i, contrast::to_hex(&text, "#888888"));
    }
}

fn save(app: &mut App) {
    let Some(d) = app.settings.theme_editor.draft.as_ref() else { return };
    let (name, tokens) = (d.name.text.trim().to_string(), d.tokens.clone());
    app.settings.theme_editor.busy = true;
    app.settings.theme_editor.problem = None;
    app.run(move |ctx| {
        let value = serde_json::to_value(&tokens).unwrap_or_default();
        let saved = ctx.block(account::save_theme(&ctx.pool, &name, value, "dark"));
        let rows = ctx.block(account::list_themes(&ctx.pool)).unwrap_or_default();
        Box::new(move |app: &mut App| {
            app.settings.theme_editor.busy = false;
            match saved {
                Ok(theme) => {
                    let selectable = rows.iter().any(|r| r.theme_id == theme.theme_id);
                    app.settings.themes = rows;
                    crate::settings::choose_theme(app, theme.theme_id.clone(), Some(theme.tokens.clone()));
                    app.settings.theme_editor.draft = None;
                    if !selectable {
                        app.settings.theme_editor.problem =
                            Some(format!("\"{}\" was saved but cannot be selected.", theme.name));
                    }
                }
                Err(e) => app.settings.theme_editor.problem = Some(e.to_string()),
            }
        })
    });
}

/// `remove`: a deleted theme that was in use gives way to Dark.
fn remove(app: &mut App, id: String) {
    app.settings.theme_editor.busy = true;
    app.run(move |ctx| {
        let done = ctx.block(account::delete_theme(&ctx.pool, &id));
        let rows = ctx.block(account::list_themes(&ctx.pool)).unwrap_or_default();
        Box::new(move |app: &mut App| {
            app.settings.theme_editor.busy = false;
            if let Err(e) = done {
                app.settings.theme_editor.problem = Some(e.to_string());
                return;
            }
            app.settings.themes = rows;
            let chosen = current(app);
            if chosen != "night" && !app.settings.themes.iter().any(|r| r.theme_id == chosen) {
                crate::settings::choose_theme(app, "night".into(), None);
            }
            if app.settings.theme_editor.draft.as_ref().is_some_and(|d| d.original.as_deref() == Some(id.as_str())) {
                app.settings.theme_editor.draft = None;
            }
        })
    });
}

/// `ThemePreview`: sidebar, page, and the inks on it, drawn from a theme.
fn preview(theme: &Theme, compact: bool) -> El {
    let line = |label: &str, color: rune::Color| text(label.to_string()).font(ui::SMALL).color(color);
    let page = if compact {
        col()
            .grow(1.0)
            .h_full()
            .fill(theme.main)
            .padding(8.0)
            .gap(2.0)
            .child(line("Body text", theme.text1))
            .child(line("Metadata", theme.text2))
            .child(
                row()
                    .gap(6.0)
                    .child(line("A link", theme.accent))
                    .child(line("mark", theme.highlight_ink).px(3.0).fill(theme.highlight_bg)),
            )
    } else {
        col()
            .grow(1.0)
            .h_full()
            .fill(theme.main)
            .padding(16.0)
            .gap(6.0)
            .child(text("Body text at 16px").font(ui::BODY).color(theme.text1))
            .child(line("A secondary line of metadata", theme.text2))
            .child(line("And a faint timestamp", theme.text3))
            .child(line("A link", theme.accent))
            .child(row().child(line("highlighted", theme.highlight_ink).px(4.0).fill(theme.highlight_bg)))
    };
    row()
        .a11y_hidden()
        .h(if compact { 76.0 } else { 150.0 })
        .w_full()
        .radius(4.0)
        .clip_rounded(4.0)
        .child(el().w(if compact { 28.0 } else { 56.0 }).h_full().fill(theme.sidebar))
        .child(page)
        .child(el().w(if compact { 20.0 } else { 40.0 }).h_full().fill(theme.chat))
}

fn editor(app: &App, k: &Kit, d: &Draft) -> El {
    let t = &app.theme;
    let ed = &app.settings.theme_editor;
    let resolved = contrast::resolve(&d.tokens);
    let failures = contrast::check(&resolved);
    let missing = contrast::missing(&resolved);
    let name = d.name.text.trim();
    let can_save = !ed.busy && failures.is_empty() && missing.is_empty() && !name.is_empty();
    let shown = Theme::from_tokens(&serde_json::to_value(&resolved).unwrap_or_default());
    let mut knobs = col().key("theme-knobs").gap(8.0).w_full();
    for (i, (token, label, hint)) in KNOBS.iter().enumerate() {
        let swatch = crate::theme::css(&d.tokens[*token]).unwrap_or(t.border);
        let open = d.picking == Some(i);
        knobs = knobs.child(
            row()
                .gap(10.0)
                .center_y()
                .child(
                    el().key(format!("knob-{i}"))
                        .role("button")
                        .label(format!("{label} colour"))
                        .focusable(true)
                        .w(28.0)
                        .h(28.0)
                        .radius(6.0)
                        .fill(swatch)
                        .border(if open { 2.0 } else { 1.0 }, if open { t.accent } else { t.border_strong })
                        .focus_ring(2.0, 1.0, t.focus)
                        .pressable_app(move |app: &mut App| {
                            if let Some(d) = app.settings.theme_editor.draft.as_mut() {
                                d.picking = if d.picking == Some(i) { None } else { Some(i) };
                            }
                        }),
                )
                .child(
                    col()
                        .w(180.0)
                        .child(text(label.to_string()).font(ui::LABEL).color(t.text1))
                        .child(text(hint.to_string()).font(ui::SMALL).color(t.text3)),
                )
                .child(
                    rune_kit::TextInput::new(&d.hex[i])
                        .label(format!("{label} hex"))
                        .width(Some(110.0))
                        .on_edit(move |app: &mut App| {
                            &mut app.settings.theme_editor.draft.as_mut().expect("draft").hex[i]
                        })
                        .on_change(move |app: &mut App, _| typed(app, i))
                        .build(k)
                        .key(format!("knob-hex-{i}")),
                ),
        );
        if open && let Some(hsv) = Hsv::from_hex(&d.tokens[*token]) {
            knobs = knobs.child(
                ColorPicker::new(hsv)
                    .label(format!("{label} colour"))
                    .on_change(move |app: &mut App, hsv: Hsv, _| {
                        let hex = contrast::to_hex(&hsv.hex(), "#888888");
                        set_knob(app, i, hex.clone());
                        if let Some(d) = app.settings.theme_editor.draft.as_mut() {
                            d.hex[i] = TextEdit::new(&hex);
                        }
                    })
                    .build(k)
                    .key(format!("knob-picker-{i}")),
            );
        }
    }
    let verdict = if failures.is_empty() {
        text("Every text and indicator pair clears its threshold.")
            .key("theme-verdict")
            .role("status")
            .font(ui::SMALL)
            .color(t.publish)
    } else {
        let mut list = col()
            .key("theme-verdict")
            .role("alert")
            .gap(4.0)
            .padding(12.0)
            .radius(6.0)
            .border(1.0, t.danger)
            .child(text("Not readable yet").font(ui::LABEL).color(t.danger));
        for f in &failures {
            list = list.child(text(contrast::describe(f)).font(ui::SMALL).color(t.text2));
        }
        list.child(text("Body text needs 4.5:1. The focus ring needs 3:1.").font(ui::SMALL).color(t.text3))
    };
    let save_button = if can_save {
        ui::primary(t, "theme-save", "Save theme", |app, _| save(app))
    } else {
        ui::button(t, "theme-save", if ed.busy { "Saving…" } else { "Save theme" }, |_, _| {})
    };
    col()
        .key("theme-editor")
        .w_full()
        .gap(14.0)
        .padding(16.0)
        .radius(8.0)
        .border(1.0, t.border)
        .child(
            col().gap(4.0).child(text("Theme name").font(ui::LABEL).color(t.text2)).child(
                rune_kit::TextInput::new(&d.name)
                    .label("Theme name")
                    .width(Some(320.0))
                    .on_edit(|app: &mut App| &mut app.settings.theme_editor.draft.as_mut().expect("draft").name)
                    .build(k)
                    .key("theme-name"),
            ),
        )
        .child(preview(&shown, false))
        .child(knobs)
        .child(verdict)
        .child(
            row()
                .gap(8.0)
                .child(ui::button(t, "theme-cancel", "Cancel", |app, _| app.settings.theme_editor.draft = None))
                .child(save_button),
        )
}

/// The Theme section of Appearance.
pub fn view(app: &App, k: &Kit) -> El {
    let t = &app.theme;
    let chosen = current(app);
    let ed = &app.settings.theme_editor;
    let card = |id: String, name: String, theme: Theme| {
        let on = chosen == id;
        let tokens = app.settings.themes.iter().find(|th| th.theme_id == id).map(|th| th.tokens.clone());
        let pick = id.clone();
        col()
            .key(format!("theme-{id}"))
            .role("radio")
            .label(name.clone())
            .checked(on)
            .focusable(true)
            .w(200.0)
            .gap(6.0)
            .padding(8.0)
            .radius(6.0)
            .border(if on { 2.0 } else { 1.0 }, if on { t.accent } else { t.border })
            .hover(t.hover)
            .focus_ring(2.0, 1.0, t.focus)
            .pressable_app(move |app: &mut App| crate::settings::choose_theme(app, pick.clone(), tokens.clone()))
            .child(preview(&theme, true))
            .child(
                row().w_full().justify_between().center_y().child(text(name).font(ui::LABEL).color(t.text1)).child(
                    text(if on { "Selected" } else { "Select" })
                        .font(ui::SMALL)
                        .color(if on { t.publish } else { t.text3 })
                        .a11y_hidden(),
                ),
            )
            .child(text(note_for(&id)).font(ui::SMALL).color(t.text3).wrap())
    };
    let mut cards = row().key("themes").role("radiogroup").label("Theme").gap(12.0).flex_wrap().w_full();
    cards = cards.child(card("night".into(), "Dark".into(), Theme::night()));
    for th in app.settings.themes.iter().filter(|th| th.mode == "dark") {
        cards = cards.child(card(th.theme_id.clone(), th.name.clone(), Theme::from_tokens(&th.tokens)));
    }
    let mut body = col()
        .w_full()
        .gap(14.0)
        .child(
            row()
                .key("theme-head")
                .w_full()
                .justify_between()
                .center_y()
                .child(
                    col().gap(2.0).child(text("Theme presets").font(ui::GROUP).color(t.text1)).child(
                        text("Choose a preset theme from our theme library or set up your own theme.")
                            .font(ui::SMALL)
                            .color(t.text3),
                    ),
                )
                .child(ui::button(t, "theme-new", "Set new theme", |app, tx| {
                    let id = current(app);
                    edit_from(app, tx, &id)
                })),
        )
        .child(cards);
    if ed.draft.is_none() {
        body = body.child(
            col()
                .key("theme-make")
                .role("button")
                .label("Make a theme")
                .focusable(true)
                .w(200.0)
                .gap(2.0)
                .padding(12.0)
                .radius(6.0)
                .border(1.0, t.border)
                .hover(t.hover)
                .focus_ring(2.0, 1.0, t.focus)
                .pressable(|app: &mut App, tx| {
                    let id = current(app);
                    edit_from(app, tx, &id)
                })
                .child(text("Make a theme").font(ui::LABEL).color(t.text1).a11y_hidden())
                .child(text("Start from whichever one is selected.").font(ui::SMALL).color(t.text3)),
        );
    }
    if let Some(mine) = app.settings.themes.iter().find(|th| th.theme_id == chosen && th.mode == "dark") {
        let (edit_id, delete_id) = (mine.theme_id.clone(), mine.theme_id.clone());
        body = body.child(
            row()
                .key("theme-actions")
                .gap(10.0)
                .center_y()
                .child(
                    text(format!("{} is yours, so it can be changed or removed.", mine.name))
                        .font(ui::SMALL)
                        .color(t.text3),
                )
                .child(ui::button(t, "theme-edit", "Edit", move |app, tx| edit_from(app, tx, &edit_id)))
                .child(if ed.busy {
                    ui::button(t, "theme-delete", "Delete", |_, _| {})
                } else {
                    ui::button(t, "theme-delete", "Delete", move |app, _| remove(app, delete_id.clone()))
                }),
        );
    }
    if let Some(d) = &ed.draft {
        body = body.child(editor(app, k, d));
    }
    if let Some(problem) = &ed.problem {
        body =
            body.child(text(problem.clone()).key("theme-problem").role("alert").font(ui::SMALL).color(t.danger).wrap());
    }
    body.key("theme-picker")
}
