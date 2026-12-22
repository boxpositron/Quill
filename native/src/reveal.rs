//! The library grid's entrance: ascii-reveal's `dither` preset at its `fast` timing,
//! as Library.jsx wraps the grid in `AsciiRevealSafe` keyed on the view, the density
//! and the trash, so the books decode in again when any of them changes or the
//! library comes back. Each text's characters start in a wave from the grid's top
//! left, pass through the shade ramp and then random shades, and land as the real
//! text; with reduced motion the grid fades in instead, as the package does.
//!
//! The web hides the real text and paints the glyphs on a canvas over each
//! character's box. Here the real text keeps its place with the characters that
//! have not landed painted transparent, so nothing moves, and the glyphs are a
//! second copy of the line laid over it.

use rune::{Color, El, Span, TextStyle, Transition, col, text};

use crate::app::App;

const RAMP: [char; 5] = [' ', '░', '▒', '▓', '█'];
const SCRAMBLE: [char; 4] = ['░', '▒', '▓', '█'];
const DIGITS: [char; 10] = ['0', '1', '2', '3', '4', '5', '6', '7', '8', '9'];
/// `dither.tick`: how long a scrambled character holds one glyph.
const TICK_MS: f64 = 85.0;
/// `fast.vel`, `fast.maxWave` and `fast.char`.
const VEL: f64 = 3.2;
const MAX_WAVE_MS: f64 = 220.0;
const CHAR_MS: (f64, f64) = (90.0, 110.0);
const MAX_SPREAD_MS: f64 = 200.0;
/// The shade blocks come from a wider fallback face than the text's letters; set at
/// this share of the text's size they take about a letter's width, so the glyph line
/// wraps where the text does, as the web's glyphs sit in each letter's own box.
const GLYPH_SCALE: f32 = 0.8;
/// The reduced-motion fade.
const FADE_MS: f64 = 220.0;
/// Seconds until the last character can have landed.
pub const LENGTH: f64 = (MAX_WAVE_MS + MAX_SPREAD_MS + CHAR_MS.0 + CHAR_MS.1) / 1000.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Cell {
    Hidden,
    Glyph(char),
    Shown,
}

fn rand(a: u64, b: u64, salt: u64) -> f64 {
    let mut z = a
        .wrapping_mul(0x9E37_79B9_7F4A_7C15)
        .wrapping_add(b.wrapping_mul(0xBF58_476D_1CE4_E5B9))
        .wrapping_add(salt.wrapping_mul(0x94D0_49BB_1331_11EB));
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^= z >> 31;
    (z >> 11) as f64 / (1u64 << 53) as f64
}

/// The package's test for a figure: digits scramble through digits, not shades.
fn is_figure(s: &str) -> bool {
    let s = s.trim();
    !s.is_empty() && s.chars().all(|c| c.is_ascii_digit() || c.is_whitespace() || ".,%:+-€$£¥".contains(c))
}

/// What each character of `s` shows `ms` after its text's turn in the wave came:
/// characters start across `min(200, 40 + 4n)` ms, mostly in reading order, and
/// each lands 90 to 200 ms after it starts.
pub fn cells(s: &str, ms: f64, seed: u64) -> Vec<Cell> {
    let n = s.chars().count();
    let spread = (40.0 + n as f64 * 4.0).min(MAX_SPREAD_MS);
    let figure = is_figure(s);
    s.chars()
        .enumerate()
        .map(|(i, c)| {
            if c.is_whitespace() {
                return Cell::Shown;
            }
            let i = i as u64;
            let start = i as f64 / n as f64 * spread * 0.72 + rand(i, seed, 1) * spread * 0.28;
            let end = start + CHAR_MS.0 + rand(i, seed, 2) * CHAR_MS.1;
            if ms < start {
                return Cell::Hidden;
            }
            if ms >= end {
                return Cell::Shown;
            }
            let g = (ms - start) / (end - start);
            let tick = ((ms + rand(i, seed, 3) * 1000.0) / TICK_MS).floor() as u64;
            if !figure && g < 0.7 {
                let mut k = 1 + (g / 0.7 * (RAMP.len() - 1) as f64).floor() as i64;
                if rand(i ^ seed, tick, 5) < 0.35 {
                    k += if rand(i ^ seed, tick, 6) < 0.5 { -1 } else { 1 };
                }
                Cell::Glyph(RAMP[k.clamp(1, RAMP.len() as i64 - 1) as usize])
            } else {
                let set: &[char] = if figure { &DIGITS } else { &SCRAMBLE };
                Cell::Glyph(set[(rand(i ^ seed, tick, 7) * set.len() as f64) as usize % set.len()])
            }
        })
        .collect()
}

/// Where the library's entrance is: milliseconds since it started, or `None` once
/// every character has landed.
#[derive(Clone, Copy, Debug)]
pub struct Wave {
    ms: Option<f64>,
    reduce: bool,
}

