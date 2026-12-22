use rune::tok::{Family, TextStyle};
use rune::{El, Tx, el, row, text};

use crate::app::{App, Toast};
use crate::theme::Theme;

/// The band the window's own controls sit in, drawn by the app across the top of every
/// screen and left blank (`--space-xl`): the traffic lights on macOS, the caption buttons
/// on Windows, Rune's frame on Linux. Where a native titlebar stays or in full screen,
/// `Cx::chrome_insets` reports no band and none is drawn.
pub const WINDOW_BAND: f32 = 40.0;

pub const SMALL: TextStyle = TextStyle::new(12.0, 400.0);
pub const LABEL: TextStyle = TextStyle::new(13.0, 500.0);
pub const BODY: TextStyle = TextStyle::new(14.0, 400.0);
/// `--tracking-display`, in ems.
const TRACKING_DISPLAY: f32 = -0.02;

/// `h2`, a dialog's or a section's heading, in the display face.
pub const HEADING: TextStyle = TextStyle {
    family: Family::Named(crate::fonts::DISPLAY_FACE),
    tracking: 19.2 * TRACKING_DISPLAY,
    ..TextStyle::new(19.2, 600.0)
};
/// `h1`, a page title, in the display face.
pub const DISPLAY: TextStyle = TextStyle {
    family: Family::Named(crate::fonts::DISPLAY_FACE),
    tracking: 23.0 * TRACKING_DISPLAY,
    ..TextStyle::new(23.0, 600.0)
};
/// `.cover-title`, a document's title on its tile (body face, 17px, 650).
pub const COVER: TextStyle =
    TextStyle { tracking: 17.0 * -0.03, line_height: 17.0 * 1.2, ..TextStyle::new(17.0, 650.0) };
/// `.theme-presets-title` and kin: a group's title in the body face.
pub const GROUP: TextStyle = TextStyle::new(14.0, 600.0);
/// `.usage-stat strong`: a figure on the Usage page.
pub const STAT: TextStyle =
    TextStyle { tracking: 23.0 * -0.03, line_height: 23.0 * 1.08, ..TextStyle::new(23.0, 650.0) };
/// `.document-prose`: 12pt (16 points on screen) at a line height of 1.72.
pub const PROSE: TextStyle = TextStyle { line_height: 16.0 * 1.72, ..TextStyle::new(16.0, 400.0) };
pub fn prose(reading: &'static str) -> TextStyle {
    TextStyle { family: Family::Named(reading), ..PROSE }
}
pub const MONO: TextStyle = TextStyle { family: Family::Mono, ..TextStyle::new(12.0, 500.0) };

