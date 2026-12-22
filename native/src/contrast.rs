//! WCAG contrast and the pairs a theme has to satisfy: `gui/src/library/contrast.js`,
//! with the theme resolution it is checked against (`resolveTheme`, `missingTokens` in
//! `themes.js`). The theme editor refuses to save a palette that fails a pair, as the
//! web's does, so the arithmetic follows the JS step by step, quirks included, and is
//! checked against cases the web's own modules produced (`qa/contrast-cases.mjs`).

use std::collections::BTreeMap;

pub type Tokens = BTreeMap<String, String>;

/// The built-in Dark (`night`) tokens, the base a saved dark theme is merged over.
pub const NIGHT: [(&str, &str); 32] = [
    ("--main", "#1A1A1A"),
    ("--sidebar", "#0F0F0F"),
    ("--chat", "#181818"),
    ("--backdrop", "#0A0A0A"),
    ("--text-1", "#F9F9F9"),
    ("--text-2", "#D1D5DB"),
    ("--text-3", "#9CA3AF"),
    ("--prose", "#F1F1F1"),
    ("--accent", "#F9F9F9"),
    ("--accent-soft", "rgba(249, 249, 249, 0.12)"),
    ("--border", "rgba(249, 249, 249, 0.14)"),
    ("--border-strong", "rgba(249, 249, 249, 0.32)"),
    ("--hover", "rgba(249, 249, 249, 0.07)"),
    ("--active", "rgba(249, 249, 249, 0.12)"),
    ("--selection", "rgba(249, 249, 249, 0.22)"),
    ("--publish", "#52B788"),
    ("--publish-hover", "#63C496"),
    ("--scrollbar-thumb", "rgba(255, 255, 255, 0.18)"),
    (
        "--backdrop-gradient",
        "radial-gradient(ellipse 55% 34% at 50% 8%, rgba(48, 48, 48, 0.6), rgba(10, 10, 10, 0) 72%), linear-gradient(180deg, #151515, #0A0A0A 56%, #060606)",
    ),
    ("--scrim", "rgba(0, 0, 0, 0.72)"),
    ("--brand-filter", "invert(1)"),
    ("--accent-hover", "color-mix(in srgb, var(--accent) 88%, #000)"),
    ("--highlight-bg", "#E5E7EB"),
    ("--highlight-ink", "#0F0F0F"),
    ("--focus-ring", "rgba(249, 249, 249, 0.62)"),
    ("--danger", "#FF8A80"),
    ("--on-accent", "#1A1A1A"),
    ("--on-publish", "#0D1117"),
    ("--shadow-1", "0 1px 2px rgba(0, 0, 0, 0.35)"),
    ("--shadow-2", "0 8px 24px rgba(0, 0, 0, 0.45)"),
    ("--shadow-3", "0 40px 90px -25px rgba(0, 0, 0, 0.7)"),
    ("--brand-filter-opacity", "0.94"),
];

