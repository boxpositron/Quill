//! `--seed-demo` fills an empty library with synthetic documents, so the
//! native app can be shown and tested without anyone's real writing. It never
//! adds to a library that already holds documents.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use quill_core::documents::{self, NewDocument, UpdateDocument};
use quill_core::ydoc;
use serde_json::{Value, json};

use crate::backend::Ctx;
use crate::doc::QuillDoc;

fn html_doc(title: &str, kind: &str, status: &str, labels: &[&str], color: &str, html: &str) -> NewDocument {
    NewDocument {
        title: title.into(),
        kind: Some(kind.into()),
        status: Some(status.into()),
        collections: Some(labels.iter().map(|s| s.to_string()).collect()),
        color: Some(color.into()),
        content: Some(html.into()),
        ..Default::default()
    }
}

fn t(s: &str) -> Value {
    json!({"type": "text", "text": s})
}

fn marked(s: &str, marks: Value) -> Value {
    json!({"type": "text", "text": s, "marks": marks})
}

fn rich_body() -> Value {
    json!({"type": "doc", "content": [
        {"type": "heading", "attrs": {"level": 1}, "content": [t("Field Notes on Tidal Light")]},
        {"type": "paragraph", "content": [
            t("Morning light on the estuary arrives "),
            marked("sideways", json!([{"type": "italic"}])),
            t(", and the mudflats hold it like "),
            marked("hammered tin", json!([{"type": "highlight", "attrs": {"color": "#fde68a"}}])),
            t(". This draft gathers "),
            marked("three observations", json!([{"type": "bold"}])),
            t(" and one open question, citing "),
            marked("the 2019 survey", json!([{"type": "link", "attrs": {"href": "https://example.org/survey", "target": "_blank", "rel": "noopener noreferrer nofollow", "class": null}}])),
            t(".")
        ]},
        {"type": "heading", "attrs": {"level": 2}, "content": [t("Observations")]},
        {"type": "bulletList", "content": [
            {"type": "listItem", "content": [{"type": "paragraph", "content": [t("Reflection peaks forty minutes after low water.")]}]},
            {"type": "listItem", "content": [{"type": "paragraph", "content": [t("Wading birds follow the bright band, not the tide line.")]}]},
            {"type": "listItem", "content": [{"type": "paragraph", "content": [t("Cloud cover above 60% erases the effect entirely.")]}]}
        ]},
        {"type": "blockquote", "content": [{"type": "paragraph", "content": [t("The flats are a mirror that remembers the sky for a moment.")]}]},
        {"type": "heading", "attrs": {"level": 2}, "content": [t("Readings")]},
        {"type": "table", "content": [
            {"type": "tableRow", "content": [
                {"type": "tableHeader", "attrs": {"colspan": 1, "rowspan": 1}, "content": [{"type": "paragraph", "content": [t("Site")]}]},
                {"type": "tableHeader", "attrs": {"colspan": 1, "rowspan": 1}, "content": [{"type": "paragraph", "content": [t("Lux at peak")]}]}
            ]},
            {"type": "tableRow", "content": [
                {"type": "tableCell", "attrs": {"colspan": 1, "rowspan": 1}, "content": [{"type": "paragraph", "content": [t("North spit")]}]},
                {"type": "tableCell", "attrs": {"colspan": 1, "rowspan": 1}, "content": [{"type": "paragraph", "content": [t("41,200")]}]}
            ]}
        ]},
        {"type": "paragraph", "content": [t("Peak brightness scales roughly as "), {"type": "inlineMath", "attrs": {"latex": "L \\propto \\cos\\theta"}}, t(" across the flats.")]},
        {"type": "blockMath", "attrs": {"latex": "L(\\theta) = \\frac{L_0 \\cos^2\\theta}{\\sqrt{1 + k^2}} + \\int_0^{t} \\lambda(s)\\,ds"}},
        {"type": "image", "attrs": {"src": crate::images::data_url("image/png", include_bytes!("demo-figure.png")), "alt": "Brightness across the flats (synthetic)"}},
        {"type": "heading", "attrs": {"level": 2}, "content": [t("Open question")]},
        {"type": "paragraph", "content": [t("Does the band move with the wind, or only with the water? Compare "), {"type": "mention", "attrs": {"id": "section-1", "label": "Readings", "kind": "section"}}, t(".")]}
    ]})
}

pub fn seed(ctx: &Ctx) -> Result<(), String> {
    let existing = ctx.block(documents::list(&ctx.pool, true)).map_err(|e| e.to_string())?;
    if !existing.is_empty() {
        return Ok(());
    }
    let plain = [
        html_doc(
            "The Shape of a Quiet Interface",
            "Essay",
            "Revising",
            &["Essays"],
            "#5b6c8a",
            "<h1>The Shape of a Quiet Interface</h1><p><em>An essay on restraint in tools for writing</em></p><h2>Opening</h2><p>A quiet interface is not an empty one. It holds back until the writer reaches for it, then answers at once.</p><h2>Three habits</h2><ul><li>Show the page first.</li><li>Keep every control one key away.</li><li>Never move what the writer is looking at.</li></ul>",
        ),
        html_doc(
            "Chapter Four: The Lighthouse Keeper",
            "Chapter",
            "Drafts",
            &["Chapters"],
            "#8a5a2b",
            "<h1>Chapter Four</h1><p>The lamp had not failed in eleven years, and Mara did not intend to let tonight be the twelfth.</p><p>Below, the sea worked at the rocks with the patience of something that would outlast them all.</p>",
        ),
        html_doc(
            "Reading list for the winter",
            "Notes",
            "Drafts",
            &["Notes"],
            "#4f7a5a",
            "<h2>Reading list</h2><ol><li>A history of the marine chronometer</li><li>Essays on attention</li><li>A field guide to estuaries</li></ol>",
        ),
        html_doc(
            "Grant proposal: Coastal Light Survey",
            "Proposal",
            "Published",
            &["Notes"],
            "#6b4f8a",
            "<h1>Coastal Light Survey</h1><h2>Summary</h2><p>We propose a two-season survey of reflected light on tidal flats, using low-cost sensors placed at fixed points.</p><h2>Budget</h2><p>Sensors, travel and analysis, detailed in the appendix.</p>",
        ),
        html_doc("Untitled draft", "Draft", "Drafts", &[], "#7a6a4f", ""),
    ];
    for doc in plain {
        ctx.block(documents::create(&ctx.pool, doc)).map_err(|e| e.to_string())?;
    }

    let rich = ctx
        .block(documents::create(
            &ctx.pool,
            html_doc("Field Notes on Tidal Light", "Research", "Revising", &["Essays", "Notes"], "#2b6c7a", ""),
        ))
        .map_err(|e| e.to_string())?;
    let body = QuillDoc::empty();
    body.insert_body(&rich_body());
    let update = body.take_update().ok_or("the sample body produced no update")?;
    ctx.block(ydoc::append_update(&ctx.pool, &rich.id, &BASE64.encode(update), "native-demo"))
        .map_err(|e| e.to_string())?;
    let html = crate::doc::mirror::to_html(&body.to_prosemirror());
    let mirror = UpdateDocument {
        id: rich.id.clone(),
        content: Some(html),
        content_format: Some("html".into()),
        ..Default::default()
    };
    ctx.block(documents::update(&ctx.pool, mirror)).map_err(|e| e.to_string())?;
    Ok(())
}
