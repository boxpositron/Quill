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

pub static LINK: rune::Icon = rune::Icon::svg(
    "kahku:link",
    r#"<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"><path d="M10 14a4 4 0 0 0 5.66 0l3-3a4 4 0 0 0-5.66-5.66l-1 1"/><path d="M14 10a4 4 0 0 0-5.66 0l-3 3a4 4 0 0 0 5.66 5.66l1-1"/></svg>"#,
);

pub static BOOK: rune::Icon = rune::Icon::svg(
    "kahku:book",
    r#"<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"><path d="M4 5.5A2.5 2.5 0 0 1 6.5 3H20v15H6.5A2.5 2.5 0 0 0 4 20.5z"/><path d="M4 20.5A2.5 2.5 0 0 0 6.5 23H20v-5"/><path d="M9 8h7M9 11.5h5"/></svg>"#,
);

pub static MAP: rune::Icon = rune::Icon::svg(
    "kahku:map",
    r#"<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="3"/><circle cx="4.5" cy="5.5" r="2"/><circle cx="19.5" cy="5.5" r="2"/><circle cx="19.5" cy="18.5" r="2"/><path d="M9.8 10 6 7M14.2 10 18 7M14.2 14l3.8 3"/></svg>"#,
);

pub static IMAGE: rune::Icon = rune::Icon::svg(
    "kahku:image",
    r#"<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="4" width="18" height="16" rx="2.5"/><circle cx="9" cy="10" r="1.8"/><path d="m21 16-5-5-9 9"/></svg>"#,
);

pub static SIDEBAR: rune::Icon = rune::Icon::svg(
    "kahku:sidebar",
    r#"<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="4" width="18" height="16" rx="2.5"/><path d="M9 4v16"/><path d="M5.5 8h1.5M5.5 11h1.5"/></svg>"#,
);

pub static BOARD: rune::Icon = rune::Icon::svg(
    "kahku:board",
    r#"<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="4" width="5" height="16" rx="1.5"/><rect x="9.5" y="4" width="5" height="10" rx="1.5"/><rect x="16" y="4" width="5" height="13" rx="1.5"/></svg>"#,
);

pub static DIFF: rune::Icon = rune::Icon::svg(
    "kahku:diff",
    r#"<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"><path d="M6 3v12"/><circle cx="6" cy="18" r="2.5"/><circle cx="18" cy="6" r="2.5"/><path d="M18 8.5V12a3 3 0 0 1-3 3H8.5"/></svg>"#,
);

pub static QUOTES: rune::Icon = rune::Icon::svg(
    "kahku:quotes",
    r#"<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"><path d="M10 7H6.5A2.5 2.5 0 0 0 4 9.5V13h6V7zM10 13c0 2.5-1.5 4-4 4.5M20 7h-3.5A2.5 2.5 0 0 0 14 9.5V13h6V7zM20 13c0 2.5-1.5 4-4 4.5"/></svg>"#,
);