/// The built-in Light (`light`) tokens, from `themes.js` before light mode was removed
/// from the Tauri app (`c24e790^`): the base a saved light theme is merged over.
pub const LIGHT: [(&str, &str); 32] = [
    ("--main", "#F4F4F4"),
    ("--sidebar", "#EBEBEB"),
    ("--chat", "#F8F8F8"),
    ("--backdrop", "#E2E2E2"),
    ("--text-1", "#0F0F0F"),
    ("--text-2", "#4B5563"),
    ("--text-3", "#5A606C"),
    ("--prose", "#0F0F0F"),
    ("--accent", "#1A1A1A"),
    ("--accent-soft", "rgba(26, 26, 26, 0.10)"),
    ("--border", "rgba(26, 26, 26, 0.10)"),
    ("--border-strong", "rgba(26, 26, 26, 0.24)"),
    ("--hover", "rgba(26, 26, 26, 0.07)"),
    ("--active", "rgba(26, 26, 26, 0.12)"),
    ("--selection", "rgba(26, 26, 26, 0.18)"),
    ("--publish", "#28744a"),
    ("--publish-hover", "#206038"),
    ("--scrollbar-thumb", "rgba(0, 0, 0, 0.16)"),
    (
        "--backdrop-gradient",
        "radial-gradient(ellipse 55% 34% at 50% 8%, rgba(255, 255, 255, 0.9), rgba(255, 255, 255, 0) 72%), linear-gradient(180deg, #ececec, #e2e2e2 53%, #dadada)",
    ),
    ("--scrim", "rgba(16, 22, 38, 0.46)"),
    ("--brand-filter", "none"),
    ("--accent-hover", "color-mix(in srgb, var(--accent) 88%, #000)"),
    ("--highlight-bg", "#E5E7EB"),
    ("--highlight-ink", "#0F0F0F"),
    ("--focus-ring", "rgba(26, 26, 26, 0.62)"),
    ("--danger", "#B3261E"),
    ("--on-accent", "#F9F9F9"),
    ("--on-publish", "#FFFFFF"),
    ("--shadow-1", "0 1px 2px rgba(0, 0, 0, 0.06), 0 3px 8px -3px rgba(0, 0, 0, 0.08)"),
    ("--shadow-2", "0 8px 28px rgba(0, 0, 0, 0.16), 0 2px 6px rgba(0, 0, 0, 0.08)"),
    ("--shadow-3", "0 40px 90px -25px rgba(20, 30, 50, 0.28)"),
    ("--brand-filter-opacity", "1"),
];

/// The built-in Paper (`paper`) tokens, from the same file: warm greys and a blue accent.
pub const PAPER: [(&str, &str); 32] = [
    ("--main", "#fbfaf7"),
    ("--sidebar", "#f2f0eb"),
    ("--chat", "#f8f7f2"),
    ("--backdrop", "#e5e3dd"),
    ("--text-1", "#22201d"),
    ("--text-2", "#67635b"),
    ("--text-3", "#69625a"),
    ("--prose", "#36332e"),
    ("--accent", "#2b5fd4"),
    ("--accent-soft", "rgba(43, 95, 212, 0.14)"),
    ("--border", "rgba(35, 30, 22, 0.1)"),
    ("--border-strong", "rgba(35, 30, 22, 0.24)"),
    ("--hover", "rgba(35, 30, 22, 0.05)"),
    ("--active", "rgba(35, 30, 22, 0.08)"),
    ("--selection", "rgba(43, 95, 212, 0.22)"),
    ("--publish", "#28744a"),
    ("--publish-hover", "#206038"),
    ("--scrollbar-thumb", "rgba(0, 0, 0, 0.16)"),
    (
        "--backdrop-gradient",
        "radial-gradient(ellipse 55% 34% at 50% 8%, rgba(255, 255, 255, 0.9), rgba(255, 255, 255, 0) 72%), linear-gradient(180deg, #ece9e2, #e5e1d9 53%, #dfdbd2)",
    ),
    ("--scrim", "rgba(16, 22, 38, 0.46)"),
    ("--brand-filter", "none"),
    ("--accent-hover", "color-mix(in srgb, var(--accent) 88%, #000)"),
    ("--highlight-bg", "#f6e9a8"),
    ("--highlight-ink", "#262320"),
    ("--focus-ring", "rgba(43, 95, 212, 0.75)"),
    ("--danger", "#b3261e"),
    ("--on-accent", "#ffffff"),
    ("--on-publish", "#ffffff"),
    ("--shadow-1", "0 1px 2px rgba(0, 0, 0, 0.06), 0 3px 8px -3px rgba(0, 0, 0, 0.08)"),
    ("--shadow-2", "0 8px 28px rgba(0, 0, 0, 0.16), 0 2px 6px rgba(0, 0, 0, 0.08)"),
    ("--shadow-3", "0 40px 90px -25px rgba(20, 30, 50, 0.28)"),
    ("--brand-filter-opacity", "1"),
];

