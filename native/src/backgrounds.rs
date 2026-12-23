//! The reader's backgrounds: `BackgroundPicker.jsx`, `backgrounds.js`'s rules and
//! `styles.css`. The paper texture repeats behind the editor's page under a veil
//! of `--main` at `1 - wash`; the wallpaper covers the window behind the panels,
//! which turn translucent (`--surface*`) only while it can be seen.
//!
//! The bundled textures are the web's own SVG files. Four are plain shapes Rune
//! rasterizes; grain and fibres are `feTurbulence` filters, which Rune's SVG
//! renderer does not run, so they are generated here with the reference
//! turbulence from the SVG filter specification, as a browser generates them.

use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};

use crate::contrast::{self, Overlay};

use quill_core::settings::SettingsPatch;
use rune::{El, col, el, row, text};
use rune_kit::{Kit, Slider};

use crate::app::App;
use crate::ui::{self, Pressable};

/// `BUNDLED_TEXTURES` in store.js: id, name, hint.
pub fn bundled() -> [(&'static str, &'static str, &'static str); 6] {
    [
        ("grain", t!("backgrounds.paper_grain"), t!("backgrounds.fine_even")),
        ("linen", t!("backgrounds.linen"), t!("backgrounds.woven")),
        ("fibres", t!("backgrounds.fibres"), t!("backgrounds.long_flecks")),
        ("rules", t!("backgrounds.ruled"), t!("backgrounds.on_the_text_baseline")),
        ("grid", t!("backgrounds.grid"), t!("backgrounds.faint_squares")),
        ("dots", t!("backgrounds.dots"), t!("backgrounds.even_speckle")),
    ]
}

/// `DEFAULT_WASH`: how much of the texture shows through the page's veil, by mode. Dark
/// text on a light page loses contrast to a texture sooner, so light shows less.
const DEFAULT_WASH: (f64, f64) = (0.14, 0.05);

/// The 4 MB cap from `settings.rs::MAX_IMAGE_DATA_BYTES`, as a data-URL length.
const MAX_IMAGE_DATA_BYTES: usize = 4 * 1024 * 1024;

/// `PANEL_ALPHA_FLOOR`: below it a bright wallpaper turns a dark theme's panels pale.
pub const PANEL_ALPHA_FLOOR: i64 = 60;

/// `MAX_IMAGE_LABEL`: the largest file that still fits the stored cap once encoded.
fn max_image_label() -> &'static str {
    t!("backgrounds.up_to_3_mb")
}

/// `--wallpaper-dim-boost` while Settings is open.
const SETTINGS_DIM_BOOST: f32 = 0.18;

/// Drawn at twice their size, so they stay sharp on a 2x screen.
const SCALE: f64 = 2.0;

/// `resolveTextureWash`: the stored value, or the default when there is none.
pub fn resolve_wash(stored: Option<f64>, dark: bool) -> f64 {
    match stored {
        Some(v) if v.is_finite() => v.clamp(0.0, 0.6),
        _ if dark => DEFAULT_WASH.0,
        _ => DEFAULT_WASH.1,
    }
}

/// `isUsableImageData`: a `data:image/` URL no larger than the cap.
pub fn usable_image(value: &str) -> bool {
    let v = value.trim();
    v.starts_with("data:image/") && v.len() <= MAX_IMAGE_DATA_BYTES
}

/// `panelAlpha`: a stored opacity, never below the floor.
pub fn panel_alpha(value: i64) -> i64 {
    value.clamp(0, 100).max(PANEL_ALPHA_FLOOR)
}

/// Which picture a file is being chosen for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pick {
    Texture,
    Wallpaper,
}

#[derive(Default)]
pub struct Backgrounds {
    /// The bundled textures, drawn once in the background at launch.
    pub tiles: HashMap<&'static str, rune::Pixels>,
    /// The picture a chosen file is being read for.
    pub busy: Option<Pick>,
    /// Fine-tuning, the dim slider, is open.
    pub fine: bool,
    /// The light and dark ends of each picked image by its data URL's hash, or
    /// `None` for one that could not be sampled; and those still being sampled.
    pub sampled: HashMap<u64, Option<Vec<[f64; 3]>>>,
    pub sampling: HashSet<u64>,
    /// Why the last picked file could not be used, shown under the picker.
    pub error: String,
}

/// A texture's tile, in points: the SVG's own width and height. Ruled is
/// `width="100%" height="26"` stretched, so any width repeats it seamlessly.
fn tile_size(id: &str) -> [f32; 2] {
    match id {
        "grain" => [180.0, 180.0],
        "fibres" => [220.0, 220.0],
        "linen" => [8.0, 8.0],
        "grid" => [28.0, 28.0],
        "dots" => [22.0, 22.0],
        _ => [100.0, 26.0],
    }
}

fn svg(id: &str) -> &'static [u8] {
    match id {
        "linen" => include_bytes!("../../gui/public/textures/linen.svg"),
        "grid" => include_bytes!("../../gui/public/textures/grid.svg"),
        "dots" => include_bytes!("../../gui/public/textures/dots.svg"),
        _ => include_bytes!("../../gui/public/textures/rules.svg"),
    }
}

/// One bundled texture as straight-alpha sRGB pixels and their size.
fn draw(id: &str) -> Option<(u32, u32, Vec<u8>)> {
    let [w, h] = tile_size(id);
    match id {
        "grain" => Some(turbulence::texture(w as u32, &turbulence::GRAIN)),
        "fibres" => Some(turbulence::texture(w as u32, &turbulence::FIBRES)),
        _ => rune::image::svg_rgba(svg(id), (w.max(h) as f64 * SCALE) as u32).ok(),
    }
}

