use quill_core::{account, settings};
use rune::Color;
use serde_json::Value;

use crate::backend::Ctx;

/// Light, dark, or whichever the system is in: the `appearance` setting.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Appearance {
    #[default]
    Dark,
    Light,
    System,
}

impl Appearance {
    /// The stored value; empty, as in every record the Tauri app writes, is dark.
    pub fn parse(value: &str) -> Appearance {
        match value {
            "light" => Appearance::Light,
            "system" => Appearance::System,
            _ => Appearance::Dark,
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Appearance::Dark => "dark",
            Appearance::Light => "light",
            Appearance::System => "system",
        }
    }
}

/// The reader's two themes and when each is painted.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Looks {
    pub appearance: Appearance,
    pub dark: Theme,
    pub light: Theme,
}

impl Default for Looks {
    fn default() -> Self {
        Looks { appearance: Appearance::Dark, dark: Theme::night(), light: Theme::light() }
    }
}

impl Looks {
    /// The theme to paint while the system is (or is not) dark.
    pub fn resolve(&self, system_dark: bool) -> Theme {
        let dark = match self.appearance {
            Appearance::Dark => true,
            Appearance::Light => false,
            Appearance::System => system_dark,
        };
        if dark { self.dark } else { self.light }
    }

    /// The looks a settings record and the saved themes describe.
    pub fn from_settings(s: &settings::Settings, themes: &[account::CustomTheme]) -> Looks {
        Looks {
            appearance: Appearance::parse(&s.appearance),
            dark: by_id(&s.theme, true, themes).unwrap_or_else(Theme::night),
            light: by_id(&s.light_theme, false, themes).unwrap_or_else(Theme::light),
        }
    }
}

/// A theme by id on one side: a built-in, or a saved theme of that mode over its base.
pub fn by_id(id: &str, dark: bool, themes: &[account::CustomTheme]) -> Option<Theme> {
    match (id, dark) {
        ("night", true) => return Some(Theme::night()),
        ("light", false) => return Some(Theme::light()),
        ("paper", false) => return Some(Theme::paper()),
        _ => {}
    }
    let mode = if dark { "dark" } else { "light" };
    themes.iter().find(|t| t.theme_id == id && t.mode == mode).map(|t| Theme::from_tokens_in(&t.tokens, dark))
}

