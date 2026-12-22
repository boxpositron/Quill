include!(concat!(env!("OUT_DIR"), "/fonts.rs"));

/// `--font-body`, which base.css gives `body`: every label and control.
pub const SANS: &str = "Inter";
/// `--font-display`, which base.css gives `h1`-`h3`: titles and dialog headings.
pub const DISPLAY_FACE: &str = "Funnel Display, Inter";
/// `--mono` in styles.css.
pub const MONO: &str = "DM Mono";

/// `readingFontStack` in main.jsx. fonts.css registers its open stand-ins under
/// the Word names; Rune knows them by their own, so Arial is Arimo here and
/// Georgia is Gelasio.
pub fn reading(font: &str) -> &'static str {
    match font {
        "Arial" => "Arimo, Inter",
        "Georgia" => "Gelasio, Tinos",
        "DM Mono" => MONO,
        "Inter" => "Inter",
        _ => SANS,
    }
}

/// A run's `fontFamily` (a CSS family list) as Rune can find it: each Word name
/// fonts.css registers a bundled face under becomes that face's own family; any
/// other name is kept, so an installed font is found as a browser would find it.
pub fn span_family(css: &str) -> String {
    css.split(',')
        .map(|name| name.trim().trim_matches(['"', '\'']).trim())
        .filter(|name| !name.is_empty())
        .map(|name| WORD_FACES.iter().find(|(word, _)| word.eq_ignore_ascii_case(name)).map_or(name, |(_, face)| face))
        .collect::<Vec<_>>()
        .join(", ")
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_face_the_web_app_bundles_is_embedded() {
        assert_eq!(super::FONTS.len(), 32, "36 woff2 files, the five Inter weights being one variable face");
        assert!(super::FONTS.iter().all(|f| f.len() > 12 && (f[..4] == [0, 1, 0, 0] || &f[..4] == b"OTTO")));
    }

    #[test]
    fn a_word_font_name_finds_the_face_fonts_css_draws_it_with() {
        assert_eq!(super::span_family("Georgia"), "Gelasio");
        assert_eq!(super::span_family("'Times New Roman', serif"), "Tinos, serif");
        assert_eq!(super::span_family("Calibri"), "Carlito");
        assert_eq!(super::span_family("Optima"), "Optima", "anything else is looked up as named");
        assert_eq!(super::span_family(" , "), "");
        assert!(super::WORD_FACES.len() >= 20, "every @font-face name in fonts.css: {:?}", super::WORD_FACES);
    }
}