/// Draws the six bundled textures on a thread of their own, so opening a document
/// never waits behind them.
pub fn load_tiles(app: &App) {
    let Some(backend) = &app.backend else { return };
    backend.spawn("quill-textures", || {
        let drawn: Vec<_> = bundled().iter().filter_map(|(id, ..)| draw(id).map(|d| (*id, d))).collect();
        Box::new(move |app: &mut App| {
            for (id, (w, h, rgba)) in drawn {
                app.backgrounds.tiles.insert(id, rune::Pixels::from_rgba(w, h, rgba));
            }
        })
    })
}

/// The page's texture and its tile size, by `editorTextureValue`'s rule: a bundled
/// id wins over a picked image.
fn texture(app: &App) -> Option<(rune::Pixels, [f32; 2])> {
    let w = &app.writing;
    if let Some(&(id, ..)) = bundled().iter().find(|(id, ..)| *id == w.texture) {
        return app.backgrounds.tiles.get(id).map(|p| (p.clone(), tile_size(id)));
    }
    if !usable_image(&w.texture_data) {
        return None;
    }
    match app.images.get(w.texture_data.trim()) {
        crate::images::Picture::Shown(pixels, size) => {
            let [pw, ph] = size.unwrap_or([256, 256]);
            Some((pixels, [pw as f32, ph as f32]))
        }
        crate::images::Picture::Unavailable(_) => None,
    }
}

/// The page with its texture behind it: the tile on a wrapper, and the veil of
/// `--main` at `1 - wash` on the page itself, so the words sit on the veil.
pub fn behind_page(app: &App, page: El) -> El {
    textured(app, page, "page-texture", Some(720.0))
}

/// `page` over the paper texture under the key `key`, as wide as `max` at most: the tile on a
/// wrapper and the veil of `--main` at `1 - wash` on the page itself, so the words sit on
/// the veil. The page as it is when there is no texture.
pub fn textured(app: &App, page: El, key: &str, max: Option<f32>) -> El {
    let Some((pixels, tile)) = texture(app) else { return page };
    let veil = app.theme.main.alpha((1.0 - app.writing.wash(app.theme.dark)) as f32);
    let mut wrapper = col().key(key.to_string()).w_full().pixels_tile(&pixels, tile);
    if let Some(max) = max {
        wrapper = wrapper.max_w(max);
    }
    wrapper.child(page.fill(veil))
}

/// `SAMPLE_SIZE`: the side of the square an image is reduced to before it is measured.
const SAMPLE_SIZE: u32 = 48;

fn image_key(data: &str) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    data.trim().hash(&mut hasher);
    hasher.finish()
}

/// `extremeBackdrops`: an image's light and dark ends, the 92nd and 8th percentiles
/// of its opaque pixels by luminance (one colour when they are the same), or `None`
/// when nothing in it is opaque.
pub fn extreme_backdrops(rgba: &[u8]) -> Option<Vec<[f64; 3]>> {
    let mut opaque: Vec<[f64; 3]> = rgba
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|p| p[3] >= 128)
        .map(|p| [p[0] as f64, p[1] as f64, p[2] as f64])
        .collect();
    if opaque.is_empty() {
        return None;
    }
    let lum = |c: &[f64; 3]| contrast::contrast(*c, [0.0; 3]);
    opaque.sort_by(|a, b| lum(a).total_cmp(&lum(b)));
    let at = |fraction: f64| opaque[((fraction * (opaque.len() - 1) as f64).round() as usize).min(opaque.len() - 1)];
    let (light, dark) = (at(0.92), at(0.08));
    Some(if light == dark { vec![light] } else { vec![light, dark] })
}

/// `dimBackdrops`: the image's ends as the dim (a black layer at `scrim`) leaves them.
pub fn dim_backdrops(backdrops: &[[f64; 3]], scrim: f64) -> Vec<[f64; 3]> {
    let strength = scrim.clamp(0.0, 1.0);
    if strength == 0.0 {
        return backdrops.to_vec();
    }
    backdrops.iter().map(|&c| contrast::mix(c, [0.0; 3], 1.0 - strength)).collect()
}

/// `backgroundOverlays`: the translucent layers over the reader's images, nearest
/// first. A picked texture is the page's own backdrop under its veil; the wallpaper
/// shows, dimmed, through the three panels (the page's through the veil instead).
pub fn overlays(
    texture: Option<&[[f64; 3]]>,
    wallpaper: Option<&[[f64; 3]]>,
    alpha: f64,
    wash: f64,
    scrim: f64,
) -> Vec<Overlay> {
    let mut layers = Vec::new();
    let textured = texture.is_some_and(|t| !t.is_empty());
    if let Some(texture) = texture.filter(|t| !t.is_empty()) {
        layers.push(Overlay { token: "--main", alpha: 1.0 - wash, backdrops: texture.to_vec() });
    }
    let seen = wallpaper.map(|w| dim_backdrops(w, scrim)).unwrap_or_default();
    if !seen.is_empty() {
        for token in ["--main", "--sidebar", "--chat"] {
            if token == "--main" && textured {
                continue;
            }
            layers.push(Overlay { token, alpha, backdrops: seen.clone() });
        }
    }
    layers
}