/// `REQUIRED_PAIRS`: label, foreground, minimum, background (`--main` when absent).
pub const PAIRS: [(&str, &str, f64, &str); 21] = [
    ("text-1", "--text-1", 4.5, "--main"),
    ("text-2", "--text-2", 4.5, "--main"),
    ("text-3", "--text-3", 4.5, "--main"),
    ("text-3 on sidebar", "--text-3", 4.5, "--sidebar"),
    ("text-2 on sidebar", "--text-2", 4.5, "--sidebar"),
    ("text-1 on sidebar", "--text-1", 4.5, "--sidebar"),
    ("text-3 on chat", "--text-3", 4.5, "--chat"),
    ("text-2 on chat", "--text-2", 4.5, "--chat"),
    ("text-1 on chat", "--text-1", 4.5, "--chat"),
    ("prose", "--prose", 4.5, "--main"),
    ("accent (links)", "--accent", 4.5, "--main"),
    ("accent on sidebar", "--accent", 4.5, "--sidebar"),
    ("accent on chat", "--accent", 4.5, "--chat"),
    ("on-accent on accent", "--on-accent", 4.5, "--accent"),
    ("on-publish on publish", "--on-publish", 4.5, "--publish"),
    ("publish (status text)", "--publish", 4.5, "--main"),
    ("main on text-1 (solid action)", "--main", 4.5, "--text-1"),
    ("danger", "--danger", 4.5, "--main"),
    ("danger on sidebar", "--danger", 4.5, "--sidebar"),
    ("highlight ink", "--highlight-ink", 4.5, "--highlight-bg"),
    ("accent focus ring", "--focus-ring", 3.0, "--main"),
];

const CORE: [&str; 11] = [
    "--main",
    "--sidebar",
    "--chat",
    "--backdrop",
    "--text-1",
    "--text-2",
    "--text-3",
    "--prose",
    "--accent",
    "--border",
    "--border-strong",
];

/// `resolveTheme` for a draft: its mode's base (Dark's tokens, or Light's), the draft's
/// trimmed values over them.
pub fn resolve(draft: &Tokens, dark: bool) -> Tokens {
    let base: &[(&str, &str)] = if dark { &NIGHT } else { &LIGHT };
    let mut out: Tokens = base.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
    for (name, value) in draft {
        let (name, value) = (name.trim(), value.trim());
        if out.contains_key(name) && !value.is_empty() {
            out.insert(name.to_string(), value.to_string());
        }
    }
    out
}

/// `missingTokens`: the core palette and every measured token must be set.
pub fn missing(tokens: &Tokens) -> Vec<String> {
    let mut required: Vec<&str> = CORE.to_vec();
    for (_, fg, _, bg) in PAIRS {
        for name in [fg, bg] {
            if !required.contains(&name) {
                required.push(name);
            }
        }
    }
    required
        .into_iter()
        .filter(|name| tokens.get(*name).is_none_or(|v| v.trim().is_empty()))
        .map(str::to_string)
        .collect()
}

/// JavaScript's `parseFloat`: the longest leading decimal number, `NaN` for none.
fn parse_float(s: &str) -> f64 {
    let s = s.trim_start();
    let mut end = 0;
    let bytes = s.as_bytes();
    if end < bytes.len() && (bytes[end] == b'+' || bytes[end] == b'-') {
        end += 1;
    }
    let mut digits = false;
    while end < bytes.len() && bytes[end].is_ascii_digit() {
        end += 1;
        digits = true;
    }
    if end < bytes.len() && bytes[end] == b'.' {
        end += 1;
        while end < bytes.len() && bytes[end].is_ascii_digit() {
            end += 1;
            digits = true;
        }
    }
    if !digits {
        return f64::NAN;
    }
    s[..end].parse().unwrap_or(f64::NAN)
}

fn js_round(x: f64) -> f64 {
    (x + 0.5).floor()
}

fn parts(inner: &str) -> Vec<&str> {
    inner.split(|c: char| c.is_whitespace() || c == ',' || c == '/').filter(|p| !p.is_empty()).collect()
}