/// The reader's themes, as the settings record and the saved themes describe them.
pub fn load(ctx: &Ctx) -> Looks {
    let Ok(s) = ctx.block(settings::load(&ctx.pool)) else { return Looks::default() };
    let themes = ctx.block(account::list_themes(&ctx.pool)).unwrap_or_default();
    Looks::from_settings(&s, &themes)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Theme {
    pub dark: bool,
    pub main: Color,
    pub backdrop: Color,
    pub sidebar: Color,
    pub chat: Color,
    pub border: Color,
    pub border_strong: Color,
    pub text1: Color,
    pub text2: Color,
    pub text3: Color,
    pub prose: Color,
    pub accent: Color,
    pub on_accent: Color,
    pub publish: Color,
    pub on_publish: Color,
    pub danger: Color,
    pub highlight_bg: Color,
    pub highlight_ink: Color,
    pub focus: Color,
    pub hover: Color,
    pub active: Color,
    pub selection: Color,
    pub scrim: Color,
}

pub fn css(value: &str) -> Option<Color> {
    let v = value.trim();
    if v.starts_with('#') {
        return rune::color::hex(v);
    }
    let inner = v.strip_prefix("rgba(").or_else(|| v.strip_prefix("rgb("))?.strip_suffix(')')?;
    let parts: Vec<f32> = inner.split(',').map(|p| p.trim().parse().ok()).collect::<Option<_>>()?;
    let [r, g, b] = [parts.first()?, parts.get(1)?, parts.get(2)?].map(|c| rune::color::srgb_decode(c / 255.0));
    Some(Color { r, g, b, a: parts.get(3).copied().unwrap_or(1.0) })
}

fn c(hex: &str) -> Color {
    css(hex).unwrap_or(Color::BLACK)
}

impl Theme {
    /// Light's colours read straight from its token set, the base a light theme is
    /// merged over (`from_tokens_in` cannot start from `light()`, which is built on it).
    fn light_base() -> Theme {
        let get = |name: &str| {
            crate::contrast::LIGHT.iter().find(|(k, _)| *k == name).and_then(|(_, v)| css(v)).unwrap_or(Color::BLACK)
        };
        Theme {
            dark: false,
            main: get("--main"),
            backdrop: get("--backdrop"),
            sidebar: get("--sidebar"),
            chat: get("--chat"),
            border: get("--border"),
            border_strong: get("--border-strong"),
            text1: get("--text-1"),
            text2: get("--text-2"),
            text3: get("--text-3"),
            prose: get("--prose"),
            accent: get("--accent"),
            on_accent: get("--on-accent"),
            publish: get("--publish"),
            on_publish: get("--on-publish"),
            danger: get("--danger"),
            highlight_bg: get("--highlight-bg"),
            highlight_ink: get("--highlight-ink"),
            focus: get("--focus-ring"),
            hover: get("--hover"),
            active: get("--active"),
            selection: get("--selection"),
            scrim: get("--scrim"),
        }
    }

    /// Quill's built-in "Dark" (`night`), `gui/src/library/themes.js`.
    pub fn night() -> Theme {
        Theme {
            dark: true,
            main: c("#1A1A1A"),
            backdrop: c("#0A0A0A"),
            sidebar: c("#0F0F0F"),
            chat: c("#181818"),
            border: c("rgba(249, 249, 249, 0.14)"),
            border_strong: c("rgba(249, 249, 249, 0.32)"),
            text1: c("#F9F9F9"),
            text2: c("#D1D5DB"),
            text3: c("#9CA3AF"),
            prose: c("#F1F1F1"),
            accent: c("#F9F9F9"),
            on_accent: c("#1A1A1A"),
            publish: c("#52B788"),
            on_publish: c("#0D1117"),
            danger: c("#FF8A80"),
            highlight_bg: c("#E5E7EB"),
            highlight_ink: c("#0F0F0F"),
            focus: c("rgba(249, 249, 249, 0.62)"),
            hover: c("rgba(249, 249, 249, 0.07)"),
            active: c("rgba(249, 249, 249, 0.12)"),
            selection: c("rgba(249, 249, 249, 0.22)"),
            scrim: c("rgba(0, 0, 0, 0.72)"),
        }
    }

    /// The colour links are drawn in on this page: the editor's pale blue on dark pages,
    /// a deep blue that clears 4.5:1 on light ones.
    pub fn link(&self) -> Color {
        c(if self.dark { "#8ab4f8" } else { "#1D4ED8" })
    }

    /// The built-in Light (`light`): cool white page, plain and bright.
    pub fn light() -> Theme {
        Theme::from_set(&crate::contrast::LIGHT, false)
    }

    /// The built-in Paper (`paper`): warm greys, so the page feels like stock.
    pub fn paper() -> Theme {
        Theme::from_set(&crate::contrast::PAPER, false)
    }

    fn from_set(set: &[(&str, &str)], dark: bool) -> Theme {
        let tokens: serde_json::Map<String, Value> =
            set.iter().map(|(k, v)| (k.to_string(), Value::String(v.to_string()))).collect();
        let mut t = Theme::from_tokens_in(&Value::Object(tokens), dark);
        for (name, value) in set {
            let Some(color) = css(value) else { continue };
            match *name {
                "--hover" => t.hover = color,
                "--active" => t.active = color,
                "--selection" => t.selection = color,
                "--scrim" => t.scrim = color,
                _ => {}
            }
        }
        t
    }

    /// A saved theme's tokens (`custom_themes.tokens_json`) over the base for
    /// its mode, as `themes.js` merges them.
    pub fn from_tokens_in(tokens: &Value, dark: bool) -> Theme {
        let mut t = if dark { Theme::night() } else { Theme::light_base() };
        let get = |name: &str| tokens.get(name).and_then(Value::as_str).and_then(css);
        let slots: [(&str, &mut Color); 18] = [
            ("--main", &mut t.main),
            ("--backdrop", &mut t.backdrop),
            ("--sidebar", &mut t.sidebar),
            ("--chat", &mut t.chat),
            ("--border", &mut t.border),
            ("--border-strong", &mut t.border_strong),
            ("--text-1", &mut t.text1),
            ("--text-2", &mut t.text2),
            ("--text-3", &mut t.text3),
            ("--prose", &mut t.prose),
            ("--accent", &mut t.accent),
            ("--on-accent", &mut t.on_accent),
            ("--publish", &mut t.publish),
            ("--on-publish", &mut t.on_publish),
            ("--danger", &mut t.danger),
            ("--highlight-bg", &mut t.highlight_bg),
            ("--highlight-ink", &mut t.highlight_ink),
            ("--focus-ring", &mut t.focus),
        ];
        for (name, slot) in slots {
            if let Some(color) = get(name) {
                *slot = color;
            }
        }
        let ink = t.text1;
        t.hover = ink.alpha(0.07);
        t.active = ink.alpha(0.12);
        t.selection = ink.alpha(if dark { 0.22 } else { 0.18 });
        t
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn css_colours_parse_as_the_web_app_writes_them() {
        assert_eq!(css("#ffffff"), Some(Color::WHITE));
        let border = css("rgba(249, 249, 249, 0.14)").expect("rgba parses");
        assert!((border.a - 0.14).abs() < 1e-6);
        assert_eq!(css("var(--accent)"), None);
    }

    #[test]
    fn saved_tokens_override_the_base() {
        let t = Theme::from_tokens_in(&serde_json::json!({"--main": "#2E3440", "--accent": "#88C0D0"}), true);
        assert_eq!(t.main, c("#2E3440"));
        assert_eq!(t.sidebar, Theme::night().sidebar);
    }
}
