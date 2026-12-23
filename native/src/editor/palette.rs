//! Word's colour palettes for the font colour and highlight pickers: the Office theme's
//! ten colours with their lighter and darker variants, the ten standard colours, the
//! fifteen highlight colours, and the short list of colours used last.

/// Word's Office theme colours, in the order of the picker's top row.
const THEME: [(&str, &str); 10] = [
    ("#ffffff", "White, Background 1"),
    ("#000000", "Black, Text 1"),
    ("#e7e6e6", "Tan, Background 2"),
    ("#44546a", "Blue-Gray, Text 2"),
    ("#4472c4", "Blue, Accent 1"),
    ("#ed7d31", "Orange, Accent 2"),
    ("#a5a5a5", "Gray, Accent 3"),
    ("#ffc000", "Gold, Accent 4"),
    ("#5b9bd5", "Blue, Accent 5"),
    ("#70ad47", "Green, Accent 6"),
];

/// Word's standard colours.
pub const STANDARD: [(&str, &str); 10] = [
    ("#c00000", "Dark Red"),
    ("#ff0000", "Red"),
    ("#ffc000", "Orange"),
    ("#ffff00", "Yellow"),
    ("#92d050", "Light Green"),
    ("#00b050", "Green"),
    ("#00b0f0", "Light Blue"),
    ("#0070c0", "Blue"),
    ("#002060", "Dark Blue"),
    ("#7030a0", "Purple"),
];

/// Word's highlight colours.
pub const HIGHLIGHT: [(&str, &str); 15] = [
    ("#ffff00", "Yellow"),
    ("#00ff00", "Bright Green"),
    ("#00ffff", "Turquoise"),
    ("#ff00ff", "Pink"),
    ("#0000ff", "Blue"),
    ("#ff0000", "Red"),
    ("#000080", "Dark Blue"),
    ("#008080", "Teal"),
    ("#008000", "Green"),
    ("#800080", "Violet"),
    ("#800000", "Dark Red"),
    ("#808000", "Dark Yellow"),
    ("#808080", "Gray-50%"),
    ("#c0c0c0", "Gray-25%"),
    ("#000000", "Black"),
];

/// Where Word starts: red text, yellow highlight.
pub const DEFAULT_TEXT: &str = "#ff0000";
pub const DEFAULT_HIGHLIGHT: &str = "#ffff00";

/// How many colours the "recent" row keeps.
pub const RECENT: usize = 10;

/// One swatch: its `#rrggbb` and the name Word shows for it.
pub type Swatch = (String, String);

/// The theme grid, a row of the ten theme colours then five rows of their variants:
/// lighter 80%, 60% and 40% and darker 25% and 50% for the colours, and the steps Word
/// gives white (darker) and black (lighter) in the same rows.
pub fn theme_grid() -> Vec<Vec<Swatch>> {
    let mut rows = vec![THEME.iter().map(|(hex, name)| (hex.to_string(), name.to_string())).collect::<Vec<_>>()];
    for row in 0..5 {
        rows.push(
            THEME
                .iter()
                .map(|(hex, name)| {
                    let (shade, label) = match *hex {
                        "#ffffff" => {
                            let p = [0.05, 0.15, 0.25, 0.35, 0.5][row];
                            (darker(hex, p), format!("Darker {}%", pct(p)))
                        }
                        "#000000" => {
                            let p = [0.5, 0.35, 0.25, 0.15, 0.05][row];
                            (lighter(hex, p), format!("Lighter {}%", pct(p)))
                        }
                        _ if row < 3 => {
                            let p = [0.8, 0.6, 0.4][row];
                            (lighter(hex, p), format!("Lighter {}%", pct(p)))
                        }
                        _ => {
                            let p = [0.25, 0.5][row - 3];
                            (darker(hex, p), format!("Darker {}%", pct(p)))
                        }
                    };
                    (shade, format!("{name}, {label}"))
                })
                .collect(),
        );
    }
    rows
}

fn pct(p: f32) -> u32 {
    (p * 100.0).round() as u32
}

/// `#rrggbb` from text a person typed: with or without the `#`, three or six digits, any
/// case. `None` for anything else.
pub fn parse_hex(text: &str) -> Option<String> {
    let hex = text.trim().trim_start_matches('#');
    (matches!(hex.len(), 3 | 6) && hex.chars().all(|c| c.is_ascii_hexdigit()))
        .then(|| format!("#{}", hex.to_lowercase()))
}

fn rgb(hex: &str) -> Option<[f32; 3]> {
    let hex = parse_hex(hex)?;
    let digits = &hex[1..];
    let channel = |at: usize| -> Option<f32> {
        let pair = if digits.len() == 3 {
            let c = digits.get(at..at + 1)?;
            format!("{c}{c}")
        } else {
            digits.get(at * 2..at * 2 + 2)?.to_string()
        };
        u8::from_str_radix(&pair, 16).ok().map(|v| f32::from(v) / 255.0)
    };
    Some([channel(0)?, channel(1)?, channel(2)?])
}

