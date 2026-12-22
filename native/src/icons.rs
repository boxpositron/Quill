//! Icons: the web app's own set, generated from its SVG files by `build.rs`, and the few it
//! has no file for, drawn in the style of Icon.jsx's first-party paths (24-point grid, 1.6
//! stroke, round caps).

#[allow(dead_code, reason = "the whole web set is generated; each view uses some")]
mod generated {
    include!(concat!(env!("OUT_DIR"), "/icons.rs"));
}
pub use generated::*;

pub static GLOBE: rune::Icon = rune::Icon::svg(
    "kahku:globe",
    r#"<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="9"/><path d="M3 12h18M12 3c2.5 2.7 3.8 5.7 3.8 9s-1.3 6.3-3.8 9M12 3C9.5 5.7 8.2 8.7 8.2 12s1.3 6.3 3.8 9"/></svg>"#,
);

pub static CHART: rune::Icon = rune::Icon::svg(
    "kahku:chart",
    r#"<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"><path d="M4 20h16M7 16v-4M12 16V7M17 16v-7"/></svg>"#,
);

pub static TRASH: rune::Icon = rune::Icon::svg(
    "kahku:trash",
    r#"<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"><path d="M4 7h16"/><path d="M10 11v6M14 11v6"/><path d="M6 7l1 13h10l1-13"/><path d="M9 7V4h6v3"/></svg>"#,
);

pub static SUN: rune::Icon = rune::Icon::svg(
    "kahku:sun",
    r#"<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="4"/><path d="M12 2.5v2M12 19.5v2M2.5 12h2M19.5 12h2M5.3 5.3l1.4 1.4M17.3 17.3l1.4 1.4M5.3 18.7l1.4-1.4M17.3 6.7l1.4-1.4"/></svg>"#,
);

pub static MOON: rune::Icon = rune::Icon::svg(
    "kahku:moon",
    r#"<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"><path d="M20 14.5A8 8 0 0 1 9.5 4a8 8 0 1 0 10.5 10.5Z"/></svg>"#,
);

pub static MONITOR: rune::Icon = rune::Icon::svg(
    "kahku:monitor",
    r#"<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="4" width="18" height="12" rx="2"/><path d="M8 20h8M12 16v4"/></svg>"#,
);

pub static CLOCK: rune::Icon = rune::Icon::svg(
    "kahku:clock",
    r#"<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="8.5"/><path d="M12 7.5V12l3 2"/></svg>"#,
);
