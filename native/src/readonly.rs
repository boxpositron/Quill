use rune::{El, col, el, row, text};
use serde_json::Value;

use crate::images::{Images, Picture};
use crate::theme::Theme;
use crate::ui;

pub fn notice(t: &Theme, message: &str) -> El {
    row()
        .key("read-only-notice")
        .role("note")
        .w_full()
        .px(12.0)
        .py(8.0)
        .radius(3.0)
        .border(1.0, t.border)
        .fill(t.hover)
        .child(text(message.to_string()).font(ui::SMALL).color(t.text2).wrap())
}

fn kind_name(kind: &str) -> &str {
    match kind {
        "table" => "Table",
        "image" => "Image",
        "horizontalRule" => "Divider",
        "blockMath" | "mathBlock" => "Formula",
        "paragraph" => "Paragraph with a mention or formula",
        "heading" => "Heading with a mention or formula",
        "bulletList" | "orderedList" => "List with nested content",
        "blockquote" => "Quote with nested content",
        other => other,
    }
}

pub fn inline_text(node: &Value) -> String {
    match node["type"].as_str().unwrap_or_default() {
        "text" => node["text"].as_str().unwrap_or_default().to_string(),
        "mention" => {
            format!("@{}", node["attrs"]["label"].as_str().or(node["attrs"]["id"].as_str()).unwrap_or("mention"))
        }
        "inlineMath" => format!("${}$", node["attrs"]["latex"].as_str().unwrap_or_default()),
        "hardBreak" => "\n".into(),
        "image" => format!("[{}]", node["attrs"]["alt"].as_str().filter(|a| !a.is_empty()).unwrap_or("image")),
        _ => {
            let parts: Vec<String> = node["content"].as_array().into_iter().flatten().map(inline_text).collect();
            let block = matches!(
                node["type"].as_str(),
                Some("paragraph" | "heading" | "listItem" | "tableCell" | "tableHeader")
            );
            parts.join(if block { "" } else { "\n" })
        }
    }
}

fn table(t: &Theme, node: &Value) -> El {
    let mut grid = col().key("table").w_full().border(1.0, t.border).radius(3.0).clip_rounded(3.0);
    for (r, tr) in node["content"].as_array().into_iter().flatten().enumerate() {
        let mut line = row().key(format!("row-{r}")).w_full();
        for (c, cell) in tr["content"].as_array().into_iter().flatten().enumerate() {
            let header = cell["type"] == "tableHeader";
            line = line.child(
                col()
                    .key(format!("cell-{c}"))
                    .grow(1.0)
                    .min_w(0.0)
                    .px(10.0)
                    .py(6.0)
                    .border_sides([if r > 0 { 1.0 } else { 0.0 }, 0.0, 0.0, if c > 0 { 1.0 } else { 0.0 }], t.border)
                    .fill(if header { t.hover } else { rune::Color::TRANSPARENT })
                    .child(
                        text(inline_text(cell))
                            .font(if header { ui::LABEL } else { ui::BODY })
                            .color(t.prose)
                            .wrap()
                            .selectable(true),
                    ),
            );
        }
        grid = grid.child(line);
    }
    grid
}

fn src(node: &Value) -> &str {
    node["attrs"]["src"].as_str().unwrap_or_default()
}

fn alt(node: &Value) -> &str {
    node["attrs"]["alt"].as_str().filter(|a| !a.is_empty()).unwrap_or("Image")
}

/// The picture as `.document-prose img` draws it: its `width` attribute or its own
/// width, never wider than the page (`max-width: 100%; height: auto`), centred, with
/// 8-point corners, labelled with its alt text, its `title` the hover tooltip as the
/// browser shows it; `None` when it cannot be drawn.
fn picture(t: &Theme, node: &Value, pictures: &Images) -> Option<El> {
    let Picture::Shown(pixels, size) = pictures.get(src(node)) else { return None };
    let width = node["attrs"]["width"].as_f64().filter(|w| *w > 0.0).map(|w| w as f32).or(size.map(|[w, _]| w as f32));
    let mut picture =
        el().key("image").role("img").label(alt(node).to_string()).radius(8.0).fill(t.hover).pixels(&pixels).w_full();
    if let Some(width) = width {
        picture = picture.max_w(width);
    }
    if let Some(title) = node["attrs"]["title"].as_str().filter(|t| !t.is_empty()) {
        picture = picture.help(title.to_string());
    }
    Some(col().w_full().center().py(12.0).child(picture))
}