/// `imageBackdrops`: a picture reduced to a 48px square cropped as `cover` paints it,
/// then its two ends; `None` for anything that cannot be decoded.
fn sample_image(data: &str) -> Option<Vec<[f64; 3]>> {
    let bytes = crate::images::data_url_bytes(data.trim())?;
    let rgba = if data.trim_start().starts_with("data:image/svg") {
        rune::image::svg_rgba_cover(&bytes, SAMPLE_SIZE).ok()?
    } else {
        rune::image::raster_rgba_cover(&bytes, SAMPLE_SIZE, rune::image::ImageLimits::new()).ok()?
    };
    extreme_backdrops(&rgba)
}

/// Samples the wallpaper and the picked texture, each once, on a thread of its own.
pub fn sample(app: &mut App) {
    let Some(backend) = &app.backend else { return };
    for data in [app.writing.wallpaper.clone(), app.writing.texture_data.clone()] {
        let key = image_key(&data);
        if !usable_image(&data) || app.backgrounds.sampled.contains_key(&key) || !app.backgrounds.sampling.insert(key) {
            continue;
        }
        backend.spawn("quill-sample", move || {
            let ends = sample_image(&data);
            Box::new(move |app: &mut App| {
                app.backgrounds.sampling.remove(&key);
                app.backgrounds.sampled.insert(key, ends);
            })
        });
    }
}

fn sampled(app: &App, data: &str) -> Option<Vec<[f64; 3]>> {
    usable_image(data).then(|| app.backgrounds.sampled.get(&image_key(data)).cloned().flatten()).flatten()
}

/// The Readability block: the theme measured over the reader's own images.
fn readability(app: &App, picked_texture: bool) -> El {
    let t = &app.theme;
    let w = &app.writing;
    let texture = if picked_texture { sampled(app, &w.texture_data) } else { None };
    let wallpaper = sampled(app, &w.wallpaper);
    let layers = overlays(
        texture.as_deref(),
        wallpaper.as_deref(),
        panel_alpha(w.surface_alpha) as f64 / 100.0,
        w.wash(app.theme.dark),
        w.scrim.clamp(0, 100) as f64 / 100.0,
    );
    let dark = app.theme.dark;
    let s = app.settings.settings.as_ref();
    let theme =
        if dark { s.map_or("night", |s| s.theme.as_str()) } else { s.map_or("light", |s| s.light_theme.as_str()) };
    let failures = contrast::check_over(&crate::theme_editor::theme_tokens(app, theme, dark), &layers);
    let mut block = col()
        .key("readability")
        .w_full()
        .gap(8.0)
        .child(text(t!("backgrounds.readability")).font(ui::LABEL).color(t.text1));
    if failures.is_empty() {
        return block.child(
            text(t!("backgrounds.every_colour_clears_451_over"))
                .key("readability-ok")
                .role("status")
                .font(ui::SMALL)
                .color(t.publish)
                .wrap(),
        );
    }
    let n = failures.len();
    block = block.child(
        text(tp!("backgrounds.unreadable", n))
            .key("readability-bad")
            .role("alert")
            .font(ui::SMALL)
            .color(t.danger)
            .wrap(),
    );
    for (i, failure) in failures.iter().take(4).enumerate() {
        let mut line = row().key(format!("readability-row-{i}")).gap(8.0).center_y().child(
            text(contrast::describe(failure)).key(format!("readability-{i}")).font(ui::SMALL).color(t.text2).wrap(),
        );
        if let Some([r, g, b]) = failure.painted {
            line = line.child(
                el().w(14.0)
                    .h(14.0)
                    .radius(3.0)
                    .border(1.0, t.border)
                    .fill(rune::Color::srgb_u8(r as u8, g as u8, b as u8))
                    .a11y_hidden(),
            );
        }
        block = block.child(line);
    }
    block.child(
        text(if picked_texture {
            t!("backgrounds.lower_the_texture_strength_until")
        } else {
            t!("backgrounds.raise_the_panel_opacity_or")
        })
        .font(ui::SMALL)
        .color(t.text2)
        .wrap(),
    )
}

/// The wallpaper as it can be seen: present and with the panels translucent
/// (`backgroundProperties` writes nothing for it at 100%, so it is not drawn).
fn wallpaper_shown(app: &App) -> Option<f32> {
    let w = &app.writing;
    let alpha = panel_alpha(w.surface_alpha);
    (usable_image(&w.wallpaper) && alpha < 100).then_some(alpha as f32 / 100.0)
}

/// A panel's colour as `--surface*` mixes it: toward transparent by the panel
/// opacity while a wallpaper shows, opaque otherwise.
pub fn surface(app: &App, colour: rune::Color) -> rune::Color {
    match wallpaper_shown(app) {
        Some(alpha) => colour.alpha(alpha),
        None => colour,
    }
}

/// The app over its wallpaper: the picture covering the window, the dim over it
/// (more of it while Settings is open), then the panels.
pub fn behind_app(app: &App, body: El) -> El {
    over_wallpaper(app, body, "wallpaper", if app.settings.open { SETTINGS_DIM_BOOST } else { 0.0 })
}

