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
pub fn knobs() -> [(&'static str, &'static str, &'static str); 8] {
    [
        ("--main", t!("theme.knob.main"), t!("theme.knob.main.note")),
        ("--sidebar", t!("theme.knob.sidebar"), t!("theme.knob.sidebar.note")),
        ("--chat", t!("theme.knob.chat"), t!("theme.knob.chat.note")),
        ("--text-1", t!("theme.knob.text1"), t!("theme.knob.text1.note")),
        ("--text-2", t!("theme.knob.text2"), t!("theme.knob.text2.note")),
        ("--text-3", t!("theme.knob.text3"), t!("theme.knob.text3.note")),
        ("--accent", t!("theme.knob.accent"), t!("theme.knob.accent.note")),
        ("--highlight-bg", t!("theme.knob.highlight"), t!("theme.knob.highlight.note")),
    ]
}

/// `THEME_NOTES`, and `noteFor` for a theme of the reader's own.
fn note_for(id: &str) -> &'static str {
    match id {
        "night" => t!("theme.note.night"),
        "midnight" => t!("theme.note.midnight"),
        "nord" => t!("theme.note.nord"),
        "dracula" => t!("theme.note.dracula"),
        "rose-pine" => t!("theme.note.rose_pine"),
        "catppuccin-mocha" => t!("theme.note.catppuccin_mocha"),
        "tokyo-night" => t!("theme.note.tokyo_night"),
        "gruvbox-dark" => t!("theme.note.gruvbox_dark"),
        "light" => t!("theme.note.light"),
        "paper" => t!("theme.note.paper"),
        "sepia" => t!("theme.note.sepia"),
        "solar" => t!("theme.note.solar"),
        "catppuccin-latte" => t!("theme.note.catppuccin_latte"),
        "rose-pine-dawn" => t!("theme.note.rose_pine_dawn"),
        "everforest-light" => t!("theme.note.everforest_light"),
        _ => t!("theme.note.own"),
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
    /// A dark theme, checked over Dark's tokens, or a light one over Light's.
    pub dark: bool,
    pub step: usize,
    /// The theme the colours started from.
    pub base: String,
}

#[derive(Default)]
pub struct Editor {
    pub draft: Option<Draft>,
    pub busy: bool,
    pub problem: Option<String>,
}

/// The theme chosen on one side: the dark `theme` or the `light_theme`.
fn current(app: &App, dark: bool) -> String {
    let s = app.settings.settings.as_ref();
    if dark {
        s.map(|s| s.theme.clone()).unwrap_or_else(|| "night".into())
    } else {
        s.map(|s| s.light_theme.clone()).unwrap_or_else(|| "light".into())
    }
}

fn mode(dark: bool) -> &'static str {
    if dark { "dark" } else { "light" }
}

/// A theme's resolved tokens (`resolveTheme(...).tokens`): a saved dark theme over
/// Dark, or Dark itself.
pub fn theme_tokens(app: &App, id: &str, dark: bool) -> Tokens {
    let built_in: Option<&[(&str, &str)]> = match id {
        "paper" if !dark => Some(&contrast::PAPER),
        _ => None,
    };
    let saved = app.settings.themes.iter().find(|t| t.theme_id == id && t.mode == mode(dark));
    let draft = match (built_in, saved) {
        (Some(set), _) => set.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect(),
        (None, Some(t)) => tokens_of(&t.tokens),
        (None, None) => Tokens::default(),
    };
    contrast::resolve(&draft, dark)
}

fn tokens_of(value: &Value) -> Tokens {
    value
        .as_object()
        .map(|o| o.iter().filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string()))).collect())
        .unwrap_or_default()
}