/// A block formula as the Mathematics extension draws one: typeset in display style,
/// centred, at KaTeX's 1.21 em of the prose; its LaTeX source, marked, when it cannot be.
fn formula(t: &Theme, prose: rune::tok::TextStyle, node: &Value, pictures: &Images) -> El {
    let latex = node["attrs"]["latex"].as_str().unwrap_or_default();
    let em = prose.size * crate::math::KATEX_SCALE;
    match pictures.formula(latex, true, em, &crate::math::hex(t.prose)) {
        Ok((pixels, width, height, _)) => col()
            .key("formula")
            .w_full()
            .center()
            .py(8.0)
            .child(el().role("math").label(latex.to_string()).w(width).h(height).pixels(&pixels)),
        Err(_) => text(latex.to_string()).key("formula-error").font(ui::MONO).color(t.danger).wrap().selectable(true),
    }
}

fn placeholder(node: &Value, pictures: &Images) -> String {
    match pictures.get(src(node)) {
        Picture::Unavailable(why) => format!("{} · {why}", alt(node)),
        Picture::Shown(..) => alt(node).to_string(),
    }
}

pub fn node(t: &Theme, prose: rune::tok::TextStyle, index: usize, node: &Value, at: &[u32], pictures: &Images) -> El {
    let (&at, parent) = at.split_last().unwrap_or((&0, &[]));
    let parent = parent.to_vec();
    let kind = node["type"].as_str().unwrap_or_default();
    let body = match kind {
        "table" => table(t, node),
        "image" => picture(t, node, pictures).unwrap_or_else(|| {
            col()
                .key("image")
                .w_full()
                .h(160.0)
                .center()
                .radius(3.0)
                .border(1.0, t.border_strong)
                .border_dash(4.0, 4.0)
                .child(text(placeholder(node, pictures)).font(ui::BODY).color(t.text2))
        }),
        "horizontalRule" => el().key("rule").w_full().h(1.0).my(12.0).fill(t.border_strong),
        "blockMath" | "mathBlock" => formula(t, prose, node, pictures),
        "heading" => {
            let level = node["attrs"]["level"].as_u64().unwrap_or(1).min(6) as u8;
            let style = rune::tok::TextStyle {
                size: crate::editor::heading_size(level),
                weight: 700.0,
                tracking: crate::editor::heading_tracking(level),
                ..prose
            };
            text(inline_text(node)).font(style).color(t.text1).wrap().selectable(true)
        }
        _ => text(inline_text(node)).font(prose).color(t.prose).wrap().selectable(true),
    };
    let block = col().key(format!("ro-{index}")).role("group").w_full().gap(4.0).child(body);
    if !crate::editor::DELETABLE_BLOCKS.contains(&kind) {
        return block.label(format!("{}, read-only here", kind_name(kind))).child(
            text(format!("{} · read-only in the native editor", kind_name(kind))).font(ui::SMALL).color(t.text3),
        );
    }
    // A picture, rule or formula block is a stop for the keyboard, as ProseMirror
    // selects one on a click, and Backspace or Delete removes it.
    block
        .label(format!("{}, Backspace or Delete removes it", kind_name(kind)))
        .focusable(true)
        .radius(4.0)
        .focus_ring(2.0, 2.0, t.focus)
        .on_key(move |app: &mut crate::app::App, ev: &rune::KeyEvent, tx| {
            let bare = !ev.mods.shift && !ev.mods.cmd && !ev.mods.ctrl && !ev.mods.alt;
            match ev.key {
                rune::Key::Down | rune::Key::Right if bare => crate::editor::step_caret(app, index, true, tx),
                rune::Key::Up | rune::Key::Left if bare => crate::editor::step_caret(app, index, false, tx),
                rune::Key::Backspace | rune::Key::Delete if bare => {
                    crate::editor::delete_block(app, &parent, at, crate::editor::BlockCaret::StartOf(at + 1), tx)
                }
                _ => false,
            }
        })
        .child(text(format!("{} · Backspace or Delete removes it", kind_name(kind))).font(ui::SMALL).color(t.text3))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn inline_atoms_read_as_their_text() {
        let p = json!({"type": "paragraph", "content": [
            {"type": "text", "text": "Energy is "},
            {"type": "inlineMath", "attrs": {"latex": "E=mc^2"}},
            {"type": "text", "text": " per "},
            {"type": "mention", "attrs": {"id": "s1", "label": "Intro"}}
        ]});
        assert_eq!(inline_text(&p), "Energy is $E=mc^2$ per @Intro");
    }
}
