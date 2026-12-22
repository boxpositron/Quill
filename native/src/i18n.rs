//! The interface's languages. Each message lives in `locales/app/<id>.json` under a key;
//! `build.rs` compiles the catalogs in, and `t!` looks a key up in the language the reader
//! chose (Settings > Language) or, until they choose, the first of the system's preferred
//! languages kahku has. English is the source: a key missing from it fails the build, and a
//! message missing from another language reads in English.

use rune_i18n::{I18n, LocaleInfo};

include!(concat!(env!("OUT_DIR"), "/i18n.rs"));

pub static I18N: I18n = I18n::new(&CATALOG);

/// `t!("key")` is the message in the current language; `t!("key", name = value, ...)` fills
/// its `{{name}}` placeholders.
#[macro_export]
macro_rules! t {
    ($key:literal) => {{
        const KEY: rune_i18n::Key = rune_i18n::Key::named($crate::i18n::KEYS, $key);
        $crate::i18n::I18N.text(KEY)
    }};
    ($key:literal, $($name:ident = $value:expr),+ $(,)?) => {{
        const KEY: rune_i18n::Key = rune_i18n::Key::named($crate::i18n::KEYS, $key);
        $crate::i18n::I18N.format(KEY, &[$((stringify!($name), &$value as &dyn std::fmt::Display)),+])
    }};
}

/// `tp!("base", count)` is the plural form of `base` for `count` in the current language
/// (`base.one`, `base.other`, ... in the catalog), its `{{n}}` filled with the count as the
/// language writes numbers.
#[macro_export]
macro_rules! tp {
    ($base:literal, $count:expr) => {{
        const KEY: rune_i18n::PluralKey = rune_i18n::PluralKey::named($crate::i18n::PLURALS, $base);
        let count: u64 = $count as u64;
        let shown = $crate::i18n::I18N.integer(count as i64);
        $crate::i18n::I18N.plural_format(KEY, count, &[("n", &shown as &dyn std::fmt::Display)])
    }};
}

/// Every language the interface comes in, in the catalog's order (English first).
pub fn languages() -> &'static [LocaleInfo] {
    I18N.locales()
}

/// Switches the interface to `id`, or to the system's preferred language when `id` is empty
/// or not one kahku has, and says whether it reads right to left.
pub fn apply(id: &str) -> bool {
    let locale = I18N.find_locale(id).unwrap_or_else(|| {
        let preferred = rune_i18n::system_languages();
        I18N.negotiate(preferred.iter().map(String::as_str))
    });
    I18N.set_locale(locale);
    let rtl = I18N.info().rtl();
    rune::labels::set_direction(if rtl { rune::Direction::Rtl } else { rune::Direction::Ltr });
    rtl
}

/// Whether the current language reads right to left.
pub fn rtl() -> bool {
    I18N.info().rtl()
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};

    /// The plural forms each language's CLDR rules use, which its catalog must give every
    /// plural message.
    fn plural_forms(id: &str) -> &'static [&'static str] {
        match id {
            "ar" => &["zero", "one", "two", "few", "many", "other"],
            _ => &["one", "other"],
        }
    }

    fn catalog(id: &str) -> BTreeMap<String, String> {
        let path = format!("{}/locales/app/{id}.json", env!("CARGO_MANIFEST_DIR"));
        let raw = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
        serde_json::from_str(&raw).unwrap_or_else(|e| panic!("{path}: {e}"))
    }

    fn placeholders(message: &str) -> BTreeSet<String> {
        message.split("{{").skip(1).filter_map(|rest| rest.split_once("}}").map(|(name, _)| name.to_string())).collect()
    }

    fn plural_base(key: &str) -> Option<&str> {
        let (base, form) = key.rsplit_once('.')?;
        ["zero", "one", "two", "few", "many", "other"].contains(&form).then_some(base)
    }

    #[test]
    fn every_language_has_every_message_with_the_same_placeholders() {
        let source = catalog("en");
        let plurals: BTreeSet<&str> = source.keys().filter_map(|k| plural_base(k)).collect();
        for info in super::languages().iter().skip(1) {
            let id = info.id();
            let messages = catalog(id);
            for (key, english) in &source {
                if plural_base(key).is_some() {
                    continue;
                }
                let theirs = messages.get(key).unwrap_or_else(|| panic!("{id} has no {key}"));
                assert_eq!(placeholders(theirs), placeholders(english), "{id} {key}");
            }
            for base in &plurals {
                let wanted = placeholders(&source[&format!("{base}.other")]);
                for form in plural_forms(id) {
                    let key = format!("{base}.{form}");
                    let theirs = messages.get(&key).unwrap_or_else(|| panic!("{id} has no {key}"));
                    assert!(placeholders(theirs).is_subset(&wanted), "{id} {key}");
                }
            }
            for key in messages.keys() {
                let known = source.contains_key(key) || plural_base(key).is_some_and(|b| plurals.contains(b));
                assert!(known, "{id} has {key}, which English does not");
            }
        }
    }
}