/// `body` over the wallpaper under the key `key`: the picture covering it, the reader's dim
/// plus `boost` over that, then the panels. The body as it is when no wallpaper shows.
pub fn over_wallpaper(app: &App, body: El, key: &str, boost: f32) -> El {
    if wallpaper_shown(app).is_none() {
        return body;
    }
    let crate::images::Picture::Shown(pixels, _) = app.images.get(app.writing.wallpaper.trim()) else { return body };
    let dim = app.writing.scrim.clamp(0, 100) as f32 / 100.0 + boost;
    let mut over = col().key(format!("{key}-dim")).w_full().h_full();
    if dim > 0.0 {
        over = over.fill(rune::Color::BLACK.alpha(dim.min(1.0)));
    }
    col()
        .key(key.to_string())
        .w_full()
        .h_full()
        .child(
            el().key(format!("{key}-picture"))
                .absolute(0.0, 0.0)
                .w_full()
                .h_full()
                .pixels_fit(&pixels, rune::SurfaceFit::Fill)
                .a11y_hidden(),
        )
        .child(over.child(body))
}

/// Choosing a wallpaper opens the panels to 82% when they have never been moved,
/// so the picture can actually be seen (`choose` in BackgroundPicker.jsx).
fn set_wallpaper(app: &mut App, data: String) {
    app.backgrounds.error.clear();
    let opened = (!data.is_empty() && app.writing.surface_alpha.clamp(0, 100) >= 100).then_some(82);
    if let Some(alpha) = opened {
        app.writing.surface_alpha = alpha;
    }
    app.writing.scrim = app.writing.scrim.clamp(0, 100);
    app.writing.wallpaper = data.clone();
    sample(app);
    crate::settings::patch(
        app,
        SettingsPatch {
            wallpaper: Some(data),
            scrim: Some(app.writing.scrim),
            surface_alpha: opened,
            ..Default::default()
        },
    );
}

fn set_surface_alpha(app: &mut App, value: f32, done: bool) {
    app.writing.surface_alpha = panel_alpha(value.round() as i64);
    if done {
        let alpha = app.writing.surface_alpha;
        crate::settings::patch(app, SettingsPatch { surface_alpha: Some(alpha), ..Default::default() });
    }
}

fn set_scrim(app: &mut App, value: f32, done: bool) {
    app.writing.scrim = (value.round() as i64).clamp(0, 80);
    if done {
        let scrim = app.writing.scrim;
        crate::settings::patch(app, SettingsPatch { scrim: Some(scrim), ..Default::default() });
    }
}

fn set_texture(app: &mut App, id: &str, data: String) {
    app.backgrounds.error.clear();
    app.writing.texture = id.to_string();
    app.writing.texture_data = data.clone();
    sample(app);
    crate::settings::patch(
        app,
        SettingsPatch { editor_texture: Some(id.to_string()), editor_texture_data: Some(data), ..Default::default() },
    );
}

/// `pickImageAsDataUrl`: the formats and titles the web's dialog offers.
fn choose(app: &mut App, pick: Pick, tx: &mut rune::Tx) {
    if app.backgrounds.busy.is_some() {
        return;
    }
    let title = match pick {
        Pick::Texture => t!("backgrounds.choose_a_paper_texture"),
        Pick::Wallpaper => t!("backgrounds.choose_a_wallpaper"),
    };
    let options = rune::FileDialogOptions { title: title.into(), ..Default::default() }
        .filter(t!("backgrounds.images"), &["png", "jpg", "jpeg", "webp", "gif", "svg"]);
    tx.open_file(options, move |app: &mut App, answer: rune::FileDialogResult, _| match answer {
        Ok(Some(path)) => use_file(app, pick, path),
        Ok(None) => {}
        Err(e) => app.backgrounds.error = t!("backgrounds.no_chooser", error = e),
    });
}

/// Reads a picked file through the shared `read_image_as_data_url`, which checks
/// its type and size as the Tauri command does, and makes it the texture or the
/// wallpaper.
pub fn use_file(app: &mut App, pick: Pick, path: std::path::PathBuf) {
    app.backgrounds.busy = Some(pick);
    app.backgrounds.error.clear();
    app.run(move |_| {
        let read = quill_core::images::read_image_as_data_url(&path).map_err(|e| e.to_string());
        Box::new(move |app: &mut App| {
            app.backgrounds.busy = None;
            match (read, pick) {
                (Ok(image), Pick::Texture) => set_texture(app, "", image.data_url),
                (Ok(image), Pick::Wallpaper) => set_wallpaper(app, image.data_url),
                (Err(e), _) => app.backgrounds.error = e,
            }
        })
    })
}

fn set_wash(app: &mut App, value: f32, done: bool) {
    let wash = (value.round() as f64 / 100.0).clamp(0.0, 0.4);
    app.writing.texture_wash = Some(wash);
    if done {
        crate::settings::patch(app, SettingsPatch { texture_wash: Some(Some(wash)), ..Default::default() });
    }
}

/// `TextureChip`: a radio with the texture drawn, its name and hint.
fn chip(
    app: &App,
    key: String,
    name: &str,
    hint: Option<&str>,
    preview: Option<(rune::Pixels, [f32; 2])>,
    on: bool,
    pick: impl Fn(&mut App, &mut rune::Tx) + 'static,
) -> El {
    let t = &app.theme;
    let mut swatch = el().w_full().h(44.0).radius(4.0).fill(t.main).border(1.0, t.border).a11y_hidden();
    if let Some((pixels, tile)) = &preview {
        swatch = swatch.pixels_tile(pixels, *tile);
    }
    let mut chip = col()
        .key(key)
        .role("radio")
        .label(name)
        .checked(on)
        .focusable(true)
        .w(112.0)
        .padding(8.0)
        .gap(5.0)
        .radius(6.0)
        .border(if on { 2.0 } else { 1.0 }, if on { t.accent } else { t.border })
        .hover(t.hover)
        .focus_ring(2.0, 1.0, t.focus)
        .press_scale(0.97)
        .pressable(pick)
        .child(swatch)
        .child(text(name).font(ui::LABEL).color(t.text1).a11y_hidden())
        .child(ui::check_badge(t, on).absolute(78.0, 14.0));
    if let Some(hint) = hint {
        chip = chip.child(text(hint).font(ui::SMALL).color(t.text3).wrap().a11y_hidden());
    }
    chip
}