/// The action on a press (a click, or Space as AppKit has it) and on Enter, which
/// activates a focused button in the web app's HTML and in GTK.
pub trait Pressable {
    fn pressable(self, on: impl Fn(&mut App, &mut Tx) + 'static) -> El;
    fn pressable_app(self, on: impl Fn(&mut App) + 'static) -> El;
}

impl Pressable for El {
    fn pressable_app(self, on: impl Fn(&mut App) + 'static) -> El {
        self.pressable(move |app, _| on(app))
    }

    fn pressable(self, on: impl Fn(&mut App, &mut Tx) + 'static) -> El {
        let on = std::rc::Rc::new(on);
        let key = on.clone();
        self.on_press(move |app: &mut App, tx: &mut Tx| on(app, tx)).on_key(
            move |app: &mut App, ev: &rune::KeyEvent, tx| {
                let bare = !ev.mods.shift && !ev.mods.cmd && !ev.mods.ctrl && !ev.mods.alt;
                if bare && ev.key == rune::Key::Enter {
                    key(app, tx);
                    return true;
                }
                false
            },
        )
    }
}

pub fn button(t: &Theme, key: &str, label: &str, on: impl Fn(&mut App, &mut Tx) + 'static) -> El {
    row()
        .key(key)
        .role("button")
        .label(label)
        .focusable(true)
        .h(28.0)
        .px(10.0)
        .center_y()
        .radius(3.0)
        .hover(t.hover)
        .press(t.active)
        .focus_ring(2.0, 1.0, t.focus)
        .pressable(on)
        .child(text(label.to_string()).font(LABEL).color(t.text2).a11y_hidden())
}

/// A secondary action that should not compete with the content beside it (a card's
/// Details and Trash): shorter, smaller and in the muted text colour.
pub fn quiet(t: &Theme, key: &str, label: &str, on: impl Fn(&mut App, &mut Tx) + 'static) -> El {
    row()
        .key(key)
        .role("button")
        .label(label)
        .focusable(true)
        .h(24.0)
        .px(8.0)
        .center_y()
        .radius(3.0)
        .hover(t.hover)
        .press(t.active)
        .focus_ring(2.0, 1.0, t.focus)
        .pressable(on)
        .child(text(label.to_string()).font(SMALL).color(t.text3).a11y_hidden())
}

/// The spring selection controls settle on: quick, with a small overshoot, so a choice
/// lands with a bit of life instead of snapping or drifting.
pub const SNAP: rune::Spring = rune::Spring::new(0.22, 0.18);

/// Padding around a text background (a highlight, a suggestion), so the fill sits
/// around the letters instead of ending at their edges.
pub const MARK_PAD: f32 = 2.5;

/// A status label in a rounded outline: green when `tone` is good, red when it is bad,
/// muted otherwise.
pub fn pill(t: &Theme, key: &str, label: &str, tone: Option<bool>) -> El {
    let ink = match tone {
        Some(true) => t.publish,
        Some(false) => t.danger,
        None => t.text3,
    };
    text(label.to_string())
        .key(key)
        .role("status")
        .font(SMALL)
        .color(ink)
        .px(10.0)
        .py(4.0)
        .radius(12.0)
        .border(1.0, if tone.is_some() { ink } else { t.border })
}

/// A switch: a track that fills with the "on" colour and a knob that springs across it.
/// It mirrors in a right-to-left language, as the platform's switches do.
pub fn switch(t: &Theme, on: bool) -> El {
    let travel = if crate::i18n::rtl() { -16.0 } else { 16.0 };
    row()
        .size(40.0, 24.0)
        .padding(2.0)
        .center_y()
        .radius(12.0)
        .fill(if on { t.publish } else { t.active })
        .border(1.0, if on { t.publish } else { t.border })
        .a11y_hidden()
        .child(
            el().size(18.0, 18.0)
                .radius(9.0)
                .fill(rune::Color::WHITE)
                .shadow(1.0, 4.0, rune::Color::BLACK.alpha(0.28))
                .offset(if on { travel } else { 0.0 }, 0.0)
                .offset_motion(SNAP)
                .animated_changes()
                .transition(rune::Transition::none()),
        )
}

/// A radio button: a ring whose centre dot springs in when it is chosen.
pub fn radio(t: &Theme, on: bool) -> El {
    row()
        .size(18.0, 18.0)
        .center()
        .radius(9.0)
        .border(1.5, if on { t.accent } else { t.border_strong })
        .a11y_hidden()
        .child(
            el().size(8.0, 8.0)
                .radius(4.0)
                .fill(t.accent)
                .scale(if on { 1.0 } else { 0.0 })
                .scale_motion(SNAP)
                .animated_changes()
                .transition(rune::Transition::none()),
        )
}

/// The badge on a chosen tile (a theme, a font, a density): a check in a filled circle
/// that grows and fades in rather than popping.
pub fn check_badge(t: &Theme, on: bool) -> El {
    row()
        .size(22.0, 22.0)
        .center()
        .radius(11.0)
        .fill(t.accent)
        .shadow(1.0, 4.0, rune::Color::BLACK.alpha(0.2))
        .opacity(if on { 1.0 } else { 0.0 })
        .scale(if on { 1.0 } else { 0.4 })
        .scale_motion(SNAP)
        .animated_changes()
        .transition(rune::Transition::none())
        .a11y_hidden()
        .child(rune::icon(&crate::icons::CHECK, 13.0).color(t.on_accent))
}

/// Where a group's highlight sits in one option: the highlight on the chosen one, and an
/// empty placeholder on the rest, so the option's other children keep their places and
/// nothing in it is remounted when the choice moves.
pub fn selection_slot(t: &Theme, group: &str, radius: f32, on: bool) -> El {
    if on { selection(t, group, radius) } else { el().absolute(0.0, 0.0).size(0.0, 0.0).a11y_hidden() }
}

/// The highlight behind the chosen item of a group, keyed by the group so it glides from
/// the old choice to the new one instead of jumping.
pub fn selection(t: &Theme, group: &str, radius: f32) -> El {
    el().absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .radius(radius)
        .fill(t.active)
        .matched(format!("{group}-selection"))
        .matched_in_place()
        .matched_motion(SNAP)
        .animated_changes()
        .transition(rune::Transition::none())
        .a11y_hidden()
}

/// One option of a segmented control: `toggle`, with the group's highlight gliding to it.
pub fn segment(
    t: &Theme,
    group: &str,
    key: &str,
    label: &str,
    on: bool,
    press: impl Fn(&mut App, &mut Tx) + 'static,
) -> El {
    let option = row()
        .key(key)
        .role("radio")
        .label(label)
        .checked(on)
        .focusable(true)
        .h(28.0)
        .min_w(28.0)
        .px(10.0)
        .center()
        .radius(4.0)
        .hover(t.hover)
        .focus_ring(2.0, 1.0, t.focus)
        .pressable(press);
    option
        .child(selection_slot(t, group, 4.0, on))
        .child(text(label.to_string()).font(LABEL).color(if on { t.text1 } else { t.text2 }).a11y_hidden())
}

/// A segment that shows only an icon, with `label` as its name and tooltip.
pub fn icon_segment(
    t: &Theme,
    group: &str,
    key: &str,
    icon: &'static rune::Icon,
    label: &str,
    on: bool,
    press: impl Fn(&mut App, &mut Tx) + 'static,
) -> El {
    row()
        .key(key)
        .role("radio")
        .label(label)
        .checked(on)
        .focusable(true)
        .size(32.0, 28.0)
        .center()
        .radius(4.0)
        .hover(t.hover)
        .focus_ring(2.0, 1.0, t.focus)
        .help(label)
        .pressable(press)
        .child(selection_slot(t, group, 4.0, on))
        .child(rune::icon(icon, 15.0).color(if on { t.text1 } else { t.text2 }).a11y_hidden())
}

/// `toggle` as an icon, with `help` as its name and tooltip.
pub fn icon_toggle(
    t: &Theme,
    key: &str,
    icon: &'static rune::Icon,
    help: &str,
    on: bool,
    press: impl Fn(&mut App, &mut Tx) + 'static,
) -> El {
    row()
        .key(key)
        .role("button")
        .label(help)
        .checked(on)
        .focusable(true)
        .size(30.0, 28.0)
        .center()
        .radius(3.0)
        .fill(if on { t.active } else { rune::Color::TRANSPARENT })
        .hover(t.hover)
        .press(t.active)
        .focus_ring(2.0, 1.0, t.focus)
        .help(help)
        .pressable(press)
        .child(rune::icon(icon, 15.0).color(if on { t.text1 } else { t.text2 }).a11y_hidden())
}

/// One choice shown as a group: `toggles` inside a hairline container whose corners
/// follow the nested-radius rule (5 outside, 2 padding, the toggles' 3 inside).
pub fn segmented(t: &Theme, key: &str, label: &str, toggles: impl IntoIterator<Item = El>) -> El {
    toggles.into_iter().fold(
        row().key(key).role("radiogroup").label(label).gap(2.0).padding(2.0).radius(6.0).fill(t.hover).focus_group(),
        El::child,
    )
}

/// A square button that shows only an icon: `label` is its accessible name and its tooltip,
/// so a screen reader and a hovering pointer both get the words the icon stands for.
pub fn icon_button(
    t: &Theme,
    key: &str,
    icon: &'static rune::Icon,
    label: &str,
    on: impl Fn(&mut App, &mut Tx) + 'static,
) -> El {
    row()
        .key(key)
        .role("button")
        .label(label)
        .focusable(true)
        .size(32.0, 32.0)
        .center()
        .radius(6.0)
        .hover(t.hover)
        .press(t.active)
        .focus_ring(2.0, 1.0, t.focus)
        .help(label)
        .pressable(on)
        .child(rune::icon(icon, 16.0).color(t.text2).a11y_hidden())
}

pub fn primary(t: &Theme, key: &str, label: &str, on: impl Fn(&mut App, &mut Tx) + 'static) -> El {
    row()
        .key(key)
        .role("button")
        .label(label)
        .focusable(true)
        .h(32.0)
        .px(14.0)
        .center_y()
        .radius(3.0)
        .fill(t.accent)
        .hover(t.on_accent.alpha(0.08))
        .press(t.on_accent.alpha(0.16))
        .focus_ring(2.0, 2.0, t.focus)
        .pressable(on)
        .child(text(label.to_string()).font(LABEL).color(t.on_accent).a11y_hidden())
}

pub fn danger(t: &Theme, key: &str, label: &str, on: impl Fn(&mut App, &mut Tx) + 'static) -> El {
    row()
        .key(key)
        .role("button")
        .label(label)
        .focusable(true)
        .h(32.0)
        .px(14.0)
        .center_y()
        .radius(3.0)
        .fill(t.danger)
        .hover(t.on_accent.alpha(0.08))
        .press(t.on_accent.alpha(0.16))
        .focus_ring(2.0, 2.0, t.focus)
        .pressable(on)
        .child(text(label.to_string()).font(LABEL).color(t.on_accent).a11y_hidden())
}

pub fn toggle(
    t: &Theme,
    key: &str,
    label: &str,
    help: &str,
    on: bool,
    press: impl Fn(&mut App, &mut Tx) + 'static,
) -> El {
    row()
        .key(key)
        .role("button")
        .label(help)
        .checked(on)
        .focusable(true)
        .h(28.0)
        .min_w(28.0)
        .px(8.0)
        .center()
        .radius(3.0)
        .fill(if on { t.active } else { rune::Color::TRANSPARENT })
        .hover(t.hover)
        .press(t.active)
        .focus_ring(2.0, 1.0, t.focus)
        .pressable(press)
        .child(text(label.to_string()).font(LABEL).color(if on { t.text1 } else { t.text2 }).a11y_hidden())
}

/// A formatting toolbar button: `toggle` with the web's MorphTip label shown above it at
/// once on hover, and straight away on the next button while one is showing.
pub fn tool(
    t: &Theme,
    key: &str,
    label: &str,
    help: &str,
    on: bool,
    press: impl Fn(&mut App, &mut Tx) + 'static,
) -> El {
    toggle(t, key, label, help, on, press).help(help).help_above().help_delay(0.0)
}

pub fn notice_error(t: &Theme, message: &str) -> El {
    row()
        .role("alert")
        .w_full()
        .px(12.0)
        .py(8.0)
        .radius(3.0)
        .border(1.0, t.danger)
        .child(text(message.to_string()).font(BODY).color(t.danger).wrap())
}

pub fn toast(t: &Theme, toast: &Toast) -> El {
    row()
        .key(format!("toast-{}", toast.id))
        .role(if toast.error { "alert" } else { "status" })
        .label(toast.text.clone())
        .max_w(520.0)
        .px(14.0)
        .py(10.0)
        .radius(3.0)
        .fill(t.sidebar)
        .border(1.0, if toast.error { t.danger } else { t.border_strong })
        .shadow(8.0, 24.0, t.scrim.alpha(0.5))
        .child(text(toast.text.clone()).font(BODY).color(if toast.error { t.danger } else { t.text1 }).wrap())
}

/// The text of an HTML body, one entry per block (paragraph, heading, list item),
/// entities decoded and whitespace collapsed; empty blocks are dropped.
pub fn html_paragraphs(html: &str) -> Vec<String> {
    const BLOCK: [&str; 12] = ["p", "/p", "br", "li", "/li", "h1", "h2", "h3", "/h1", "/h2", "/h3", "div"];
    let mut blocks = vec![String::new()];
    let mut rest = html;
    while let Some(open) = rest.find('<') {
        blocks.last_mut().expect("one block").push_str(&rest[..open]);
        let Some(close) = rest[open..].find('>') else { break };
        let tag = rest[open + 1..open + close]
            .split_whitespace()
            .next()
            .unwrap_or_default()
            .trim_end_matches('/')
            .to_ascii_lowercase();
        if BLOCK.contains(&tag.as_str()) {
            blocks.push(String::new());
        }
        rest = &rest[open + close + 1..];
    }
    blocks.last_mut().expect("one block").push_str(rest);
    blocks
        .into_iter()
        .map(|b| {
            let decoded = b
                .replace("&nbsp;", " ")
                .replace("&amp;", "&")
                .replace("&lt;", "<")
                .replace("&gt;", ">")
                .replace("&quot;", "\"")
                .replace("&#39;", "'");
            decoded.split_whitespace().collect::<Vec<_>>().join(" ")
        })
        .filter(|b| !b.is_empty())
        .collect()
}

pub fn strip_html(html: &str) -> String {
    html_paragraphs(html).join(" ")
}

pub fn excerpt(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let cut: String = s.chars().take(max).collect();
    format!("{}…", cut.trim_end())
}

/// An empty page: a tinted mark, what the page is for, and the one thing to do next.
pub fn empty_state(
    t: &Theme,
    key: &str,
    icon: &'static rune::Icon,
    hue: rune::Color,
    title: &str,
    body: &str,
    action: Option<El>,
) -> El {
    let art = row()
        .size(120.0, 120.0)
        .center()
        .radius(60.0)
        .fill(hue.alpha(if t.dark { 0.1 } else { 0.07 }))
        .a11y_hidden()
        .child(
            row()
                .size(84.0, 84.0)
                .center()
                .radius(42.0)
                .fill(hue.alpha(if t.dark { 0.22 } else { 0.15 }))
                .child(rune::icon(icon, 36.0).color(hue)),
        )
        .child(el().absolute(92.0, 14.0).size(12.0, 12.0).radius(6.0).fill(hue.alpha(0.35)))
        .child(el().absolute(14.0, 88.0).size(8.0, 8.0).radius(4.0).fill(hue.alpha(0.25)));
    rune::col()
        .key(key.to_string())
        .role("status")
        .w_full()
        .pt(64.0)
        .pb(40.0)
        .px(24.0)
        .items_center()
        .gap(10.0)
        .child(art)
        .child(text(title.to_string()).font(HEADING).color(t.text1).pt(10.0).align(rune::Align::Center).wrap())
        .child(text(body.to_string()).font(BODY).color(t.text3).wrap().align(rune::Align::Center).max_w(440.0))
        .children(action.map(|a| row().pt(10.0).child(a)))
}