/// `parseColor`: `#rgb`, `#rgba`, `#rrggbb`, `#rrggbbaa`, `rgb()`/`rgba()` and
/// `hsl()`/`hsla()` as `[r, g, b]`; anything else (`color-mix()`, a keyword) is
/// unmeasurable.
pub fn parse_color(value: &str) -> Option<[f64; 3]> {
    let text = value.trim().to_lowercase();
    if text.is_empty() {
        return None;
    }
    if let Some(digits) = text.strip_prefix('#') {
        if !digits.chars().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
        let byte = |s: &str| u8::from_str_radix(s, 16).ok().map(f64::from);
        let short = |i: usize| byte(&digits[i..i + 1].repeat(2));
        return match digits.len() {
            3 | 4 => Some([short(0)?, short(1)?, short(2)?]),
            6 | 8 => Some([byte(&digits[0..2])?, byte(&digits[2..4])?, byte(&digits[4..6])?]),
            _ => None,
        };
    }
    let inner = |prefix: [&str; 2]| {
        prefix
            .iter()
            .find_map(|p| text.strip_prefix(p))
            .and_then(|rest| rest.strip_prefix('('))
            .and_then(|r| r.strip_suffix(')'))
    };
    if let Some(inner) = inner(["rgba", "rgb"]) {
        let p = parts(inner);
        if p.len() < 3 {
            return None;
        }
        let mut out = [0.0; 3];
        for (slot, part) in out.iter_mut().zip(&p[..3]) {
            let v = if part.ends_with('%') { js_round(parse_float(part) / 100.0 * 255.0) } else { parse_float(part) };
            if !v.is_finite() {
                return None;
            }
            *slot = v.clamp(0.0, 255.0);
        }
        return Some(out);
    }
    if let Some(inner) = inner(["hsla", "hsl"]) {
        let p = parts(inner);
        if p.len() < 3 {
            return None;
        }
        let (h, s, l) = (parse_float(p[0]), parse_float(p[1]) / 100.0, parse_float(p[2]) / 100.0);
        if ![h, s, l].iter().all(|v| v.is_finite()) {
            return None;
        }
        let sat = (1.0 - (2.0 * l - 1.0).abs()) * s;
        let hue = (((h % 360.0) + 360.0) % 360.0) / 60.0;
        let x = sat * (1.0 - ((hue % 2.0) - 1.0).abs());
        let (r, g, b) = match hue {
            h if h < 1.0 => (sat, x, 0.0),
            h if h < 2.0 => (x, sat, 0.0),
            h if h < 3.0 => (0.0, sat, x),
            h if h < 4.0 => (0.0, x, sat),
            h if h < 5.0 => (x, 0.0, sat),
            _ => (sat, 0.0, x),
        };
        let offset = l - sat / 2.0;
        return Some([r, g, b].map(|c| js_round((c + offset) * 255.0)));
    }
    None
}