impl Wave {
    pub fn of(app: &App) -> Wave {
        let since = app.library.reveal_at.map_or(0.0, |at| app.now - at);
        let ms = (since < LENGTH).then_some(since.max(0.0) * 1000.0);
        Wave { ms, reduce: app.writing.reduce_motion }
    }

    /// The grid's opacity: whole, except for the reduced-motion fade (ease-out).
    pub fn opacity(self) -> f32 {
        match self.ms {
            Some(ms) if self.reduce => {
                let p = (ms / FADE_MS).clamp(0.0, 1.0);
                (1.0 - (1.0 - p).powi(3)) as f32
            }
            _ => 1.0,
        }
    }

    /// `content` in `font` and `color`, styled by `style`, decoding in as its turn comes: its
    /// centre is `at` points from the grid's top left, and the wave reaches it at
    /// 3.2 points a millisecond, after 220 ms at the latest.
    pub fn text(self, content: String, at: (f32, f32), font: TextStyle, color: Color, style: impl Fn(El) -> El) -> El {
        let style = |e: El| style(e.font(font));
        let line = col().min_w(0.0).clip_rounded(0.0);
        let Some(ms) = self.ms.filter(|_| !self.reduce) else {
            return line.child(style(text(content).color(color)));
        };
        let wave = ((at.0 as f64).hypot(at.1 as f64) / VEL).min(MAX_WAVE_MS);
        let seed = content.bytes().fold(at.0.to_bits() as u64 ^ ((at.1.to_bits() as u64) << 32), |h, b| {
            h.wrapping_mul(0x100_0000_01B3).wrapping_add(b as u64)
        });
        let cells = cells(&content, ms - wave, seed);
        if cells.iter().all(|c| *c == Cell::Shown) {
            return line.child(style(text(content).color(color)));
        }
        let clear = Color { a: 0.0, ..color };
        let mut base = Vec::new();
        let mut glyphs = String::with_capacity(content.len());
        let mut over = Vec::new();
        for ((at, ch), cell) in content.char_indices().zip(&cells) {
            let end = at + ch.len_utf8();
            if *cell != Cell::Shown {
                base.push(Span { color: Some(clear), ..Span::new(at, end) });
            }
            let from = glyphs.len();
            match cell {
                Cell::Glyph(g) => {
                    glyphs.push(*g);
                    over.push(Span {
                        color: Some(Color { a: color.a * 0.5, ..color }),
                        size: Some(font.size * GLYPH_SCALE),
                        ..Span::new(from, glyphs.len())
                    });
                }
                _ => {
                    glyphs.push(ch);
                    over.push(Span { color: Some(clear), ..Span::new(from, glyphs.len()) });
                }
            }
        }
        line.child(style(text(content).color(color).spans(base))).child(
            style(text(glyphs).color(clear).spans(over))
                .absolute(0.0, 0.0)
                .w_full()
                .transition(Transition::none())
                .a11y_hidden(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_starts_hidden_scrambles_through_shades_and_lands_whole() {
        let s = "Field Notes on Tidal Light";
        let seed = 7;
        assert!(
            cells(s, -1.0, seed)
                .iter()
                .zip(s.chars())
                .all(|(c, ch)| { if ch == ' ' { *c == Cell::Shown } else { *c == Cell::Hidden } })
        );
        assert!(cells(s, 1000.0 * LENGTH, seed).iter().all(|c| *c == Cell::Shown));
        let mut seen = Vec::new();
        for step in 0..60 {
            for c in cells(s, step as f64 * 8.0, seed) {
                if let Cell::Glyph(g) = c {
                    assert!(SCRAMBLE.contains(&g), "{g}");
                    seen.push(g);
                }
            }
        }
        assert!(seen.len() > 50, "mid-way the characters show shades");
        let early = cells(s, 60.0, seed);
        assert!(matches!(early[0], Cell::Glyph(_)), "the first character is decoding: {early:?}");
        assert_eq!(*early.last().unwrap(), Cell::Hidden, "while the last waits its turn");
        let last_start = 200.0f64.min(40.0 + 4.0 * s.chars().count() as f64);
        assert!(cells(s, last_start + CHAR_MS.0 + CHAR_MS.1, seed).iter().all(|c| *c == Cell::Shown));
    }

    #[test]
    fn figures_scramble_through_digits() {
        let glyphs: Vec<char> = (0..40)
            .flat_map(|step| cells("41,200", step as f64 * 6.0, 3))
            .filter_map(|c| if let Cell::Glyph(g) = c { Some(g) } else { None })
            .collect();
        assert!(!glyphs.is_empty() && glyphs.iter().all(char::is_ascii_digit), "{glyphs:?}");
    }
}