/// The Background group: paper texture, wallpaper, and legibility once there is one.
pub fn picker(app: &App, k: &Kit) -> El {
    let mut group =
        col().key("background-picker").w_full().gap(24.0).child(texture_group(app, k)).child(wallpaper_group(app));
    if usable_image(&app.writing.wallpaper) {
        group = group.child(legibility(app, k));
    }
    let picked_texture = usable_image(&app.writing.texture_data) && app.writing.texture.is_empty();
    if usable_image(&app.writing.wallpaper) || picked_texture {
        group = group.child(readability(app, picked_texture));
    }
    if !app.backgrounds.error.is_empty() {
        group = group.child(
            text(app.backgrounds.error.clone())
                .key("background-error")
                .role("alert")
                .font(ui::SMALL)
                .color(app.theme.danger)
                .wrap(),
        );
    }
    group
}

fn wallpaper_group(app: &App) -> El {
    let t = &app.theme;
    let has = usable_image(&app.writing.wallpaper);
    let busy = app.backgrounds.busy == Some(Pick::Wallpaper);
    let preview = if has {
        match app.images.get(app.writing.wallpaper.trim()) {
            crate::images::Picture::Shown(pixels, size) => {
                let [w, h] = size.unwrap_or([96, 44]);
                Some((pixels, [96.0, 96.0 * h as f32 / w.max(1) as f32]))
            }
            crate::images::Picture::Unavailable(_) => None,
        }
    } else {
        None
    };
    let name = if busy {
        t!("backgrounds.reading")
    } else if has {
        t!("backgrounds.change")
    } else {
        t!("backgrounds.choose")
    };
    let mut chips = row()
        .key("wallpaper-row")
        .role("radiogroup")
        .label(t!("backgrounds.wallpaper"))
        .gap(8.0)
        .center_y()
        .child(chip(app, "wallpaper-none".into(), t!("backgrounds.none"), None, None, !has, |app, _| {
            set_wallpaper(app, String::new())
        }))
        .child(chip(app, "wallpaper-custom".into(), name, None, preview, has, |app, tx| {
            choose(app, Pick::Wallpaper, tx)
        }));
    if has {
        chips = chips.child(ui::button(t, "wallpaper-remove", t!("backgrounds.remove"), |app, _| {
            set_wallpaper(app, String::new())
        }));
    }
    col()
        .key("wallpaper-group")
        .w_full()
        .gap(10.0)
        .child(text(t!("backgrounds.wallpaper")).font(ui::LABEL).color(t.text1))
        .child(text(t!("backgrounds.wallpaper.note", limit = max_image_label())).font(ui::SMALL).color(t.text2).wrap())
        .child(chips)
}

/// A labelled slider row, as the web's `.slider-row`: name, note, control, value.
fn slider_row(app: &App, key: &str, name: &str, note: &str, value: i64, slider: El) -> El {
    let t = &app.theme;
    row()
        .key(format!("{key}-row"))
        .w_full()
        .gap(16.0)
        .center_y()
        .child(
            col()
                .grow(1.0)
                .gap(2.0)
                .child(text(name.to_string()).font(ui::LABEL).color(t.text1))
                .child(text(note.to_string()).font(ui::SMALL).color(t.text3)),
        )
        .child(slider)
        .child(text(format!("{value}%")).font(ui::LABEL).color(t.text2).a11y_hidden())
}

fn legibility(app: &App, k: &Kit) -> El {
    let t = &app.theme;
    let alpha = panel_alpha(app.writing.surface_alpha);
    let scrim = app.writing.scrim.clamp(0, 100);
    let mut group = col()
        .key("legibility")
        .w_full()
        .gap(10.0)
        .child(text(t!("backgrounds.legibility")).font(ui::LABEL).color(t.text1))
        .child(slider_row(
            app,
            "surface-alpha",
            t!("backgrounds.panel_opacity"),
            t!("backgrounds.how_solid_the_panels_stay"),
            alpha,
            Slider::new("surface-alpha", alpha as f32)
                .range(PANEL_ALPHA_FLOOR as f32..=100.0)
                .step(1.0)
                .label(t!("backgrounds.panel_opacity"))
                .value_text(format!("{alpha}%"))
                .on_change(|app: &mut App, value, done| set_surface_alpha(app, value, done))
                .build(k),
        ))
        .child(
            ui::button(
                t,
                "fine-tuning",
                &format!(
                    "{} {}",
                    t!("backgrounds.finetuning"),
                    if app.backgrounds.fine {
                        "▾"
                    } else if crate::i18n::rtl() {
                        "◂"
                    } else {
                        "▸"
                    }
                ),
                |app, _| app.backgrounds.fine = !app.backgrounds.fine,
            )
            .expanded(app.backgrounds.fine),
        );
    if app.backgrounds.fine {
        group = group
            .child(slider_row(
                app,
                "wallpaper-scrim",
                t!("backgrounds.dim"),
                t!("backgrounds.darkens_the_image_itself_not"),
                scrim,
                Slider::new("wallpaper-scrim", scrim as f32)
                    .range(0.0..=80.0)
                    .step(1.0)
                    .label(t!("backgrounds.dim"))
                    .value_text(format!("{scrim}%"))
                    .on_change(|app: &mut App, value, done| set_scrim(app, value, done))
                    .build(k),
            ))
            .child(text(t!("backgrounds.opacity.floor", n = PANEL_ALPHA_FLOOR)).font(ui::SMALL).color(t.text2).wrap());
    }
    group
}

