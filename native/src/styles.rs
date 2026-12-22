//! Settings > Writing > Writing styles: find a style from samples (measured here, with no
//! AI), tune its voice and rules, and choose the one the assistant writes in. Outside
//! agents read and shape the same styles over MCP.

use quill_core::workspace::{self, WritingStyle};
use rune::{El, TextEdit, Tx, col, el, row, text};
use rune_kit::{Kit, TextArea, TextInput};
use serde_json::{Value, json};

use crate::app::App;
use crate::theme::Theme;
use crate::ui::{self, Pressable};

#[derive(Default)]
pub struct Studio {
    pub list: Vec<WritingStyle>,
    pub draft: Option<Draft>,
}

#[derive(Default)]
pub struct Draft {
    pub id: String,
    pub name: TextEdit,
    pub sample: TextEdit,
    pub samples: Vec<String>,
    pub voice: TextEdit,
    pub rules: Vec<String>,
    pub avoid: Vec<String>,
    pub rule: TextEdit,
    pub avoid_field: TextEdit,
    pub stats: Value,
    pub traits: Value,
}

impl Draft {
    fn from_style(s: &WritingStyle) -> Draft {
        let list = |key: &str| {
            s.profile[key]
                .as_array()
                .map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect())
                .unwrap_or_default()
        };
        Draft {
            id: s.id.clone(),
            name: TextEdit::new(&s.name),
            samples: s.samples.clone(),
            voice: TextEdit::new(s.profile["voice"].as_str().unwrap_or_default()),
            rules: list("rules"),
            avoid: list("avoid"),
            stats: s.profile["stats"].clone(),
            traits: s.profile["traits"].clone(),
            ..Default::default()
        }
    }

    fn profile(&self) -> Value {
        json!({
            "voice": self.voice.text.trim(),
            "rules": self.rules,
            "avoid": self.avoid,
            "traits": self.traits,
            "stats": self.stats,
        })
    }
}

pub fn reload(app: &App) {
    app.run(|ctx| {
        let list = ctx.block(workspace::list_styles(&ctx.pool)).unwrap_or_default();
        Box::new(move |app: &mut App| app.styles.list = list)
    });
}

fn change(app: &mut App, job: impl FnOnce(&crate::backend::Ctx) -> Result<(), String> + Send + 'static) {
    app.run(move |ctx| {
        let result = job(ctx);
        Box::new(move |app: &mut App| {
            if let Err(e) = result {
                app.toast(format!("Could not save the style: {e}"), true);
            }
            reload(app);
        })
    });
}

fn draft(app: &mut App) -> Option<&mut Draft> {
    app.styles.draft.as_mut()
}

fn add_sample(app: &mut App) {
    let Some(d) = draft(app) else { return };
    let sample = d.sample.text.trim().to_string();
    if sample.is_empty() {
        return;
    }
    d.samples.push(sample);
    d.sample = TextEdit::new("");
    measure(app);
}

fn use_documents(app: &mut App) {
    let mut texts: Vec<(bool, String)> = app
        .library
        .docs
        .iter()
        .map(|d| (d.status.eq_ignore_ascii_case("published"), ui::strip_html(&d.content)))
        .filter(|(_, t)| t.split_whitespace().count() >= 30)
        .collect();
    texts.sort_by_key(|(published, t)| (!published, std::cmp::Reverse(t.len())));
    let picked: Vec<String> = texts.into_iter().take(5).map(|(_, t)| t).collect();
    let Some(d) = draft(app) else { return };
    if picked.is_empty() {
        app.toast("There are no documents with text to learn from yet", true);
        return;
    }
    d.samples.extend(picked);
    measure(app);
}

fn measure(app: &mut App) {
    let Some(d) = draft(app) else { return };
    let found = quill_core::style::analyze(&d.samples);
    let list = |key: &str| -> Vec<String> {
        found[key]
            .as_array()
            .map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect())
            .unwrap_or_default()
    };
    d.voice = TextEdit::new(found["voice"].as_str().unwrap_or_default());
    d.rules = list("rules");
    d.avoid = list("avoid");
    d.traits = found["traits"].clone();
    d.stats = found["stats"].clone();
}

fn save(app: &mut App, activate: bool) {
    let Some(d) = &app.styles.draft else { return };
    let style = WritingStyle {
        id: d.id.clone(),
        name: d.name.text.trim().to_string(),
        profile: d.profile(),
        samples: d.samples.clone(),
        ..Default::default()
    };
    if style.name.is_empty() {
        app.toast("Name the style first", true);
        return;
    }
    app.styles.draft = None;
    change(app, move |ctx| {
        let saved = ctx.block(workspace::save_style(&ctx.pool, style)).map_err(|e| e.to_string())?;
        if activate {
            ctx.block(workspace::set_active_style(&ctx.pool, Some(&saved.id))).map_err(|e| e.to_string())?;
        }
        Ok(())
    });
}

