//! Decodes the web app's own woff2 faces (`gui/public/fonts`) into OpenType for
//! Rune, which reads TTF/OTF only, so both apps draw from the same files.

use std::{env, fs, path::PathBuf};

fn main() {
    let src = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap()).join("../gui/public/fonts");
    let out = PathBuf::from(env::var("OUT_DIR").unwrap());
    println!("cargo::rerun-if-changed={}", src.display());

    let mut names: Vec<_> = fs::read_dir(&src)
        .unwrap_or_else(|e| panic!("reading {}: {e}", src.display()))
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "woff2"))
        .collect();
    names.sort();

    let mut seen = std::collections::HashSet::new();
    let mut list = String::from("pub static FONTS: &[&[u8]] = &[\n");
    let mut families = std::collections::HashMap::new();
    for path in names {
        let bytes = fs::read(&path).unwrap();
        let ttf = woff2_patched::convert_woff2_to_ttf(&mut bytes.as_slice())
            .unwrap_or_else(|e| panic!("decoding {}: {e:?}", path.display()));
        if let Some(family) = family_name(&ttf) {
            families.insert(path.file_name().unwrap().to_string_lossy().into_owned(), family);
        }
        if !seen.insert(ttf.clone()) {
            continue;
        }
        let target = out.join(path.with_extension("ttf").file_name().unwrap());
        fs::write(&target, ttf).unwrap();
        list += &format!("    include_bytes!({:?}),\n", target.display().to_string());
    }
    list += "];\n";
    list += &word_faces(&src.join("../../src/fonts.css"), &families);
    fs::write(out.join("fonts.rs"), list).unwrap();

    fs::write(out.join("icons.rs"), icons(&src.join("../../src/assets/icons"))).unwrap();

    let locales = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap()).join("locales");
    rune_i18n::codegen::generate(&locales, &out).unwrap_or_else(|e| panic!("reading {}: {e}", locales.display()));
}

/// `WORD_FACES`: each name fonts.css registers a bundled face under (`@font-face`'s
/// `font-family`), with the family the face itself declares, which is the name
/// Rune knows it by.
fn word_faces(css_path: &std::path::Path, families: &std::collections::HashMap<String, String>) -> String {
    println!("cargo::rerun-if-changed={}", css_path.display());
    let css = fs::read_to_string(css_path).unwrap_or_else(|e| panic!("reading {}: {e}", css_path.display()));
    let mut pairs = std::collections::BTreeMap::new();
    for block in css.split("@font-face").skip(1) {
        let block = &block[..block.find('}').unwrap_or(block.len())];
        let value = |key: &str| {
            let rest = &block[block.find(key)? + key.len()..];
            Some(rest[..rest.find(';')?].trim().to_string())
        };
        let (Some(name), Some(src)) = (value("font-family:"), value("src:")) else { continue };
        let name = name.trim_matches(['\'', '"']).to_string();
        let file = src.split('/').next_back().unwrap_or_default();
        let file = &file[..file.find(['\'', '"', ')']).unwrap_or(file.len())];
        if let Some(family) = families.get(file) {
            pairs.entry(name).or_insert_with(|| family.clone());
        }
    }
    let mut out = String::from("pub static WORD_FACES: &[(&str, &str)] = &[\n");
    for (name, family) in pairs {
        out += &format!("    ({name:?}, {family:?}),\n");
    }
    out + "];\n"
}

/// A face's family from its OpenType `name` table: the typographic family (ID 16)
/// when there is one, else the family (ID 1); Windows UTF-16 records first.
fn family_name(font: &[u8]) -> Option<String> {
    let u16_at = |at: usize| Some(u16::from_be_bytes([*font.get(at)?, *font.get(at + 1)?]));
    let u32_at = |at: usize| Some(u32::from_be_bytes(font.get(at..at + 4)?.try_into().ok()?));
    let tables = u16_at(4)? as usize;
    let name = (0..tables).map(|i| 12 + i * 16).find(|&rec| font.get(rec..rec + 4) == Some(b"name"))?;
    let base = u32_at(name + 8)? as usize;
    let count = u16_at(base + 2)? as usize;
    let strings = base + u16_at(base + 4)? as usize;
    let mut best: Option<(u16, String)> = None;
    for i in 0..count {
        let rec = base + 6 + i * 12;
        let (platform, id) = (u16_at(rec)?, u16_at(rec + 6)?);
        if !(id == 1 || id == 16) || !(platform == 3 || platform == 1) {
            continue;
        }
        let (len, offset) = (u16_at(rec + 8)? as usize, u16_at(rec + 10)? as usize);
        let raw = font.get(strings + offset..strings + offset + len)?;
        let text = if platform == 3 {
            String::from_utf16_lossy(&raw.as_chunks::<2>().0.iter().map(|&c| u16::from_be_bytes(c)).collect::<Vec<_>>())
        } else {
            raw.iter().map(|&b| b as char).collect()
        };
        let rank = (id == 16) as u16 * 2 + (platform == 3) as u16;
        if best.as_ref().is_none_or(|(r, _)| rank > *r) {
            best = Some((rank, text));
        }
    }
    best.map(|(_, name)| name)
}

/// The web app's own icons (`src/assets/icons/ph` and `logos`, which Icon.jsx draws), as one
/// `rune::Icon` static each, named after the file: `ph/gear.svg` is `GEAR`.
fn icons(dir: &std::path::Path) -> String {
    println!("cargo::rerun-if-changed={}", dir.display());
    let mut out = String::new();
    for pack in ["ph", "logos"] {
        let mut files: Vec<_> = fs::read_dir(dir.join(pack))
            .unwrap_or_else(|e| panic!("reading {}: {e}", dir.join(pack).display()))
            .map(|entry| entry.unwrap().path())
            .filter(|path| path.extension().is_some_and(|ext| ext == "svg"))
            .collect();
        files.sort();
        for path in files {
            let stem = path.file_stem().unwrap().to_string_lossy().into_owned();
            let name = stem.to_uppercase().replace('-', "_");
            out += &format!(
                "pub static {name}: rune::Icon = rune::Icon::svg(\"{pack}:{stem}\", include_str!({:?}));\n",
                path.display().to_string()
            );
        }
    }
    out
}