/// The Background group's Paper texture fieldset.
fn texture_group(app: &App, k: &Kit) -> El {
    let t = &app.theme;
    let w = &app.writing;
    let picked_data = usable_image(&w.texture_data);
    let is_bundled = bundled().iter().any(|(id, ..)| *id == w.texture);
    let picked = picked_data && w.texture.is_empty();
    let busy = app.backgrounds.busy == Some(Pick::Texture);

    let mut chips = row()
        .key("texture-row")
        .role("radiogroup")
        .label(t!("backgrounds.paper_texture"))
        .gap(8.0)
        .flex_wrap()
        .w_full();
    chips = chips.child(chip(
        app,
        "texture-none".into(),
        t!("backgrounds.none"),
        None,
        None,
        !is_bundled && !picked,
        |app, _| set_texture(app, "", String::new()),
    ));
    for (id, name, hint) in bundled() {
        let preview = app.backgrounds.tiles.get(id).map(|p| (p.clone(), tile_size(id)));
        chips = chips.child(chip(
            app,
            format!("texture-{id}"),
            name,
            Some(hint),
            preview,
            w.texture == id,
            move |app, _| set_texture(app, id, String::new()),
        ));
    }
    let custom_name = if busy {
        t!("backgrounds.reading")
    } else if picked_data {
        t!("backgrounds.your_image")
    } else {
        t!("backgrounds.choose")
    };
    let custom_preview = if picked { texture(app) } else { None };
    chips = chips.child(chip(app, "texture-custom".into(), custom_name, None, custom_preview, picked, |app, tx| {
        choose(app, Pick::Texture, tx)
    }));

    let mut group = col()
        .key("paper-texture")
        .w_full()
        .gap(10.0)
        .child(text(t!("backgrounds.paper_texture")).font(ui::LABEL).color(t.text1))
        .child(text(t!("backgrounds.behind_the_words_in_the")).font(ui::SMALL).color(t.text2).wrap())
        .child(chips);
    if picked {
        let pct = (w.wash(app.theme.dark) * 100.0).round() as f32;
        group = group
            .child(
                row()
                    .key("texture-wash-row")
                    .w_full()
                    .gap(16.0)
                    .center_y()
                    .child(
                        col()
                            .grow(1.0)
                            .gap(2.0)
                            .child(text(t!("backgrounds.texture_strength")).font(ui::LABEL).color(t.text1))
                            .child(text(t!("backgrounds.how_much_of_your_image")).font(ui::SMALL).color(t.text3)),
                    )
                    .child(
                        Slider::new("texture-wash", pct)
                            .range(0.0..=40.0)
                            .step(1.0)
                            .label(t!("backgrounds.texture_strength"))
                            .value_text(format!("{pct:.0}%"))
                            .on_change(|app: &mut App, value, done| set_wash(app, value, done))
                            .build(k),
                    )
                    .child(text(format!("{pct:.0}%")).font(ui::LABEL).color(t.text2).a11y_hidden()),
            )
            .child(
                text(if t.dark {
                    t!("backgrounds.nights_text_is_light_and")
                } else {
                    t!("backgrounds.light_text_is_dark")
                })
                .font(ui::SMALL)
                .color(t.text2)
                .wrap(),
            );
    }
    if picked_data {
        group = group.child(
            row()
                .key("texture-picked")
                .gap(10.0)
                .center_y()
                .child(text(t!("backgrounds.your_own_image")).font(ui::LABEL).color(t.text1))
                .child(ui::button(t, "texture-remove", t!("backgrounds.remove"), |app, _| {
                    set_texture(app, "", String::new())
                })),
        );
    }
    group
}

/// `feTurbulence type="fractalNoise"` as the SVG filter specification's reference
/// code computes it, then `feColorMatrix type="saturate" values="0"` and the
/// rect's opacity. Filters run in linearRGB (`color-interpolation-filters`'
/// initial value), so the grey is converted to sRGB at the end.
mod turbulence {
    const BSIZE: usize = 0x100;
    const BM: i64 = 0xff;
    const PERLIN_N: f64 = 4096.0;
    const RAND_M: i64 = 2147483647;
    const RAND_A: i64 = 16807;
    const RAND_Q: i64 = 127773;
    const RAND_R: i64 = 2836;

    pub struct Spec {
        pub base_frequency: [f64; 2],
        pub octaves: u32,
        pub seed: i64,
        pub stitch: bool,
        pub opacity: f64,
    }

