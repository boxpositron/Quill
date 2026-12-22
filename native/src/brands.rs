//! Providers' and services' own logos (credited in assets/brands), each on a tile in the
//! brand's colour. Puter has no published logo there, so it keeps a lettered tile.

use rune::{Color, El, row, text};

use crate::theme::Theme;
use crate::ui;

pub static OPENAI: rune::Icon = rune::Icon::svg("brand:openai", include_str!("../assets/brands/openai.svg"));
pub static GROQ: rune::Icon = rune::Icon::svg("brand:groq", include_str!("../assets/brands/groq.svg"));
pub static DEEPSEEK: rune::Icon = rune::Icon::svg("brand:deepseek", include_str!("../assets/brands/deepseek.svg"));
pub static MISTRAL: rune::Icon = rune::Icon::svg("brand:mistral", include_str!("../assets/brands/mistral.svg"));
pub static OPENROUTER: rune::Icon =
    rune::Icon::svg("brand:openrouter", include_str!("../assets/brands/openrouter.svg"));
pub static DROPBOX: rune::Icon = rune::Icon::svg("brand:dropbox", include_str!("../assets/brands/dropbox.svg"));
pub static ZOTERO: rune::Icon = rune::Icon::svg("brand:zotero", include_str!("../assets/brands/zotero.svg"));
pub static ORCID: rune::Icon = rune::Icon::svg("brand:orcid", include_str!("../assets/brands/orcid.svg"));
pub static DRIVE: rune::Icon = rune::Icon::svg("brand:drive", include_str!("../assets/brands/googledrive.svg"));
pub static OLLAMA: rune::Icon = rune::Icon::svg("brand:ollama", include_str!("../assets/brands/ollama.svg"));

/// The provider a preset key, a provider id or an address belongs to.
pub fn which(hint: &str) -> Option<&'static str> {
    let h = hint.to_lowercase();
    [
        ("openrouter", "openrouter"),
        ("openai", "openai"),
        ("groq", "groq"),
        ("deepseek", "deepseek"),
        ("mistral", "mistral"),
        ("puter", "puter"),
        ("ollama", "ollama"),
        ("11434", "ollama"),
        ("dropbox", "dropbox"),
        ("zotero", "zotero"),
        ("orcid", "orcid"),
        ("drive", "drive"),
    ]
    .into_iter()
    .find(|(needle, _)| h.contains(needle))
    .map(|(_, brand)| brand)
}

/// A square tile `size` points wide with the brand's logo, or the name's first letter.
pub fn mark(t: &Theme, brand: Option<&str>, name: &str, size: f32) -> El {
    let hex = |s: &str| crate::theme::css(s).unwrap_or(t.accent);
    let (tile, logo, ink): (Color, Option<&'static rune::Icon>, Option<Color>) = match brand {
        Some("openai") => (
            if t.dark { Color::WHITE } else { hex("#0d0d0d") },
            Some(&OPENAI),
            Some(if t.dark { hex("#0d0d0d") } else { Color::WHITE }),
        ),
        Some("groq") => (hex("#f55036"), Some(&GROQ), Some(Color::WHITE)),
        Some("deepseek") => (hex("#eef1ff"), Some(&DEEPSEEK), None),
        Some("mistral") => (hex("#fff6e0"), Some(&MISTRAL), None),
        Some("openrouter") => (hex("#6566f1"), Some(&OPENROUTER), Some(Color::WHITE)),
        Some("ollama") => (
            if t.dark { Color::WHITE } else { hex("#111111") },
            Some(&OLLAMA),
            Some(if t.dark { hex("#111111") } else { Color::WHITE }),
        ),
        Some("puter") => (hex("#3b54d6"), None, None),
        Some("dropbox") => (hex("#0061fe"), Some(&DROPBOX), Some(Color::WHITE)),
        Some("zotero") => (hex("#cc2936"), Some(&ZOTERO), Some(Color::WHITE)),
        Some("orcid") => (hex("#a6ce39"), Some(&ORCID), Some(Color::WHITE)),
        Some("drive") => (hex("#1fa463"), Some(&DRIVE), Some(Color::WHITE)),
        _ => (hex("#6d4ee6"), None, None),
    };
    let face = match logo {
        Some(icon) => {
            let glyph = rune::icon(icon, size * 0.58);
            match ink {
                Some(c) => glyph.color(c),
                None => glyph,
            }
        }
        None => text(name.chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_default())
            .font(ui::LABEL)
            .color(Color::WHITE),
    };
    row().size(size, size).center().radius(size * 0.26).fill(tile).a11y_hidden().child(face)
}