fn luminance(rgb: [f64; 3]) -> f64 {
    let lin = |c: f64| {
        let c = c / 255.0;
        if c <= 0.03928 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * lin(rgb[0]) + 0.7152 * lin(rgb[1]) + 0.0722 * lin(rgb[2])
}

/// The WCAG contrast ratio of two colours.
pub fn contrast(a: [f64; 3], b: [f64; 3]) -> f64 {
    let (l1, l2) = (luminance(a), luminance(b));
    let (hi, lo) = if l1 > l2 { (l1, l2) } else { (l2, l1) };
    (hi + 0.05) / (lo + 0.05)
}

/// `composite`: a translucent colour flattened over an opaque backdrop.
fn composite(color: &str, backdrop: &str) -> Option<[f64; 3]> {
    let base = parse_color(backdrop)?;
    let text = color.trim().to_lowercase();
    let alpha = ["rgba(", "rgb("]
        .iter()
        .find_map(|p| text.strip_prefix(p))
        .and_then(|r| r.strip_suffix(')'))
        .and_then(|inner| parts(inner).get(3).map(|a| parse_float(a)));
    let source = parse_color(&text)?;
    let opacity = alpha.unwrap_or(1.0);
    if !opacity.is_finite() {
        return None;
    }
    let a = opacity.clamp(0.0, 1.0);
    Some([0, 1, 2].map(|i| js_round(source[i] * a + base[i] * (1.0 - a))))
}

fn flatten(tokens: &Tokens, name: &str, surface: &str) -> Option<[f64; 3]> {
    let value = tokens.get(name)?;
    if let Some(rest) = value.strip_prefix("var(") {
        let referenced = rest[..rest.find(')')?].trim();
        if referenced == name {
            return None;
        }
        return flatten(tokens, referenced, surface);
    }
    composite(value, surface)
}

/// `mix`: two opaque colours weighted in sRGB, as `color-mix(in srgb, ...)` paints them.
pub fn mix(top: [f64; 3], bottom: [f64; 3], alpha: f64) -> [f64; 3] {
    let a = if alpha.is_finite() { alpha.clamp(0.0, 1.0) } else { 1.0 };
    [0, 1, 2].map(|i| js_round(top[i] * a + bottom[i] * (1.0 - a)))
}

/// `surfaceOverlay`: a surface token painted at `alpha` over what the reader's image
/// shows behind it, the light and dark ends of the image.
#[derive(Clone, Debug, PartialEq)]
pub struct Overlay {
    pub token: &'static str,
    pub alpha: f64,
    pub backdrops: Vec<[f64; 3]>,
}

/// A ratio and the backdrop and painted colour it was measured over.
type Measured = (Option<f64>, Option<[f64; 3]>, Option<[f64; 3]>);

#[derive(Clone, Debug, PartialEq)]
pub struct Failure {
    pub label: &'static str,
    pub need: f64,
    pub fg: &'static str,
    pub bg: &'static str,
    pub ratio: Option<f64>,
    /// The end of the reader's image the worst ratio was measured over, and the
    /// colour the stack paints there.
    pub backdrop: Option<[f64; 3]>,
    pub painted: Option<[f64; 3]>,
}

/// `checkTokens` with no wallpaper layers.
pub fn check(tokens: &Tokens) -> Vec<Failure> {
    check_over(tokens, &[])
}

/// `checkTokens`: every pair under its minimum, or that cannot be measured. A pair
/// whose background has translucent layers over the reader's image is measured over
/// both ends of it, and the worse end is the verdict.
pub fn check_over(tokens: &Tokens, overlays: &[Overlay]) -> Vec<Failure> {
    let failure =
        |label, need, fg, bg, ratio, backdrop, painted| Failure { label, need, fg, bg, ratio, backdrop, painted };
    if flatten(tokens, "--main", "#ffffff").is_none() {
        return vec![failure("surface", 0.0, "--main", "--main", None, None, None)];
    }
    let main = tokens.get("--main").map_or("#ffffff", String::as_str);
    PAIRS
        .iter()
        .filter_map(|&(label, fg, need, bg)| {
            let background = flatten(tokens, bg, main);
            let foreground = flatten(tokens, fg, main);
            let stack: Vec<(Option<[f64; 3]>, &Overlay)> =
                overlays.iter().filter(|o| o.token == bg).map(|o| (flatten(tokens, o.token, "#ffffff"), o)).collect();
            let Some(backdrops) =
                stack.iter().find(|(_, o)| o.alpha < 1.0 && !o.backdrops.is_empty()).map(|(_, o)| &o.backdrops)
            else {
                let ratio = foreground.zip(background).map(|(f, b)| contrast(f, b));
                return ratio.is_none_or(|r| r < need).then(|| failure(label, need, fg, bg, ratio, None, None));
            };
            let mut worst: Option<Measured> = None;
            for &backdrop in backdrops {
                let painted = stack
                    .iter()
                    .rev()
                    .try_fold(backdrop, |colour, (base, layer)| Some(mix((*base)?, colour, layer.alpha)));
                let (Some(painted), Some(fg_rgb)) = (painted, foreground) else {
                    worst = Some((None, None, None));
                    break;
                };
                let ratio = contrast(fg_rgb, painted);
                if worst.as_ref().is_none_or(|(w, ..)| w.is_none_or(|w| ratio < w)) {
                    worst = Some((Some(ratio), Some(backdrop), Some(painted)));
                }
            }
            let (ratio, backdrop, painted) = worst.unwrap_or((None, None, None));
            ratio.is_none_or(|r| r < need).then(|| failure(label, need, fg, bg, ratio, backdrop, painted))
        })
        .collect()
}

/// `describeFailure`: the sentence listed for a failing pair, naming the end of the
/// reader's image it fails over (`describeBackdrop`).
pub fn describe(f: &Failure) -> String {
    let over = f.backdrop.map_or(String::new(), |b| {
        format!(" over the {} of your image", if luminance(b) >= 0.18 { "light" } else { "dark" })
    });
    match f.ratio {
        None => format!("{} on {} could not be measured", f.fg, f.bg),
        Some(r) => format!("{} on {}{over} is {:.2}:1, needs {}:1", f.fg, f.bg, r, f.need),
    }
}

/// A token as `#rrggbb` (`toHex`), or `fallback` when it is not a colour.
pub fn to_hex(value: &str, fallback: &str) -> String {
    parse_color(value)
        .map_or_else(|| fallback.to_string(), |c| format!("#{:02x}{:02x}{:02x}", c[0] as u8, c[1] as u8, c[2] as u8))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    #[test]
    fn palettes_are_judged_as_the_web_judges_them() {
        let cases: Value = serde_json::from_str(include_str!("contrast_cases.json")).expect("qa/contrast-cases.mjs");
        for (name, case) in cases["themes"].as_object().expect("themes") {
            let knobs: Tokens = serde_json::from_value(case["knobs"].clone()).expect("knobs");
            let resolved = resolve(&knobs, true);
            assert!(missing(&resolved).is_empty() && case["missing"].as_array().is_some_and(Vec::is_empty), "{name}");
            let got = check(&resolved);
            let want = case["failures"].as_array().expect("failures");
            assert_eq!(got.len(), want.len(), "{name}: {got:?}");
            for (g, w) in got.iter().zip(want) {
                assert_eq!(g.label, w["label"], "{name}");
                assert!(
                    (g.ratio.unwrap_or(-1.0) - w["ratio"].as_f64().unwrap_or(-1.0)).abs() < 1e-5,
                    "{name}: {g:?} {w}"
                );
                assert_eq!(describe(g), w["text"], "{name}");
            }
        }
        for (text, want) in cases["parsed"].as_object().expect("parsed") {
            let got = parse_color(text).map(|c| c.to_vec());
            let want: Option<Vec<f64>> = serde_json::from_value(want.clone()).expect("rgb");
            assert_eq!(got, want, "{text:?}");
        }
    }

    #[test]
    fn every_light_palette_kahku_offers_is_readable() {
        let built_in = [("light", &LIGHT[..]), ("paper", &PAPER[..])];
        for (id, set) in built_in {
            let tokens: Tokens = set.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
            let failures = check(&resolve(&tokens, false));
            assert!(failures.is_empty(), "{id}: {failures:?}");
        }
        // Each seeded light row as the last migration to write it left it, as on disk.
        let migrations = concat!(env!("CARGO_MANIFEST_DIR"), "/../gui/src-tauri/migrations");
        let mut files: Vec<_> =
            std::fs::read_dir(migrations).expect("migrations").map(|e| e.expect("entry").path()).collect();
        files.sort();
        let mut rows = BTreeMap::new();
        for path in files {
            let sql = std::fs::read_to_string(path).expect("sql");
            for line in sql.lines().filter(|l| l.trim_end().trim_end_matches([',', ';']).ends_with("'light')")) {
                let (id, rest) = line.trim().trim_start_matches("('").split_once('\'').expect("id");
                let json = &rest[rest.find("'{").expect("tokens") + 1..rest.rfind("}'").expect("tokens end") + 1];
                rows.insert(id.to_string(), json.to_string());
            }
        }
        let seen = rows.len();
        for (id, json) in rows {
            let saved: Tokens = serde_json::from_str(&json).expect("tokens parse");
            let failures = check(&resolve(&saved, false));
            assert!(failures.is_empty(), "{id}: {failures:?}");
        }
        assert!(seen >= 5, "the seeded light themes were found ({seen})");
    }
}
