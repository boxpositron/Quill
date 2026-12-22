use rune::tok::{Family, TextStyle};
use rune::{El, Tx, row, text};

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

/// One choice shown as a group: `toggles` inside a hairline container whose corners
/// follow the nested-radius rule (5 outside, 2 padding, the toggles' 3 inside).
pub fn segmented(t: &Theme, key: &str, label: &str, toggles: impl IntoIterator<Item = El>) -> El {
    toggles.into_iter().fold(
        row().key(key).role("group").label(label).gap(2.0).padding(2.0).radius(5.0).border(1.0, t.border),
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

pub fn strip_html(html: &str) -> String {
    const BLOCK: [&str; 12] = ["p", "/p", "br", "li", "/li", "h1", "h2", "h3", "/h1", "/h2", "/h3", "div"];
    let mut out = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(open) = rest.find('<') {
        out.push_str(&rest[..open]);
        let Some(close) = rest[open..].find('>') else { break };
        let tag = rest[open + 1..open + close]
            .split_whitespace()
            .next()
            .unwrap_or_default()
            .trim_end_matches('/')
            .to_ascii_lowercase();
        if BLOCK.contains(&tag.as_str()) {
            out.push(' ');
        }
        rest = &rest[open + close + 1..];
    }
    out.push_str(rest);
    let decoded = out
        .replace("&nbsp;", " ")
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'");
    decoded.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn excerpt(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let cut: String = s.chars().take(max).collect();
    format!("{}…", cut.trim_end())
}