/// `editFrom`: Dark starts as a copy, never an edit in place; a saved theme is edited.
/// The name field takes focus, as the web's `nameRef` does, which brings the editor into view.
pub fn edit_from(app: &mut App, tx: &mut rune::Tx, id: &str, dark: bool) {
    let saved = app.settings.themes.iter().find(|t| t.theme_id == id && t.mode == mode(dark));
    let (name, original) = match saved {
        Some(t) => (t.name.clone(), Some(t.theme_id.clone())),
        None => (t!("theme.copy_name").to_string(), None),
    };
    let source = theme_tokens(app, id, dark);
    let tokens: Tokens = knobs()
        .iter()
        .map(|(token, ..)| {
            (token.to_string(), contrast::to_hex(source.get(*token).map_or("", String::as_str), "#888888"))
        })
        .collect();
    let hex = knobs().iter().map(|(token, ..)| TextEdit::new(&tokens[*token])).collect();
    let step = if original.is_some() { 1 } else { 0 };
    app.settings.theme_editor.draft = Some(Draft {
        name: TextEdit::new(&name),
        tokens,
        hex,
        original,
        picking: None,
        dark,
        step,
        base: id.to_string(),
    });
    app.settings.theme_editor.problem = None;
    let _ = tx;
}

/// Starts the colours over from `id`, keeping the name typed so far.
fn reseed(app: &mut App, id: &str, dark: bool) {
    let source = theme_tokens(app, id, dark);
    let Some(d) = app.settings.theme_editor.draft.as_mut() else { return };
    d.tokens = knobs()
        .iter()
        .map(|(token, ..)| {
            (token.to_string(), contrast::to_hex(source.get(*token).map_or("", String::as_str), "#888888"))
        })
        .collect();
    d.hex = knobs().iter().map(|(token, ..)| TextEdit::new(&d.tokens[*token])).collect();
    d.dark = dark;
    d.base = id.to_string();
    d.picking = None;
}