    /// grain.svg: `baseFrequency="0.82" numOctaves="4" seed="7" stitchTiles="stitch"`, opacity 0.055.
    pub const GRAIN: Spec = Spec { base_frequency: [0.82, 0.82], octaves: 4, seed: 7, stitch: true, opacity: 0.055 };
    /// fibres.svg: `baseFrequency="0.008 0.42" numOctaves="3" seed="19"`, opacity 0.06.
    pub const FIBRES: Spec = Spec { base_frequency: [0.008, 0.42], octaves: 3, seed: 19, stitch: false, opacity: 0.06 };

    struct Stitch {
        width: i64,
        height: i64,
        wrap_x: i64,
        wrap_y: i64,
    }

    struct Lattice {
        selector: [usize; BSIZE + BSIZE + 2],
        gradient: Vec<[[f64; 2]; BSIZE + BSIZE + 2]>,
    }

    fn setup_seed(mut seed: i64) -> i64 {
        if seed <= 0 {
            seed = -(seed % (RAND_M - 1)) + 1;
        }
        seed.min(RAND_M - 1)
    }

    fn random(seed: i64) -> i64 {
        let r = RAND_A * (seed % RAND_Q) - RAND_R * (seed / RAND_Q);
        if r <= 0 { r + RAND_M } else { r }
    }

    impl Lattice {
        fn new(seed: i64) -> Lattice {
            let mut seed = setup_seed(seed);
            let mut selector = [0usize; BSIZE + BSIZE + 2];
            let mut gradient = vec![[[0.0f64; 2]; BSIZE + BSIZE + 2]; 4];
            for channel in gradient.iter_mut() {
                for (i, g) in channel.iter_mut().take(BSIZE).enumerate() {
                    selector[i] = i;
                    for v in g.iter_mut() {
                        seed = random(seed);
                        *v = ((seed % (BSIZE as i64 * 2)) - BSIZE as i64) as f64 / BSIZE as f64;
                    }
                    let s = (g[0] * g[0] + g[1] * g[1]).sqrt();
                    *g = [g[0] / s, g[1] / s];
                }
            }
            for i in (1..BSIZE).rev() {
                let k = selector[i];
                seed = random(seed);
                let j = (seed % BSIZE as i64) as usize;
                selector[i] = selector[j];
                selector[j] = k;
            }
            for i in 0..BSIZE + 2 {
                selector[BSIZE + i] = selector[i];
                for channel in gradient.iter_mut() {
                    channel[BSIZE + i] = channel[i];
                }
            }
            Lattice { selector, gradient }
        }

        fn noise2(&self, channel: usize, vec: [f64; 2], stitch: Option<&Stitch>) -> f64 {
            let corner = |v: f64| {
                let t = v + PERLIN_N;
                let b0 = t as i64;
                let r0 = t - b0 as f64;
                (b0, b0 + 1, r0, r0 - 1.0)
            };
            let (mut bx0, mut bx1, rx0, rx1) = corner(vec[0]);
            let (mut by0, mut by1, ry0, ry1) = corner(vec[1]);
            if let Some(s) = stitch {
                if bx0 >= s.wrap_x {
                    bx0 -= s.width;
                }
                if bx1 >= s.wrap_x {
                    bx1 -= s.width;
                }
                if by0 >= s.wrap_y {
                    by0 -= s.height;
                }
                if by1 >= s.wrap_y {
                    by1 -= s.height;
                }
            }
            let (bx0, bx1, by0, by1) =
                ((bx0 & BM) as usize, (bx1 & BM) as usize, (by0 & BM) as usize, (by1 & BM) as usize);
            let i = self.selector[bx0];
            let j = self.selector[bx1];
            let b00 = self.selector[i + by0];
            let b10 = self.selector[j + by0];
            let b01 = self.selector[i + by1];
            let b11 = self.selector[j + by1];
            let s_curve = |t: f64| t * t * (3.0 - 2.0 * t);
            let lerp = |t: f64, a: f64, b: f64| a + t * (b - a);
            let (sx, sy) = (s_curve(rx0), s_curve(ry0));
            let g = &self.gradient[channel];
            let dot = |q: [f64; 2], x: f64, y: f64| x * q[0] + y * q[1];
            let a = lerp(sx, dot(g[b00], rx0, ry0), dot(g[b10], rx1, ry0));
            let b = lerp(sx, dot(g[b01], rx0, ry1), dot(g[b11], rx1, ry1));
            lerp(sy, a, b)
        }

        /// `turbulence()` with `bFractalSum` set, for a filter region at the origin.
        fn fractal(&self, channel: usize, point: [f64; 2], spec: &Spec, tile: f64) -> f64 {
            let [mut fx, mut fy] = spec.base_frequency;
            let mut stitch = None;
            if spec.stitch {
                let adjust = |f: f64| {
                    if f == 0.0 {
                        return f;
                    }
                    let lo = (tile * f).floor() / tile;
                    let hi = (tile * f).ceil() / tile;
                    if f / lo < hi / f { lo } else { hi }
                };
                fx = adjust(fx);
                fy = adjust(fy);
                let width = (tile * fx + 0.5) as i64;
                let height = (tile * fy + 0.5) as i64;
                stitch = Some(Stitch {
                    width,
                    height,
                    wrap_x: (PERLIN_N + width as f64) as i64,
                    wrap_y: (PERLIN_N + height as f64) as i64,
                });
            }
            let mut sum = 0.0;
            let mut vec = [point[0] * fx, point[1] * fy];
            let mut ratio = 1.0;
            for _ in 0..spec.octaves {
                sum += self.noise2(channel, vec, stitch.as_ref()) / ratio;
                vec = [vec[0] * 2.0, vec[1] * 2.0];
                ratio *= 2.0;
                if let Some(s) = stitch.as_mut() {
                    s.width += s.width;
                    s.wrap_x = 2 * s.wrap_x - PERLIN_N as i64;
                    s.height += s.height;
                    s.wrap_y = 2 * s.wrap_y - PERLIN_N as i64;
                }
            }
            sum
        }
    }