/// Channels round halves down, which is how Word gets its grays (`#7f7f7f`, not `#808080`).
fn to_hex([r, g, b]: [f32; 3]) -> String {
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0 - 0.001).round().max(0.0) as u8;
    format!("#{:02x}{:02x}{:02x}", byte(r), byte(g), byte(b))
}

fn to_hsl([r, g, b]: [f32; 3]) -> [f32; 3] {
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let l = (max + min) / 2.0;
    let d = max - min;
    if d == 0.0 {
        return [0.0, 0.0, l];
    }
    let s = d / (1.0 - (2.0 * l - 1.0).abs());
    let h = if max == r {
        ((g - b) / d).rem_euclid(6.0)
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    [h * 60.0, s, l]
}

fn from_hsl([h, s, l]: [f32; 3]) -> [f32; 3] {
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let x = c * (1.0 - ((h / 60.0).rem_euclid(2.0) - 1.0).abs());
    let m = l - c / 2.0;
    let (r, g, b) = match (h / 60.0).floor() as i32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    [r + m, g + m, b + m]
}

/// Word's "Lighter p%": the colour's luminance moved `p` of the way to white.
fn lighter(hex: &str, p: f32) -> String {
    rgb(hex).map_or_else(
        || hex.to_string(),
        |c| {
            let [h, s, l] = to_hsl(c);
            to_hex(from_hsl([h, s, l * (1.0 - p) + p]))
        },
    )
}

/// Word's "Darker p%": the colour's luminance cut by `p`.
fn darker(hex: &str, p: f32) -> String {
    rgb(hex).map_or_else(
        || hex.to_string(),
        |c| {
            let [h, s, l] = to_hsl(c);
            to_hex(from_hsl([h, s, l * (1.0 - p)]))
        },
    )
}

/// Whether text on `hex` should be light: the colour is dark enough that the page's dark
/// ink would not read on it (WCAG relative luminance under 0.4).
pub fn wants_light_ink(hex: &str) -> bool {
    let Some(c) = rgb(hex) else { return false };
    let lin = |v: f32| if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
    0.2126 * lin(c[0]) + 0.7152 * lin(c[1]) + 0.0722 * lin(c[2]) < 0.4
}

/// `colour` moved to the front of the recent list, once, at most `RECENT` long.
pub fn remember(recent: &mut Vec<String>, colour: &str) {
    recent.retain(|c| c != colour);
    recent.insert(0, colour.to_string());
    recent.truncate(RECENT);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_grid_has_word_s_shape_and_values() {
        let grid = theme_grid();
        assert_eq!((grid.len(), grid[0].len()), (6, 10));
        assert!(grid.iter().flatten().all(|(hex, _)| parse_hex(hex).as_deref() == Some(hex.as_str())));
        assert_eq!(grid[1][1].0, "#7f7f7f", "black, lighter 50%");
        assert_eq!(grid[5][1].0, "#0d0d0d", "black, lighter 5%");
        assert_eq!(grid[1][0].0, "#f2f2f2", "white, darker 5%");
        assert_eq!(grid[5][0].0, "#7f7f7f", "white, darker 50%");
        assert_eq!(grid[1][4].0, "#dae3f3", "accent 1, lighter 80%");
        assert_eq!(grid[1][4].1, "Blue, Accent 1, Lighter 80%");
        assert_eq!(grid[4][4].1, "Blue, Accent 1, Darker 25%");
    }

    #[test]
    fn hex_is_read_as_typed_and_written_whole() {
        assert_eq!(parse_hex("#B3261E").as_deref(), Some("#b3261e"));
        assert_eq!(parse_hex(" b3261e ").as_deref(), Some("#b3261e"));
        assert_eq!(parse_hex("#abc").as_deref(), Some("#abc"));
        assert_eq!(parse_hex("red"), None);
        assert_eq!(parse_hex("#12345"), None);
    }

    #[test]
    fn dark_highlights_get_light_ink() {
        assert!(wants_light_ink("#000080"));
        assert!(wants_light_ink("#800000"));
        assert!(!wants_light_ink("#ffff00"));
        assert!(!wants_light_ink("#c0c0c0"));
    }

    #[test]
    fn recent_colours_lead_with_the_last_without_repeats() {
        let mut recent = Vec::new();
        for c in ["#111111", "#222222", "#111111"] {
            remember(&mut recent, c);
        }
        assert_eq!(recent, ["#111111", "#222222"]);
        for i in 0..20 {
            remember(&mut recent, &format!("#0000{i:02}"));
        }
        assert_eq!(recent.len(), RECENT);
    }
}