fn set_knob(app: &mut App, i: usize, hex: String) {
    if let Some(d) = app.settings.theme_editor.draft.as_mut() {
        d.tokens.insert(knobs()[i].0.to_string(), hex);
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
    let (name, tokens, dark) = (d.name.text.trim().to_string(), d.tokens.clone(), d.dark);
    app.settings.theme_editor.busy = true;
    app.settings.theme_editor.problem = None;
    app.run(move |ctx| {
        let value = serde_json::to_value(&tokens).unwrap_or_default();
        let saved = ctx.block(account::save_theme(&ctx.pool, &name, value, mode(dark)));
        let rows = ctx.block(account::list_themes(&ctx.pool)).unwrap_or_default();
        Box::new(move |app: &mut App| {
            app.settings.theme_editor.busy = false;
            match saved {
                Ok(theme) => {
                    let selectable = rows.iter().any(|r| r.theme_id == theme.theme_id);
                    app.settings.themes = rows;
                    crate::settings::choose_theme(app, theme.theme_id.clone(), dark);
                    app.settings.theme_editor.draft = None;
                    if !selectable {
                        app.settings.theme_editor.problem = Some(t!("theme.unselectable", name = theme.name));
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
            for (dark, fallback) in [(true, "night"), (false, "light")] {
                let chosen = current(app, dark);
                if crate::theme::by_id(&chosen, dark, &app.settings.themes).is_none() {
                    crate::settings::choose_theme(app, fallback.into(), dark);
                }
            }
            if app.settings.theme_editor.draft.as_ref().is_some_and(|d| d.original.as_deref() == Some(id.as_str())) {
                app.settings.theme_editor.draft = None;
            }
        })
    });
}

/// `ThemePreview`: sidebar, page, and the inks on it, drawn from a theme.
/// A theme's thumbnail: a small app drawn in its colours (sidebar, page with a heading, lines
/// of text, a link and a highlight, and the assistant's strip), with no words to read.
fn thumbnail(theme: &Theme) -> El {
    let bar = |w: f32, h: f32, c: rune::Color| el().w(w).h(h).radius(h / 2.0).fill(c);
    row()
        .a11y_hidden()
        .h(88.0)
        .w_full()
        .radius(6.0)
        .clip_rounded(6.0)
        .child(
            col()
                .w(34.0)
                .h_full()
                .fill(theme.sidebar)
                .padding(7.0)
                .gap(5.0)
                .child(bar(16.0, 3.0, theme.text2))
                .child(bar(20.0, 3.0, theme.text3))
                .child(bar(14.0, 3.0, theme.text3)),
        )
        .child(
            col()
                .grow(1.0)
                .h_full()
                .fill(theme.main)
                .padding(10.0)
                .gap(6.0)
                .child(bar(56.0, 6.0, theme.text1))
                .child(bar(96.0, 3.0, theme.text2))
                .child(bar(80.0, 3.0, theme.text2))
                .child(
                    row()
                        .gap(5.0)
                        .center_y()
                        .child(bar(26.0, 3.0, theme.accent))
                        .child(el().w(22.0).h(8.0).radius(2.0).fill(theme.highlight_bg)),
                ),
        )
        .child(el().w(24.0).h_full().fill(theme.chat))
}

fn preview(theme: &Theme) -> El {
    let line = |label: &str, color: rune::Color| text(label.to_string()).font(ui::SMALL).color(color);
    row()
        .a11y_hidden()
        .h(150.0)
        .w_full()
        .radius(6.0)
        .clip_rounded(6.0)
        .child(el().w(56.0).h_full().fill(theme.sidebar))
        .child(
            col()
                .grow(1.0)
                .h_full()
                .fill(theme.main)
                .padding(16.0)
                .gap(6.0)
                .child(text(t!("theme.preview.body")).font(ui::BODY).color(theme.text1))
                .child(line(t!("theme.preview.meta"), theme.text2))
                .child(line(t!("theme.preview.faint"), theme.text3))
                .child(line(t!("theme.preview.link"), theme.accent))
                .child(
                    row().child(
                        line(t!("theme.preview.mark"), theme.highlight_ink)
                            .px(5.0)
                            .py(2.0)
                            .radius(4.0)
                            .fill(theme.highlight_bg),
                    ),
                ),
        )
        .child(el().w(40.0).h_full().fill(theme.chat))
}

fn knob_rows(app: &App, k: &Kit, d: &Draft) -> El {
    let t = &app.theme;
    let mut rows = col().key("theme-knobs").gap(8.0).w_full();
    for (i, (token, label, hint)) in knobs().iter().enumerate() {
        let swatch = crate::theme::css(&d.tokens[*token]).unwrap_or(t.border);
        let open = d.picking == Some(i);
        rows = rows.child(
            row()
                .gap(10.0)
                .center_y()
                .child(
                    el().key(format!("knob-{i}"))
                        .role("button")
                        .label(t!("theme.knob.colour", name = label))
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
                        .label(t!("theme.knob.hex", name = label))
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
            rows = rows.child(
                ColorPicker::new(hsv)
                    .label(t!("theme.knob.colour", name = label))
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
    rows
}

fn verdict(t: &Theme, failures: &[contrast::Failure]) -> El {
    if failures.is_empty() {
        text(t!("theme.contrast.ok")).key("theme-verdict").role("status").font(ui::SMALL).color(t.publish)
    } else {
        let mut list = col()
            .key("theme-verdict")
            .role("alert")
            .gap(4.0)
            .padding(12.0)
            .radius(6.0)
            .border(1.0, t.danger)
            .child(text(t!("theme.contrast.bad")).font(ui::LABEL).color(t.danger));
        for f in failures {
            list = list.child(text(contrast::describe(f)).font(ui::SMALL).color(t.text2));
        }
        list.child(text(t!("theme.contrast.rule")).font(ui::SMALL).color(t.text3))
    }
}

fn flow_close(app: &mut App) {
    app.settings.theme_editor.draft = None;
}

fn flow_back(app: &mut App) {
    if let Some(d) = app.settings.theme_editor.draft.as_mut() {
        d.step = d.step.saturating_sub(1);
    }
}

fn flow_goto(app: &mut App, i: usize) {
    if let Some(d) = app.settings.theme_editor.draft.as_mut() {
        d.step = i.min(2);
    }
}

fn flow_next(app: &mut App) {
    let Some(d) = app.settings.theme_editor.draft.as_ref() else { return };
    let resolved = contrast::resolve(&d.tokens, d.dark);
    let failures = contrast::check(&resolved);
    if d.step >= 1 && !contrast::missing(&resolved).is_empty() {
        app.toast("Every colour needs a value. Check the colours listed.", true);
        return flow_goto(app, 1);
    }
    match d.step {
        0 => flow_goto(app, 1),
        1 if !failures.is_empty() => {
            app.toast("Some text is hard to read on its background. Adjust the colours listed.", true)
        }
        1 => flow_goto(app, 2),
        _ if d.name.text.trim().is_empty() => app.toast("Give the theme a name first", true),
        _ if !failures.is_empty() => flow_goto(app, 1),
        _ => save(app),
    }
}

fn bases(app: &App, d: &Draft) -> El {
    let t = &app.theme;
    let mut list: Vec<(String, String, Theme)> = if d.dark {
        vec![("night".into(), t!("theme.dark").into(), Theme::night())]
    } else {
        vec![
            ("light".into(), t!("theme.light").into(), Theme::light()),
            ("paper".into(), t!("theme.paper").into(), Theme::paper()),
        ]
    };
    for th in app.settings.themes.iter().filter(|th| th.mode == mode(d.dark)) {
        list.push((th.theme_id.clone(), th.name.clone(), Theme::from_tokens_in(&th.tokens, d.dark)));
    }
    let mut cards = row().key("theme-bases").role("radiogroup").label("Start from").w_full().gap(10.0).flex_wrap();
    for (id, name, theme) in list {
        let on = d.base == id;
        let (pick, dark) = (id.clone(), d.dark);
        cards = cards.child(
            col()
                .key(format!("theme-base-{id}"))
                .role("radio")
                .label(name.clone())
                .checked(on)
                .focusable(true)
                .w(150.0)
                .gap(6.0)
                .padding(6.0)
                .radius(10.0)
                .border(if on { 2.0 } else { 1.0 }, if on { t.accent } else { t.border })
                .hover(t.hover)
                .press_scale(0.98)
                .focus_ring(2.0, 1.0, t.focus)
                .pressable_app(move |app: &mut App| {
                    reseed(app, &pick, dark);
                    flow_goto(app, 1);
                })
                .child(thumbnail(&theme))
                .child(text(name).font(ui::SMALL).color(t.text1).truncate().px(4.0)),
        );
    }
    let modes = [(false, "light", "Light"), (true, "dark", "Dark")].map(|(dark, id, label)| {
        ui::segment(t, "theme-flow-mode", &format!("theme-flow-mode-{id}"), label, d.dark == dark, move |app, _| {
            reseed(app, if dark { "night" } else { "light" }, dark)
        })
    });
    col()
        .w_full()
        .gap(14.0)
        .child(crate::guided::labelled(
            t,
            "Kind",
            Some("A light theme is used in light mode, a dark one in dark mode."),
            ui::segmented(t, "theme-flow-mode", "Kind", modes),
        ))
        .child(crate::guided::labelled(
            t,
            "Start from",
            Some("Pick a theme to adjust. You change its colours next."),
            cards,
        ))
}

/// Making or changing a theme, step by step: where to start, the colours beside a live
/// preview and the contrast check, then its name.
pub fn modal(app: &App, k: &Kit) -> Option<El> {
    let d = app.settings.theme_editor.draft.as_ref()?;
    let t = &app.theme;
    let resolved = contrast::resolve(&d.tokens, d.dark);
    let failures = contrast::check(&resolved);
    let shown = Theme::from_tokens_in(&serde_json::to_value(&resolved).unwrap_or_default(), d.dark);
    let big = |th: &Theme| col().key("theme-flow-preview").w_full().child(preview(th));
    let body = match d.step {
        0 => bases(app, d),
        1 => row()
            .w_full()
            .gap(18.0)
            .items_start()
            .flex_wrap()
            .child(col().grow(1.0).min_w(300.0).child(knob_rows(app, k, d)))
            .child(
                col()
                    .grow(1.0)
                    .min_w(240.0)
                    .gap(10.0)
                    .child(text("Preview").font(ui::LABEL).color(t.text2))
                    .child(big(&shown))
                    .child(verdict(t, &failures)),
            ),
        _ => col()
            .w_full()
            .gap(14.0)
            .child(crate::guided::labelled(
                t,
                t!("theme.name"),
                None,
                rune_kit::TextInput::new(&d.name)
                    .label(t!("theme.name"))
                    .width(None)
                    .on_edit(|app: &mut App| &mut app.settings.theme_editor.draft.as_mut().expect("draft").name)
                    .on_submit(|app: &mut App, _| flow_next(app))
                    .build(k)
                    .key("theme-name"),
            ))
            .child(big(&shown))
            .child(verdict(t, &failures)),
    };
    let name = d.name.text.trim();
    Some(crate::guided::view(
        t,
        crate::guided::Wizard {
            key: "theme-flow",
            title: if d.original.is_some() && !name.is_empty() { name.to_string() } else { "New theme".into() },
            subtitle: if d.dark {
                "A dark theme, for low light.".into()
            } else {
                "A light theme, for bright pages.".into()
            },
            mark: row()
                .size(44.0, 44.0)
                .radius(12.0)
                .clip_rounded(12.0)
                .border(1.0, t.border)
                .a11y_hidden()
                .child(el().w(22.0).h_full().fill(shown.main))
                .child(
                    col()
                        .w(22.0)
                        .h_full()
                        .child(el().w_full().h(22.0).fill(shown.accent))
                        .child(el().w_full().h(22.0).fill(shown.sidebar)),
                ),
            steps: &["Start", "Colours", "Name"],
            at: d.step,
            busy: app.settings.theme_editor.busy,
            finish: t!("theme.save"),
            free: d.original.is_some(),
            width: 760.0,
        },
        body,
        None,
        crate::guided::Actions { back: flow_back, next: flow_next, close: flow_close, goto: flow_goto },
    ))
}

/// The Theme section of Appearance.
/// One side's themes as cards: its built-ins, then the saved themes of that mode, and a
/// tile that makes a new one from the side's selected theme.
fn grid(app: &App, dark: bool) -> El {
    let t = &app.theme;
    let chosen = current(app, dark);
    let showing = app.theme.dark == dark;
    let card = |id: String, name: String, theme: Theme| {
        let on = chosen == id;
        let pick = id.clone();
        let badge = ui::check_badge(t, on).absolute(178.0, 18.0);
        col()
            .key(format!("theme-{id}"))
            .role("radio")
            .label(name.clone())
            .checked(on)
            .focusable(true)
            .w(216.0)
            .gap(8.0)
            .padding(8.0)
            .radius(10.0)
            .border(
                if on { 2.0 } else { 1.0 },
                if on && showing {
                    t.accent
                } else if on {
                    t.border_strong
                } else {
                    t.border
                },
            )
            .hover(t.hover)
            .focus_ring(2.0, 1.0, t.focus)
            .pressable_app(move |app: &mut App| crate::settings::choose_theme(app, pick.clone(), dark))
            .child(thumbnail(&theme))
            .child(
                col()
                    .gap(2.0)
                    .px(4.0)
                    .pb(4.0)
                    .child(text(name).font(ui::LABEL).color(t.text1).truncate())
                    .child(text(note_for(&id)).font(ui::SMALL).color(t.text3).wrap().max_lines(2).h(34.0)),
            )
            .child(badge)
    };
    let label = if dark { t!("theme.dark_themes") } else { t!("theme.light_themes") };
    let mut cards = row()
        .key(if dark { "themes" } else { "themes-light" })
        .role("radiogroup")
        .label(label)
        .gap(12.0)
        .flex_wrap()
        .w_full();
    let built_in: &[(&str, &str, Theme)] = if dark {
        &[("night", t!("theme.dark"), Theme::night())]
    } else {
        &[("light", t!("theme.light"), Theme::light()), ("paper", t!("theme.paper"), Theme::paper())]
    };
    for (id, name, theme) in built_in {
        cards = cards.child(card(id.to_string(), name.to_string(), *theme));
    }
    for th in app.settings.themes.iter().filter(|th| th.mode == mode(dark)) {
        cards = cards.child(card(th.theme_id.clone(), th.name.clone(), Theme::from_tokens_in(&th.tokens, dark)));
    }
    if app.settings.theme_editor.draft.is_none() {
        cards = cards.child(
            col()
                .key(if dark { "theme-make" } else { "theme-make-light" })
                .role("button")
                .label(if dark { t!("theme.make_dark") } else { t!("theme.make_light") })
                .focusable(true)
                .w(216.0)
                .h(152.0)
                .gap(6.0)
                .padding(12.0)
                .center()
                .radius(10.0)
                .border(1.0, t.border_strong)
                .border_dash(4.0, 4.0)
                .hover(t.hover)
                .focus_ring(2.0, 1.0, t.focus)
                .pressable(move |app: &mut App, tx| {
                    let id = current(app, dark);
                    edit_from(app, tx, &id, dark)
                })
                .child(rune::icon(&crate::icons::PLUS, 20.0).color(t.text2).a11y_hidden())
                .child(
                    text(t!("theme.make"))
                        .font(ui::LABEL)
                        .color(t.text1)
                        .wrap()
                        .align(rune::Align::Center)
                        .a11y_hidden(),
                )
                .child(
                    text(t!("theme.make.note"))
                        .font(ui::SMALL)
                        .color(t.text3)
                        .wrap()
                        .align(rune::Align::Center)
                        .a11y_hidden(),
                ),
        );
    }
    col().w_full().gap(10.0).child(text(label).font(ui::GROUP).color(t.text1)).child(cards)
}

/// Light, dark or the system's: three icons with their names, the one in use pressed.
fn appearance(app: &App) -> El {
    use crate::theme::Appearance;
    let t = &app.theme;
    let options = [
        (Appearance::Light, &crate::icons::SUN, t!("theme.mode.light")),
        (Appearance::Dark, &crate::icons::MOON, t!("theme.mode.dark")),
        (Appearance::System, &crate::icons::MONITOR, t!("theme.mode.system")),
    ];
    let mut choices = row().key("appearance").role("radiogroup").label(t!("theme.mode")).gap(8.0);
    for (choice, icon, name) in options {
        let on = app.looks.appearance == choice;
        choices = choices.child(
            col()
                .key(format!("appearance-{}", choice.id()))
                .role("radio")
                .label(name)
                .checked(on)
                .focusable(true)
                .w(112.0)
                .py(12.0)
                .gap(6.0)
                .center()
                .radius(10.0)
                .border(if on { 2.0 } else { 1.0 }, if on { t.accent } else { t.border })
                .hover(t.hover)
                .press_scale(0.97)
                .focus_ring(2.0, 1.0, t.focus)
                .pressable_app(move |app: &mut App| crate::settings::set_appearance(app, choice))
                .child(ui::selection_slot(t, "appearance", 10.0, on))
                .child(
                    col()
                        .gap(6.0)
                        .center()
                        .child(rune::icon(icon, 20.0).color(if on { t.text1 } else { t.text2 }).a11y_hidden())
                        .child(text(name).font(ui::SMALL).color(if on { t.text1 } else { t.text2 }).a11y_hidden()),
                ),
        );
    }
    let note = match app.looks.appearance {
        Appearance::System => t!("theme.mode.system.note"),
        _ => t!("theme.mode.note"),
    };
    col()
        .w_full()
        .gap(10.0)
        .child(text(t!("theme.mode")).font(ui::GROUP).color(t.text1))
        .child(choices)
        .child(text(note).font(ui::SMALL).color(t.text3).wrap())
}

/// The Theme section of Appearance: light, dark or the system's, then each side's themes,
/// the side on screen first.
pub fn view(app: &App) -> El {
    let t = &app.theme;
    let ed = &app.settings.theme_editor;
    let showing = app.theme.dark;
    let mut body = col().w_full().gap(24.0).child(appearance(app)).child(grid(app, showing)).child(grid(app, !showing));
    let chosen = current(app, showing);
    if let Some(mine) = app.settings.themes.iter().find(|th| th.theme_id == chosen && th.mode == mode(showing)) {
        let (edit_id, delete_id) = (mine.theme_id.clone(), mine.theme_id.clone());
        body = body.child(
            row()
                .key("theme-actions")
                .gap(10.0)
                .center_y()
                .child(text(t!("theme.yours", name = mine.name)).font(ui::SMALL).color(t.text3).grow(1.0))
                .child(ui::icon_button(t, "theme-edit", &crate::icons::PEN, t!("theme.edit"), move |app, tx| {
                    edit_from(app, tx, &edit_id, showing)
                }))
                .child(if ed.busy {
                    ui::icon_button(t, "theme-delete", &crate::icons::TRASH, t!("theme.delete"), |_, _| {})
                } else {
                    ui::icon_button(t, "theme-delete", &crate::icons::TRASH, t!("theme.delete"), move |app, _| {
                        remove(app, delete_id.clone())
                    })
                }),
        );
    }
    if let Some(problem) = &ed.problem {
        body =
            body.child(text(problem.clone()).key("theme-problem").role("alert").font(ui::SMALL).color(t.danger).wrap());
    }
    body.key("theme-picker")
}