fn push_item(app: &mut App, avoid: bool) {
    let Some(d) = draft(app) else { return };
    let field = if avoid { &mut d.avoid_field } else { &mut d.rule };
    let item = field.text.trim().to_string();
    *field = TextEdit::new("");
    if !item.is_empty() {
        if avoid { d.avoid.push(item) } else { d.rules.push(item) }
    }
}

fn trait_bars(t: &Theme, traits: &Value) -> El {
    let names = [
        ("formality", "Casual", "Formal"),
        ("warmth", "Cool", "Warm"),
        ("density", "Airy", "Dense"),
        ("directness", "Hedged", "Direct"),
    ];
    let mut bars = col().key("style-traits").w_full().gap(10.0);
    for (key, low, high) in names {
        let Some(v) = traits[key].as_f64() else { continue };
        let v = v.clamp(0.0, 1.0) as f32;
        bars = bars.child(
            row()
                .key(format!("style-trait-{key}"))
                .role("meter")
                .label(format!("{low} to {high}: {}%", (v * 100.0).round()))
                .w_full()
                .gap(10.0)
                .center_y()
                .child(text(low).font(ui::SMALL).color(t.text3).w(64.0).a11y_hidden())
                .child(
                    row()
                        .grow(1.0)
                        .h(6.0)
                        .radius(3.0)
                        .fill(t.hover)
                        .a11y_hidden()
                        .child(el().w_frac(v.max(0.02)).h_full().radius(3.0).fill(t.accent)),
                )
                .child(text(high).font(ui::SMALL).color(t.text3).w(64.0).a11y_hidden()),
        );
    }
    bars
}

fn item_list(t: &Theme, key: &str, items: &[String], avoid: bool) -> El {
    let mut list = col().key(key.to_string()).role("list").w_full().gap(6.0);
    for (i, item) in items.iter().enumerate() {
        list = list.child(
            row()
                .role("listitem")
                .label(item.clone())
                .w_full()
                .gap(8.0)
                .center_y()
                .child(text(item.clone()).font(ui::SMALL).color(t.text1).wrap().grow(1.0).min_w(0.0))
                .child(ui::icon_button(t, &format!("{key}-remove-{i}"), &crate::icons::X, "Remove", move |app, _| {
                    if let Some(d) = draft(app) {
                        let list = if avoid { &mut d.avoid } else { &mut d.rules };
                        if i < list.len() {
                            list.remove(i);
                        }
                    }
                })),
        );
    }
    list
}

fn editor(app: &App, d: &Draft) -> El {
    let t = &app.theme;
    let k = Kit::neutral(t.dark).with_fill_fields(true);
    let measured = d.traits.as_object().is_some_and(|o| !o.is_empty());
    let words = d.stats["words"].as_u64().unwrap_or(0);
    let mut card =
        col().key("style-draft").w_full().padding(18.0).gap(14.0).radius(10.0).border(1.0, t.border).fill(t.main);
    card = card
        .child(text("1. Show it how you write").font(ui::LABEL).color(t.text1))
        .child(text("Paste a few paragraphs you wrote, or learn from your published documents. Everything is measured on this computer.").font(ui::SMALL).color(t.text3).wrap())
        .child(
            TextArea::new(&d.sample)
                .placeholder("Paste something you wrote")
                .label("Writing sample")
                .rows(4)
                .return_inserts_newline(true)
                .on_edit(|app: &mut App| &mut app.styles.draft.as_mut().expect("draft").sample)
                .build(&k)
                .key("style-sample"),
        )
        .child(
            row()
                .gap(8.0)
                .child(ui::button(t, "style-add-sample", "Add sample", |app, _| add_sample(app)))
                .child(ui::button(t, "style-use-docs", "Learn from my documents", |app, _| use_documents(app)))
                .child(
                    text(match d.samples.len() {
                        0 => "No samples yet".to_string(),
                        n => format!("{n} sample{}, {words} words", if n == 1 { "" } else { "s" }),
                    })
                    .key("style-sample-count")
                    .font(ui::SMALL)
                    .color(t.text3)
                    .pl(4.0),
                ),
        );
    if measured {
        card = card
            .child(text("2. What it sounds like").font(ui::LABEL).color(t.text1).pt(6.0))
            .child(trait_bars(t, &d.traits))
            .child(
                TextArea::new(&d.voice)
                    .label("Voice")
                    .rows(2)
                    .return_inserts_newline(true)
                    .on_edit(|app: &mut App| &mut app.styles.draft.as_mut().expect("draft").voice)
                    .build(&k)
                    .key("style-voice"),
            )
            .child(text("Rules").font(ui::SMALL).color(t.text2))
            .child(item_list(t, "style-rules", &d.rules, false))
            .child(
                TextInput::new(&d.rule)
                    .placeholder("Add a rule, then press Enter")
                    .label("Add a rule")
                    .on_edit(|app: &mut App| &mut app.styles.draft.as_mut().expect("draft").rule)
                    .on_submit(|app: &mut App, _| push_item(app, false))
                    .build(&k)
                    .key("style-rule"),
            )
            .child(text("Avoid").font(ui::SMALL).color(t.text2))
            .child(item_list(t, "style-avoid", &d.avoid, true))
            .child(
                TextInput::new(&d.avoid_field)
                    .placeholder("Add something to avoid, then press Enter")
                    .label("Add something to avoid")
                    .on_edit(|app: &mut App| &mut app.styles.draft.as_mut().expect("draft").avoid_field)
                    .on_submit(|app: &mut App, _| push_item(app, true))
                    .build(&k)
                    .key("style-avoid-field"),
            )
            .child(text("3. Name it").font(ui::LABEL).color(t.text1).pt(6.0))
            .child(
                TextInput::new(&d.name)
                    .placeholder("My essay voice")
                    .label("Style name")
                    .on_edit(|app: &mut App| &mut app.styles.draft.as_mut().expect("draft").name)
                    .build(&k)
                    .key("style-name"),
            );
    }
    card.child(
        row()
            .gap(8.0)
            .child(ui::button(t, "style-cancel", "Cancel", |app, _| app.styles.draft = None))
            .child(el().grow(1.0))
            .children(measured.then(|| ui::button(t, "style-save", "Save", |app, _| save(app, false))))
            .children(measured.then(|| ui::primary(t, "style-save-use", "Save and use", |app, _| save(app, true)))),
    )
}

