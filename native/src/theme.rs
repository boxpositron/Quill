use quill_core::{account, settings};
use rune::Color;
use serde_json::Value;

use crate::backend::Ctx;

/// The reader's chosen theme: a saved dark theme's tokens over the built-in
/// Dark. Light themes fall back to Dark, as the web app forces them to.
pub fn load(ctx: &Ctx) -> Theme {
    let Ok(chosen) = ctx.block(settings::load(&ctx.pool)).map(|s| s.theme) else { return Theme::night() };
    let themes = ctx.block(account::list_themes(&ctx.pool)).unwrap_or_default();
    themes
        .iter()
        .find(|t| t.theme_id == chosen && t.mode == "dark")
        .map(|t| Theme::from_tokens(&t.tokens))
        .unwrap_or_else(Theme::night)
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

    /// A saved theme's tokens (`custom_themes.tokens_json`) over the base for
    /// its mode, as `themes.js` merges them.
    pub fn from_tokens(tokens: &Value) -> Theme {
        let mut t = Theme::night();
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
        t.selection = ink.alpha(0.22);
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
        let t = Theme::from_tokens(&serde_json::json!({"--main": "#2E3440", "--accent": "#88C0D0"}));
        assert_eq!(t.main, c("#2E3440"));
        assert_eq!(t.sidebar, Theme::night().sidebar);
    }
}
