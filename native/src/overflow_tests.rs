//! Overflow audit: every screen, at a wide and a narrow window, in English and in the two
//! languages whose words run longest or right to left, must keep each element inside its
//! parent. A child may pass its parent's edge only where the parent scrolls that way, or
//! where the text is cut on purpose (`truncate`).

use rune::ElementInfo;

use crate::app_tests::Harness;

const SIZES: [(f32, f32); 5] = [(1280.0, 840.0), (1024.0, 700.0), (900.0, 620.0), (720.0, 560.0), (600.0, 520.0)];
const LANGUAGES: [&str; 3] = ["en", "de", "ar"];

fn parent_path(path: &str) -> Option<&str> {
    path.rsplit_once('/').map(|(p, _)| p)
}

/// Each element that passes its parent's edge, as "screen: path (by how much)".
fn overflows(screen: &str, elements: &[ElementInfo]) -> Vec<String> {
    let by_path: std::collections::HashMap<&str, &ElementInfo> =
        elements.iter().map(|e| (e.path.as_str(), e)).collect();
    let mut out = Vec::new();
    for e in elements {
        if e.exiting || e.opacity <= 0.01 || e.truncate || e.target[2] <= 0.0 || e.target[3] <= 0.0 {
            continue;
        }
        let Some(p) = parent_path(&e.path).and_then(|p| by_path.get(p)) else { continue };
        if p.target[2] <= 0.0 || p.target[3] <= 0.0 {
            continue;
        }
        // Settled layout, not the frame in flight: a height still springing toward its
        // target can briefly hold a child that is taller than it.
        let [x, y, w, h] = e.target;
        let [px, py, pw, ph] = p.target;
        let right = (x + w) - (px + pw);
        let left = px - x;
        let bottom = (y + h) - (py + ph);
        let top = py - y;
        let horizontal = right.max(left);
        let vertical = bottom.max(top);
        if horizontal > 1.5 && !p.scroll_axes[0] {
            out.push(format!("{screen}: {} sideways by {horizontal:.0}", e.path));
        } else if vertical > 1.5 && !p.scroll_axes[1] {
            out.push(format!("{screen}: {} downwards by {vertical:.0}", e.path));
        }
    }
    out
}

type Visit = fn(&mut Harness);

fn open_settings(h: &mut Harness, tab: &str) {
    h.click("open-settings");
    h.click(&format!("settings-tab-{tab}"));
}

fn open_document(h: &mut Harness) {
    h.until("the seeded library", |a| !a.library.docs.is_empty());
    let id =
        h.rt.state
            .library
            .docs
            .iter()
            .find(|d| d.title.contains("Tidal"))
            .map_or_else(|| h.rt.state.library.docs[0].id.clone(), |d| d.id.clone());
    h.click(&format!("doc-{id}"));
    h.click("preview-open");
    h.until("the editor", |a| a.editor.is_some());
}

/// Onboarding at its `steps`-th page, as a first launch shows it.
fn reopen_onboarding(h: &mut Harness, steps: usize) {
    h.rt.state.onboarding.open = true;
    h.step(1.0 / 60.0);
    if h.rt.find("onboarding-start").is_some() {
        h.click("onboarding-start");
    }
    for _ in 1..steps {
        if h.rt.find("onboarding-continue").is_some() {
            h.click("onboarding-continue");
        }
    }
}

/// Every screen the audit visits, each reached from the library.
fn screens() -> Vec<(&'static str, Visit)> {
    vec![
        ("library", |_| {}),
        ("library-all", |h| h.browse_all()),
        ("library-preview", |h| {
            h.browse_all();
            h.until("the seeded library", |a| !a.library.docs.is_empty());
            let id = h.rt.state.library.docs[0].id.clone();
            h.click(&format!("open-{id}"));
            h.until("the preview body", |a| matches!(&a.dialog, crate::dialogs::Dialog::Preview { body: Some(_), .. }));
        }),
        ("library-list", |h| {
            h.browse_all();
            h.click("layout-list")
        }),
        ("library-compact", |h| {
            h.browse_all();
            h.click("density-compact")
        }),
        ("settings-assistant", |h| open_settings(h, "assistant")),
        ("settings-connectors", |h| open_settings(h, "connectors")),
        ("settings-usage", |h| open_settings(h, "usage")),
        ("settings-appearance", |h| open_settings(h, "appearance")),
        ("settings-writing", |h| open_settings(h, "writing")),
        ("settings-language", |h| open_settings(h, "language")),
        ("settings-system", |h| open_settings(h, "system")),
        ("onboarding-welcome", |h| reopen_onboarding(h, 0)),
        ("onboarding-look", |h| reopen_onboarding(h, 1)),
        ("onboarding-tools", |h| reopen_onboarding(h, 2)),
        ("editor", open_document),
        ("editor-details", |h| {
            open_document(h);
            h.menu("menu-file", "doc-details");
        }),
        ("editor-export", |h| {
            open_document(h);
            h.menu("menu-file", "doc-export");
        }),
        ("editor-history", |h| {
            open_document(h);
            h.menu("menu-edit", "doc-history");
        }),
        ("editor-comments", |h| {
            open_document(h);
            h.menu("menu-edit", "doc-comments");
        }),
    ]
}

/// The overflows on every screen in `languages` at `sizes`.
fn sweep(languages: &[&str], sizes: &[(f32, f32)]) -> Vec<String> {
    let mut found = Vec::new();
    for &lang in languages {
        for &(w, hgt) in sizes {
            for (name, visit) in screens() {
                let dir = tempfile::tempdir().expect("temp dir");
                let mut h = Harness::new(dir.path(), true);
                h.rt.set_viewport((w, hgt), 1.0);
                crate::i18n::apply(lang);
                h.step(1.0 / 60.0);
                visit(&mut h);
                for _ in 0..30 {
                    h.step(1.0 / 60.0);
                }
                found.extend(overflows(&format!("{lang} {w}x{hgt} {name}"), &h.rt.elements()));
            }
        }
    }
    crate::i18n::apply("en");
    found
}

#[test]
fn no_screen_overflows_at_the_narrow_size_in_english_or_german() {
    let found = sweep(&["en", "de"], &[SIZES[1]]);
    assert!(found.is_empty(), "{} overflows:\n{}", found.len(), found.join("\n"));
}

#[test]
#[ignore = "the full sweep: every language and size; run with --ignored"]
fn audit_every_screen_for_overflow() {
    let found = sweep(&LANGUAGES, &SIZES);
    println!("{} overflows", found.len());
    for line in &found {
        println!("{line}");
    }
    assert!(found.is_empty());
}
