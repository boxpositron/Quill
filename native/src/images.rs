//! Pictures in a document. The web keeps an inserted picture inside the document
//! as a data URL in the image node's `src` (Editor.jsx `insertImage`), so it
//! draws without a network. Native decodes those through Rune's image cache, off
//! the UI thread; a picture linked by URL is not fetched, and says so.

use std::cell::RefCell;
use std::collections::HashMap;

use base64::Engine;

#[derive(Default)]
pub struct Images {
    cache: Option<rune::ImageCache>,
    /// Decoded pictures by `src`, held so a picture stays decoded while it is shown.
    loaded: RefCell<HashMap<String, rune::Image>>,
    /// Typeset formulas by LaTeX, style and colour: the picture and its size in points,
    /// or why it could not be typeset.
    formulas: RefCell<HashMap<FormulaKey, Result<Typeset, String>>>,
}

/// LaTeX, display style or not, colour.
type FormulaKey = (String, bool, String);
/// The rasterized formula, its width and height in points and the part of that height
/// below the baseline.
type Typeset = (rune::Image, f32, f32, f32);

/// Rasterized at twice its size, so it stays sharp on a 2x screen.
const FORMULA_SCALE: f32 = 2.0;

pub enum Picture {
    /// Drawn as soon as it decodes: until then it paints nothing, and the element
    /// takes the picture once the cache wakes the window, without the view re-running.
    Shown(rune::Pixels, Option<[u32; 2]>),
    /// A link, bytes that are not a picture, or no cache yet.
    Unavailable(&'static str),
}

impl Images {
    pub fn start(&mut self, waker: rune::Waker) {
        self.cache = Some(rune::ImageCache::new(waker));
    }

    pub fn get(&self, src: &str) -> Picture {
        let Some(cache) = &self.cache else { return Picture::Unavailable("Pictures are not loaded yet") };
        let Some(bytes) = data_url_bytes(src) else {
            return Picture::Unavailable(if src.starts_with("data:") {
                "This picture's data could not be read"
            } else {
                "Linked picture, not loaded by the native editor"
            });
        };
        let mut loaded = self.loaded.borrow_mut();
        let image = loaded.entry(src.to_string()).or_insert_with(|| cache.load(bytes));
        match image.error() {
            Some(_) => Picture::Unavailable("This picture could not be decoded"),
            None => Picture::Shown(image.pixels().clone(), image.size()),
        }
    }
}

impl Images {
    /// A formula typeset by `math::typeset`, rasterized off the UI thread: its picture,
    /// size in points and depth below the baseline, or the reason it cannot be typeset.
    pub fn formula(
        &self,
        latex: &str,
        display: bool,
        em: f32,
        colour: &str,
    ) -> Result<(rune::Pixels, f32, f32, f32), String> {
        let Some(cache) = &self.cache else { return Err("Formulas are not drawn yet".into()) };
        let mut formulas = self.formulas.borrow_mut();
        let entry = formulas.entry((latex.to_string(), display, colour.to_string())).or_insert_with(|| {
            let formula = crate::math::typeset(latex, display, em, colour)?;
            let image = cache.svg(formula.svg, formula.width.max(formula.height), FORMULA_SCALE);
            Ok((image, formula.width, formula.height, formula.depth))
        });
        match entry {
            Ok((image, width, height, depth)) => match image.error() {
                Some(e) => Err(e.to_string()),
                None => Ok((image.pixels().clone(), *width, *height, *depth)),
            },
            Err(e) => Err(e.clone()),
        }
    }
}

/// The bytes of a base64 `data:image/...` URL.
pub fn data_url_bytes(src: &str) -> Option<Vec<u8>> {
    let (meta, data) = src.strip_prefix("data:")?.split_once(',')?;
    let mime = meta.strip_suffix(";base64")?;
    mime.starts_with("image/").then_some(())?;
    base64::engine::general_purpose::STANDARD.decode(data.trim()).ok()
}

/// `FileReader.readAsDataURL` on a picked file: the file's type, base64 bytes.
pub fn data_url(mime: &str, bytes: &[u8]) -> String {
    format!("data:{mime};base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes))
}

/// The type a browser gives a picture file by its extension (`File.type`), for the
/// formats the web's `accept="image/*"` picker offers and Rune can draw.
pub fn mime_for(path: &std::path::Path) -> Option<&'static str> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    Some(match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" | "jfif" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "bmp" => "image/bmp",
        "ico" => "image/x-icon",
        "svg" => "image/svg+xml",
        "avif" => "image/avif",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picked_file_becomes_the_data_url_a_browser_reads_and_back() {
        let bytes = [0x89, b'P', b'N', b'G', 0, 1, 2, 255];
        let url = data_url(mime_for(std::path::Path::new("Figure 1.PNG")).expect("png"), &bytes);
        assert_eq!(url, "data:image/png;base64,iVBORwABAv8=");
        assert_eq!(data_url_bytes(&url).as_deref(), Some(&bytes[..]));
        assert_eq!(data_url_bytes("https://example.org/a.png"), None);
        assert_eq!(data_url_bytes("data:text/html;base64,PGI+"), None, "only pictures");
        assert_eq!(mime_for(std::path::Path::new("notes.txt")), None);
    }
}
