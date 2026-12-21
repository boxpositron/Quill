//! Formulas typeset as the web's Mathematics extension typesets them with KaTeX:
//! RaTeX, a Rust re-implementation of KaTeX, lays the LaTeX out with KaTeX's own
//! metrics and writes an SVG of KaTeX's glyph outlines, which Rune rasterizes off
//! the UI thread. LaTeX it cannot read is shown as its source, as the extension
//! shows it when `katex.render` throws.

use ratex_layout::{LayoutOptions, layout, to_display_list, validate_layout};
use ratex_parser::parser::parse;
use ratex_svg::{SvgOptions, render_to_svg};
use ratex_types::color::Color;
use ratex_types::math_style::MathStyle;

/// `.katex { font-size: 1.21em }`: KaTeX's em is 1.21 of the text around it.
pub const KATEX_SCALE: f32 = 1.21;

pub struct Formula {
    pub svg: Vec<u8>,
    /// Its size in points, and how far of its height lies below the baseline.
    pub width: f32,
    pub height: f32,
    pub depth: f32,
}

/// `latex` typeset in display style (a block) or text style (inline), at `em` points
/// per em, in `colour` (`#rrggbb`).
pub fn typeset(latex: &str, display: bool, em: f32, colour: &str) -> Result<Formula, String> {
    let ast = parse(latex).map_err(|e| e.to_string())?;
    let style = if display { MathStyle::Display } else { MathStyle::Text };
    let colour = Color::parse(colour).ok_or_else(|| format!("not a colour: {colour}"))?;
    let lbox = layout(&ast, &LayoutOptions::default().with_style(style).with_color(colour));
    validate_layout(&lbox)?;
    let list = to_display_list(&lbox);
    let options = SvgOptions {
        font_size: f64::from(em),
        padding: 0.0,
        stroke_width: 1.5 * f64::from(em) / 40.0,
        embed_glyphs: true,
        font_dir: String::new(),
    };
    let svg = render_to_svg(&list, &options);
    Ok(Formula {
        svg: svg.into_bytes(),
        width: (list.width * f64::from(em)) as f32,
        height: ((list.height + list.depth) * f64::from(em)) as f32,
        depth: (list.depth * f64::from(em)) as f32,
    })
}

/// A theme colour as the `#rrggbb` RaTeX paints with.
pub fn hex(colour: rune::Color) -> String {
    colour.hex()[..7].to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_formula_typesets_to_glyph_outlines_sized_by_its_box() {
        let formula = typeset("\\frac{a}{b} + \\sqrt{x^2}", true, 20.0, "#1a1a1a").expect("typesets");
        let svg = String::from_utf8(formula.svg).expect("utf-8");
        assert!(svg.starts_with("<svg") || svg.starts_with("<?xml"), "{}", &svg[..60.min(svg.len())]);
        assert!(svg.contains("<path"), "glyphs are outlines, so no KaTeX font has to be installed");
        assert!(!svg.contains("<text"), "no text elements left for a font lookup");
        assert!(formula.width > 20.0 && formula.height > 20.0, "{}x{}", formula.width, formula.height);
        let inline = typeset("\\frac{a}{b}", false, 20.0, "#1a1a1a").expect("typesets");
        assert!(inline.height < formula.height, "text style is smaller than display style");
    }

    /// Each formula's box against the one KaTeX gives in a browser
    /// (`qa/katex-cases.mjs`): width, height above the baseline and depth, in KaTeX
    /// ems. With `RATEX_SVG_DIR` set, also writes each SVG at 121 px per em for that
    /// script's ink comparison.
    #[test]
    fn formulas_are_laid_out_as_the_webs_katex_lays_them_out() {
        let cases: serde_json::Value =
            serde_json::from_str(include_str!("katex_cases.json")).expect("qa/katex-cases.mjs");
        let out = std::env::var_os("RATEX_SVG_DIR").map(std::path::PathBuf::from);
        // Where RaTeX 0.1.16 lays out differently from KaTeX, by how much (em): a root's
        // index is not tucked in by KaTeX's -10/18 em; a big operator's limits sit
        // 0.08 em further out; accents stand 0.067 em higher; `cases` is 0.13 em narrower (its ink is
        // the same: the gap is empty space at its end).
        // Pinned so a RaTeX update that closes (or widens) one is noticed.
        let known: [(&str, &str, f32); 6] = [
            ("\\sqrt[3]{x+y}", "width", 0.327),
            ("\\sum_{i=1}^{n} i^2 = \\frac{n(n+1)(2n+1)}{6}", "height", 0.080),
            ("\\sum_{i=1}^{n} i^2 = \\frac{n(n+1)(2n+1)}{6}", "depth", 0.080),
            ("\\lim_{x \\to 0} \\frac{\\sin x}{x} = 1", "depth", 0.080),
            ("\\hat{x} + \\bar{y} + \\vec{v} + \\tilde{n}", "height", 0.067),
            ("f(x) = \\begin{cases} 1 & x > 0 \\\\ 0 & \\text{otherwise} \\end{cases}", "width", 0.128),
        ];
        for (i, case) in cases["cases"].as_array().expect("cases").iter().enumerate() {
            let latex = case["latex"].as_str().expect("latex");
            let display = case["display"].as_bool().unwrap_or(false);
            let em = 121.0;
            let f = typeset(latex, display, em, "#000000").unwrap_or_else(|e| panic!("{latex}: {e}"));
            let (w, h, d) = (f.width / em, (f.height - f.depth) / em, f.depth / em);
            let want = |k: &str| case[k].as_f64().unwrap_or_default() as f32;
            for (key, got) in [("width", w), ("height", h), ("depth", d)] {
                let gap = (got - want(key)).abs();
                let allowed = known.iter().find(|k| k.0 == latex && k.1 == key).map_or(0.03, |k| k.2 + 0.01);
                assert!(
                    gap <= allowed,
                    "{latex}: {key} {got:.4} em against KaTeX's {:.4} (gap {gap:.4}, allowed {allowed:.3})",
                    want(key)
                );
                if known.iter().any(|k| k.0 == latex && k.1 == key) {
                    assert!(
                        gap > allowed - 0.02,
                        "{latex}: the known {key} gap closed to {gap:.4}; take it off the list"
                    );
                }
            }
            if let Some(dir) = &out {
                std::fs::create_dir_all(dir).expect("svg dir");
                std::fs::write(dir.join(format!("{i}.svg")), &f.svg).expect("svg");
                let meta = serde_json::json!({"width": f.width, "height": f.height, "depth": f.depth});
                std::fs::write(dir.join(format!("{i}.json")), meta.to_string()).expect("meta");
            }
        }
    }

    #[test]
    fn latex_it_cannot_read_is_an_error_not_a_picture() {
        assert!(typeset("\\frac{a}{", true, 20.0, "#000000").is_err());
        assert!(typeset("\\notacommand", true, 20.0, "#000000").is_err());
    }

    #[test]
    fn theme_colours_round_trip_through_hex() {
        for c in ["#1a1a1a", "#f4f1ea", "#336699"] {
            assert_eq!(hex(rune::color::hex(c).expect("hex")), c);
        }
    }
}