fn style_row(app: &App, s: &WritingStyle) -> El {
    let t = &app.theme;
    let (on, use_id, edit, copy, gone) = (s.active, s.id.clone(), s.clone(), s.id.clone(), s.id.clone());
    row()
        .key(format!("style-{}", s.id))
        .role("listitem")
        .label(s.name.clone())
        .w_full()
        .padding(14.0)
        .gap(10.0)
        .center_y()
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(text(s.name.clone()).font(ui::LABEL).color(t.text1).truncate())
                .child(
                    text(s.profile["voice"].as_str().unwrap_or("No voice yet").to_string())
                        .font(ui::SMALL)
                        .color(t.text3)
                        .truncate(),
                ),
        )
        .child(
            row()
                .key(format!("style-use-{}", s.id))
                .role("switch")
                .label("Use this style")
                .checked(on)
                .focusable(true)
                .gap(8.0)
                .center_y()
                .pressable_app(move |app: &mut App| {
                    let id = use_id.clone();
                    change(app, move |ctx| {
                        ctx.block(workspace::set_active_style(&ctx.pool, (!on).then_some(id.as_str())))
                            .map_err(|e| e.to_string())
                    })
                })
                .child(text(if on { "In use" } else { "Use" }).font(ui::SMALL).color(t.text3))
                .child(ui::switch(t, on)),
        )
        .child(ui::icon_button(
            t,
            &format!("style-edit-{}", s.id),
            &crate::icons::PEN,
            "Tune this style",
            move |app, _| app.styles.draft = Some(Draft::from_style(&edit)),
        ))
        .child(ui::icon_button(
            t,
            &format!("style-copy-{}", s.id),
            &crate::icons::FILE_TEXT,
            "Copy this style",
            move |app, _| {
                let id = copy.clone();
                change(app, move |ctx| {
                    ctx.block(workspace::copy_style(&ctx.pool, &id, "")).map(drop).map_err(|e| e.to_string())
                })
            },
        ))
        .child(ui::icon_button(
            t,
            &format!("style-delete-{}", s.id),
            &crate::icons::TRASH,
            "Delete this style",
            move |app, _| {
                let id = gone.clone();
                change(app, move |ctx| ctx.block(workspace::delete_style(&ctx.pool, &id)).map_err(|e| e.to_string()))
            },
        ))
}

pub fn section(app: &App) -> El {
    let t = &app.theme;
    let mut body = col().key("writing-styles").w_full().gap(12.0).child(
        row()
            .w_full()
            .center_y()
            .gap(10.0)
            .child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(2.0)
                    .child(text("Writing styles").font(ui::HEADING).color(t.text1))
                    .child(text("The style in use shapes everything the assistant writes. Agents connected over MCP can read and tune these too.").font(ui::SMALL).color(t.text3).wrap()),
            )
            .children(app.styles.draft.is_none().then(|| {
                ui::primary(t, "style-new", "Find my style", |app, _: &mut Tx| app.styles.draft = Some(Draft::default()))
            })),
    );
    if let Some(d) = &app.styles.draft {
        body = body.child(editor(app, d));
    }
    let mut list = col()
        .key("style-list")
        .role("list")
        .label("Writing styles")
        .w_full()
        .radius(8.0)
        .border(1.0, t.border)
        .clip_rounded(8.0);
    if app.styles.list.is_empty() {
        list = list.child(
            text("No styles yet. Find yours from a few paragraphs you wrote.")
                .font(ui::SMALL)
                .color(t.text3)
                .padding(14.0),
        );
    }
    for (i, s) in app.styles.list.iter().enumerate() {
        if i > 0 {
            list = list.child(el().h(1.0).w_full().fill(t.border).a11y_hidden());
        }
        list = list.child(style_row(app, s));
    }
    body.child(list)
}