    fn to_srgb(linear: f64) -> f64 {
        if linear <= 0.003_130_8 { linear * 12.92 } else { 1.055 * linear.powf(1.0 / 2.4) - 0.055 }
    }

    /// A square tile `side` points wide, drawn at `super::SCALE`, as straight-alpha sRGB.
    pub fn texture(side: u32, spec: &Spec) -> (u32, u32, Vec<u8>) {
        let lattice = Lattice::new(spec.seed);
        let px = (side as f64 * super::SCALE) as u32;
        let mut rgba = Vec::with_capacity((px * px * 4) as usize);
        for y in 0..px {
            for x in 0..px {
                let point = [x as f64 / super::SCALE, y as f64 / super::SCALE];
                let channel = |c: usize| {
                    ((lattice.fractal(c, point, spec, side as f64) * 255.0 + 255.0) / 2.0).clamp(0.0, 255.0) / 255.0
                };
                let (r, g, b, a) = (channel(0), channel(1), channel(2), channel(3));
                let grey = (to_srgb(0.213 * r + 0.715 * g + 0.072 * b) * 255.0).round() as u8;
                rgba.extend_from_slice(&[grey, grey, grey, (a * spec.opacity * 255.0).round() as u8]);
            }
        }
        (px, px, rgba)
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn the_reference_generator_is_seeded_and_tiles_when_stitched() {
            assert_eq!(random(setup_seed(7)), 117_649, "16807 * 7, the spec's Park-Miller step");
            assert_eq!(setup_seed(0), 1);
            let (w, h, grain) = texture(180, &GRAIN);
            assert_eq!((w, h), (360, 360));
            let alpha: Vec<u8> = grain.chunks(4).map(|p| p[3]).collect();
            let distinct: std::collections::BTreeSet<u8> = alpha.iter().copied().collect();
            assert!(distinct.len() > 4, "grain varies, unlike the flat tint an unrun filter leaves: {distinct:?}");
            assert!(alpha.iter().all(|&a| a <= 15), "at most the rect's 0.055 opacity");
            let lattice = Lattice::new(GRAIN.seed);
            for c in 0..4 {
                for y in [0.0, 37.5, 90.0] {
                    let left = lattice.fractal(c, [0.0, y], &GRAIN, 180.0);
                    let right = lattice.fractal(c, [180.0, y], &GRAIN, 180.0);
                    assert!((left - right).abs() < 1e-9, "stitched tiles meet without a seam");
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn rgb(v: &Value) -> [f64; 3] {
        contrast::parse_color(v.as_str().expect("colour")).expect("parsed")
    }

    fn colours(v: &Value) -> Option<Vec<[f64; 3]>> {
        v.as_array().map(|a| a.iter().map(rgb).collect())
    }

    #[test]
    fn a_readers_image_is_measured_as_the_web_measures_it() {
        let cases: Value = serde_json::from_str(include_str!("contrast_cases.json")).expect("qa/contrast-cases.mjs");
        for (name, case) in cases["sampled"].as_object().expect("sampled") {
            let pixels: Vec<u8> = serde_json::from_value(case["pixels"].clone()).expect("pixels");
            assert_eq!(extreme_backdrops(&pixels), colours(&case["backdrops"]), "{name}");
        }
        assert_eq!(
            dim_backdrops(&[[255.0; 3], [43.0, 88.0, 118.0]], 0.5),
            colours(&cases["dimmed"]["half"]).expect("half")
        );
        for (name, case) in cases["overlays"].as_object().expect("overlays") {
            let s = &case["settings"];
            let knobs: contrast::Tokens =
                serde_json::from_value(cases["themes"][case["theme"].as_str().expect("theme")]["knobs"].clone())
                    .expect("knobs");
            let picked = s["editorTextureData"].as_str().is_some_and(usable_image)
                && !bundled().iter().any(|(id, ..)| Some(*id) == s["editorTexture"].as_str());
            let texture = colours(&case["texture"]).filter(|_| picked);
            let layers = overlays(
                texture.as_deref(),
                colours(&case["wall"]).as_deref(),
                panel_alpha(s["surfaceAlpha"].as_i64().unwrap_or(100)) as f64 / 100.0,
                resolve_wash(s["textureWash"].as_f64(), true),
                s["scrim"].as_i64().unwrap_or(0).clamp(0, 100) as f64 / 100.0,
            );
            let got = contrast::check_over(&contrast::resolve(&knobs, true), &layers);
            let want = case["failures"].as_array().expect("failures");
            assert_eq!(got.len(), want.len(), "{name}: {:?}", got.iter().map(contrast::describe).collect::<Vec<_>>());
            for (g, w) in got.iter().zip(want) {
                assert_eq!(contrast::describe(g), w["text"], "{name}");
                assert!((g.ratio.unwrap_or(-1.0) - w["ratio"].as_f64().unwrap_or(-1.0)).abs() < 1e-5, "{name}");
                assert_eq!(
                    g.painted,
                    w["painted"].as_str().map(|p| contrast::parse_color(p).expect("painted")),
                    "{name}"
                );
            }
        }
    }
}
