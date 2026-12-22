//! Setting up a model provider, step by step, in a modal titled with the provider: connect
//! it (sign in, or a key from its key page, or an address for your own server), pick the
//! model, then review and finish. The same modal tunes a provider already added. Keys go
//! to the system keychain and are never shown again.

use quill_core::providers::{self, NewProvider, Protocol, ProviderPatch, Vendor};
use quill_core::{documents, secrets};
use rune::{Color, El, TextEdit, Tx, col, el, row, text};
use rune_kit::{Kit, TextInput};

use crate::app::App;
use crate::settings::{PRESETS, SignIn};
use crate::theme::Theme;
use crate::ui::{self, Pressable};

#[derive(Clone, Debug, PartialEq)]
pub enum Source {
    Preset(&'static str),
    Custom,
    Existing(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Connect,
    Model,
    Review,
}

const STEPS: [(Step, &str); 3] = [(Step::Connect, "Connect"), (Step::Model, "Model"), (Step::Review, "Review")];

pub struct Flow {
    pub source: Source,
    pub step: Step,
    pub name: TextEdit,
    pub url: TextEdit,
    pub model: TextEdit,
    pub key: TextEdit,
    pub show_key: bool,
    pub use_it: bool,
    pub busy: bool,
}

/// Where each preset hands out keys.
fn key_page(preset: &str) -> Option<&'static str> {
    match preset {
        "openai" => Some("https://platform.openai.com/api-keys"),
        "groq" => Some("https://console.groq.com/keys"),
        "openrouter" => Some("https://openrouter.ai/keys"),
        "deepseek" => Some("https://platform.deepseek.com/api_keys"),
        "mistral" => Some("https://console.mistral.ai/api-keys"),
        "puter" => Some("https://puter.com"),
        _ => None,
    }
}

fn blurb(preset: &str) -> &'static str {
    match preset {
        "openai" => "GPT models from OpenAI, billed to your OpenAI account.",
        "groq" => "Open models served fast on Groq's hardware.",
        "openrouter" => "One account for hundreds of models from every lab.",
        "deepseek" => "DeepSeek's chat and reasoning models.",
        "mistral" => "Mistral's models, hosted in Europe.",
        "puter" => "Many models through your Puter account, with no key to manage.",
        _ => "Any server that speaks the OpenAI chat format, such as LM Studio or vLLM.",
    }
}

fn preset(
    key: &str,
) -> Option<&'static (&'static str, &'static str, &'static str, &'static str, &'static [&'static str])> {
    PRESETS.iter().find(|p| p.0 == key)
}

pub fn start(app: &mut App, key: &'static str) {
    let Some(&(_, label, url, model, _)) = preset(key) else { return };
    let existing = app.settings.providers.iter().find(|(p, _)| same_url(&p.base_url, url)).map(|(p, _)| p.id.clone());
    if let Some(id) = existing {
        return edit(app, &id);
    }
    app.settings.flow = Some(Flow {
        source: Source::Preset(key),
        step: Step::Connect,
        name: TextEdit::new(label),
        url: TextEdit::new(url),
        model: TextEdit::new(model),
        key: TextEdit::new(""),
        show_key: false,
        use_it: true,
        busy: false,
    });
}

pub fn start_custom(app: &mut App) {
    app.settings.flow = Some(Flow {
        source: Source::Custom,
        step: Step::Connect,
        name: TextEdit::new(""),
        url: TextEdit::new(""),
        model: TextEdit::new(""),
        key: TextEdit::new(""),
        show_key: false,
        use_it: true,
        busy: false,
    });
}

pub fn edit(app: &mut App, id: &str) {
    let Some((p, _)) = app.settings.providers.iter().find(|(p, _)| p.id == id).cloned() else { return };
    app.settings.flow = Some(Flow {
        source: Source::Existing(p.id.clone()),
        step: Step::Connect,
        name: TextEdit::new(&p.label),
        url: TextEdit::new(&p.base_url),
        model: TextEdit::new(&p.default_model),
        key: TextEdit::new(""),
        show_key: false,
        use_it: true,
        busy: false,
    });
}

fn same_url(a: &str, b: &str) -> bool {
    a.trim_end_matches('/') == b.trim_end_matches('/')
}

fn close(app: &mut App) {
    app.settings.flow = None;
}

fn preset_key(f: &Flow, app: &App) -> Option<&'static str> {
    match &f.source {
        Source::Preset(k) => Some(k),
        Source::Existing(id) => app
            .settings
            .providers
            .iter()
            .find(|(p, _)| &p.id == id)
            .and_then(|(p, _)| PRESETS.iter().find(|q| same_url(&p.base_url, q.2)).map(|q| q.0)),
        Source::Custom => None,
    }
}

fn is_openrouter(f: &Flow, app: &App) -> bool {
    preset_key(f, app) == Some("openrouter")
}

fn has_key(f: &Flow, app: &App) -> bool {
    match &f.source {
        Source::Existing(id) => app.settings.providers.iter().any(|(p, k)| &p.id == id && *k),
        _ => false,
    }
}

fn next(app: &mut App) {
    let Some(f) = app.settings.flow.as_mut() else { return };
    match f.step {
        Step::Connect => {
            if f.source == Source::Custom && (f.name.text.trim().is_empty() || f.url.text.trim().is_empty()) {
                app.toast("Give it a name and its address first", true);
                return;
            }
            f.step = Step::Model;
        }
        Step::Model => {
            if f.model.text.trim().is_empty() {
                app.toast("Choose a model, or type its ID", true);
                return;
            }
            f.step = Step::Review;
        }
        Step::Review => finish(app),
    }
}

fn back(app: &mut App) {
    if let Some(f) = app.settings.flow.as_mut() {
        f.step = match f.step {
            Step::Review => Step::Model,
            _ => Step::Connect,
        };
    }
}

/// Saves what the setup gathered: the provider (reusing a saved one with the same address),
/// its model, its key if one was given, and makes it the assistant's provider if asked.
fn finish(app: &mut App) {
    let Some(f) = app.settings.flow.as_mut() else { return };
    f.busy = true;
    let (source, name, url, model, key, use_it) = (
        f.source.clone(),
        f.name.text.trim().to_string(),
        f.url.text.trim().to_string(),
        f.model.text.trim().to_string(),
        f.key.text.trim().to_string(),
        f.use_it,
    );
    app.run(move |ctx| {
        let done = (|| -> Result<(providers::Provider, Option<String>), String> {
            let list = ctx.block(providers::list(&ctx.pool)).map_err(|e| e.to_string())?;
            let id = match &source {
                Source::Existing(id) => id.clone(),
                _ => match list.iter().find(|p| same_url(&p.base_url, &url)) {
                    Some(p) => p.id.clone(),
                    None => {
                        let models = match &source {
                            Source::Preset(k) => preset(k).map(|p| p.4.iter().map(|m| m.to_string()).collect()),
                            _ => None,
                        };
                        let input = NewProvider {
                            id: documents::slugify(&name),
                            label: Some(name.clone()),
                            vendor: Some(Vendor::Compatible),
                            protocol: Some(Protocol::OpenaiChat),
                            base_url: Some(url.clone()),
                            default_model: Some(model.clone()),
                            models,
                            ..Default::default()
                        };
                        ctx.block(providers::create(&ctx.pool, input)).map_err(|e| e.to_string())?.id
                    }
                },
            };
            let patch = ProviderPatch { id: id.clone(), default_model: Some(model.clone()), ..Default::default() };
            let mut provider = ctx.block(providers::update(&ctx.pool, patch)).map_err(|e| e.to_string())?;
            let key_error = if key.is_empty() {
                None
            } else {
                ctx.block(secrets::set(&ctx.pool, &id, &key))
                    .and_then(|_| ctx.block(providers::mark_key_user_owned(&ctx.pool, &id)))
                    .err()
                    .map(|e| e.to_string())
            };
            if use_it {
                provider = ctx.block(providers::set_active(&ctx.pool, &id)).map_err(|e| e.to_string())?;
            }
            Ok((provider, key_error))
        })();
        Box::new(move |app: &mut App| {
            match done {
                Ok((p, key_error)) => {
                    if p.is_active {
                        app.assistant.provider = Some(p.clone());
                    }
                    app.settings.flow = None;
                    match key_error {
                        Some(e) => {
                            app.toast(format!("{} is set up, but its key could not be saved: {e}", p.label), true)
                        }
                        None => app.toast(format!("{} is ready", p.label), false),
                    }
                }
                Err(e) => {
                    if let Some(f) = app.settings.flow.as_mut() {
                        f.busy = false;
                    }
                    app.toast(format!("Could not set it up: {e}"), true);
                }
            }
            crate::settings::reload(app);
        })
    });
}

/// After an OpenRouter sign-in from the setup, carries on to the model with the provider it made.
pub fn signed_in(app: &mut App, provider: &providers::Provider) {
    if let Some(f) = app.settings.flow.as_mut()
        && matches!(&f.source, Source::Preset("openrouter"))
            | matches!(&f.source, Source::Existing(id) if *id == provider.id)
    {
        f.source = Source::Existing(provider.id.clone());
        f.model = TextEdit::new(&provider.default_model);
        f.step = Step::Model;
    }
}

/// Removes a provider and its stored key. When it was the assistant's provider, the next one
/// takes over.
pub fn remove(app: &mut App, id: String) {
    app.settings.removing = None;
    let label =
        app.settings.providers.iter().find(|(p, _)| p.id == id).map(|(p, _)| p.label.clone()).unwrap_or_default();
    app.run(move |ctx| {
        let done = (|| -> Result<Option<providers::Provider>, String> {
            let was_active = ctx.block(providers::get(&ctx.pool, &id)).map(|p| p.is_active).unwrap_or(false);
            let _ = ctx.block(secrets::delete(&ctx.pool, &id));
            ctx.block(providers::delete(&ctx.pool, &id)).map_err(|e| e.to_string())?;
            if !was_active {
                return Ok(None);
            }
            let rest = ctx.block(providers::list(&ctx.pool)).map_err(|e| e.to_string())?;
            match rest.first() {
                Some(p) => ctx.block(providers::set_active(&ctx.pool, &p.id)).map(Some).map_err(|e| e.to_string()),
                None => Ok(None),
            }
        })();
        Box::new(move |app: &mut App| {
            match done {
                Ok(next) => {
                    let removed_active = app.assistant.provider.as_ref().is_some_and(|p| p.label == label);
                    if let Some(p) = &next {
                        app.assistant.provider = Some(p.clone());
                        app.toast(format!("{label} is removed. {} is the assistant's provider now.", p.label), false);
                    } else {
                        if removed_active {
                            app.assistant.provider = None;
                        }
                        app.toast(format!("{label} is removed, with its key"), false);
                    }
                }
                Err(e) => app.toast(format!("Could not remove {label}: {e}"), true),
            }
            crate::settings::reload(app);
        })
    });
}

fn steps(t: &Theme, at: Step) -> El {
    let mut bar = row().key("provider-flow-steps").role("list").label("Steps").w_full().gap(8.0).center_y();
    let index = STEPS.iter().position(|(s, _)| *s == at).unwrap_or(0);
    for (i, (_, name)) in STEPS.iter().enumerate() {
        let (done, now) = (i < index, i == index);
        if i > 0 {
            bar = bar.child(
                el().grow(1.0).h(2.0).radius(1.0).fill(if i <= index { t.accent } else { t.border }).a11y_hidden(),
            );
        }
        bar = bar.child(
            row()
                .role("listitem")
                .label(format!(
                    "Step {} of 3: {name}{}",
                    i + 1,
                    if now {
                        ", current"
                    } else if done {
                        ", done"
                    } else {
                        ""
                    }
                ))
                .gap(8.0)
                .center_y()
                .child(
                    row()
                        .size(24.0, 24.0)
                        .center()
                        .radius(12.0)
                        .fill(if done || now { t.accent } else { t.hover })
                        .a11y_hidden()
                        .child(if done {
                            rune::icon(&crate::icons::CHECK, 13.0).color(t.on_accent)
                        } else {
                            text((i + 1).to_string()).font(ui::SMALL).color(if now { t.on_accent } else { t.text3 })
                        }),
                )
                .child(text(*name).font(ui::LABEL).color(if now { t.text1 } else { t.text3 }).a11y_hidden()),
        );
    }
    bar
}

fn field(
    k: &Kit,
    edit: &TextEdit,
    key: &str,
    label: &str,
    placeholder: &str,
    get: fn(&mut App) -> &mut TextEdit,
) -> El {
    col()
        .w_full()
        .gap(6.0)
        .child(text(label.to_string()).font(ui::SMALL).color(Color::TRANSPARENT).h(0.0).a11y_hidden())
        .child(TextInput::new(edit).label(label).placeholder(placeholder).width(None).on_edit(get).build(k).key(key))
}

fn labelled(t: &Theme, label: &str, body: El) -> El {
    col().w_full().gap(6.0).child(text(label.to_string()).font(ui::LABEL).color(t.text1)).child(body)
}

fn key_field(app: &App, f: &Flow, k: &Kit) -> El {
    let t = &app.theme;
    let mut input = TextInput::new(&f.key)
        .label("Key")
        .placeholder(if has_key(f, app) {
            "A key is stored. Paste a new one to replace it."
        } else {
            "Paste the key here"
        })
        .width(None)
        .on_edit(|app: &mut App| &mut app.settings.flow.as_mut().expect("flow").key);
    if !f.show_key {
        input = input.secure();
    }
    row()
        .w_full()
        .gap(8.0)
        .center_y()
        .child(col().grow(1.0).min_w(0.0).child(input.build(k).key("provider-flow-key")))
        .child(ui::button(t, "provider-flow-key-show", if f.show_key { "Hide" } else { "Show" }, |app, _| {
            if let Some(f) = app.settings.flow.as_mut() {
                f.show_key = !f.show_key;
            }
        }))
}

fn connect_step(app: &App, f: &Flow, k: &Kit) -> El {
    let t = &app.theme;
    let preset = preset_key(f, app);
    let mut body = col().w_full().gap(16.0);
    if f.source == Source::Custom {
        body = body
            .child(
                text("Point kahku at any server that speaks the OpenAI chat format.")
                    .font(ui::BODY)
                    .color(t.text2)
                    .wrap(),
            )
            .child(labelled(
                t,
                "Name",
                field(k, &f.name, "provider-flow-name", "Name", "My server", |a| {
                    &mut a.settings.flow.as_mut().expect("flow").name
                }),
            ))
            .child(labelled(
                t,
                "Address",
                field(k, &f.url, "provider-flow-url", "Address", "http://127.0.0.1:1234/v1", |a| {
                    &mut a.settings.flow.as_mut().expect("flow").url
                }),
            ))
            .child(labelled(t, "Key (if it needs one)", key_field(app, f, k)));
        return body;
    }
    if is_openrouter(f, app) {
        let label = match app.settings.openrouter {
            SignIn::Idle => t!("assistant.openrouter.connect"),
            SignIn::Waiting => t!("assistant.openrouter.waiting"),
            SignIn::Failed => t!("assistant.openrouter.retry"),
        };
        let waiting = app.settings.openrouter == SignIn::Waiting;
        body = body.child(
            col()
                .w_full()
                .gap(10.0)
                .padding(16.0)
                .radius(10.0)
                .fill(t.hover)
                .child(text("Sign in with OpenRouter").font(ui::LABEL).color(t.text1))
                .child(text("Your browser opens OpenRouter. Approve kahku there and the key comes back here, straight into the keychain.").font(ui::SMALL).color(t.text2).wrap())
                .child(row().gap(10.0).center_y().child(if waiting {
                    ui::button(t, "openrouter-connect", label, |_, _| {})
                } else {
                    ui::primary(t, "openrouter-connect", label, |app, _| crate::settings::connect_openrouter(app))
                }).children(waiting.then(|| text("Finish in your browser, then come back.").font(ui::SMALL).color(t.text3)))),
        )
        .child(text("Or paste a key from openrouter.ai/keys:").font(ui::SMALL).color(t.text3));
    } else if let Some(page) = preset.and_then(key_page) {
        let link = page.to_string();
        body = body
            .child(
                row()
                    .w_full()
                    .gap(12.0)
                    .center_y()
                    .padding(14.0)
                    .radius(10.0)
                    .fill(t.hover)
                    .child(
                        col()
                            .grow(1.0)
                            .min_w(0.0)
                            .gap(2.0)
                            .child(text("1. Create a key").font(ui::LABEL).color(t.text1))
                            .child(
                                text(page.trim_start_matches("https://").to_string())
                                    .font(ui::SMALL)
                                    .color(t.text3)
                                    .wrap_anywhere(),
                            ),
                    )
                    .child(ui::button(t, "provider-flow-key-page", "Open the key page", move |app, tx: &mut Tx| {
                        if let Err(e) = tx.open_url(&link) {
                            app.toast(format!("Could not open the page: {e}"), true);
                        }
                    })),
            )
            .child(
                text("2. Paste it below. It goes to the system keychain and is never shown again.")
                    .font(ui::SMALL)
                    .color(t.text2)
                    .wrap(),
            );
    }
    let stored = match &f.source {
        Source::Existing(id) if has_key(f, app) => {
            let id = id.clone();
            Some(ui::button(t, "provider-flow-remove-key", "Remove the stored key", move |app, _| {
                crate::settings::remove_key(app, id.clone());
                app.toast("The key is removed from the keychain", false);
            }))
        }
        _ => None,
    };
    body.child(key_field(app, f, k)).children(stored).child(
        text(if has_key(f, app) {
            "A key is already stored. Leave this empty to keep it."
        } else {
            "No key yet? You can finish now and add it later."
        })
        .font(ui::SMALL)
        .color(t.text3),
    )
}

fn model_step(app: &App, f: &Flow, k: &Kit) -> El {
    let t = &app.theme;
    let mut options: Vec<String> = Vec::new();
    if let Some(p) = preset_key(f, app).and_then(preset) {
        options.push(p.3.to_string());
        options.extend(p.4.iter().map(|m| m.to_string()));
    }
    if let Source::Existing(id) = &f.source
        && let Some((p, _)) = app.settings.providers.iter().find(|(p, _)| &p.id == id)
    {
        options.extend(p.models.iter().cloned());
        if !p.default_model.is_empty() {
            options.insert(0, p.default_model.clone());
        }
    }
    let mut seen = std::collections::HashSet::new();
    options.retain(|m| seen.insert(m.clone()));
    let chosen = f.model.text.trim().to_string();
    let mut list = col().key("provider-flow-models").role("radiogroup").label("Model").w_full().gap(6.0);
    for (i, m) in options.iter().take(8).enumerate() {
        let on = *m == chosen;
        let pick = m.clone();
        list = list.child(
            row()
                .key(format!("provider-flow-model-{i}"))
                .role("radio")
                .label(m.clone())
                .checked(on)
                .focusable(true)
                .w_full()
                .h(40.0)
                .px(12.0)
                .gap(10.0)
                .center_y()
                .radius(8.0)
                .border(1.0, if on { t.accent } else { t.border })
                .hover(t.hover)
                .focus_ring(2.0, 1.0, t.focus)
                .pressable_app(move |app: &mut App| {
                    if let Some(f) = app.settings.flow.as_mut() {
                        f.model = TextEdit::new(&pick);
                    }
                })
                .child(ui::radio(t, on))
                .child(text(m.clone()).font(ui::MONO).color(t.text1).truncate().a11y_hidden()),
        );
    }
    col()
        .w_full()
        .gap(14.0)
        .child(
            text("The model the assistant asks for by default. You can change it any time.")
                .font(ui::BODY)
                .color(t.text2)
                .wrap(),
        )
        .children((!options.is_empty()).then_some(list))
        .child(labelled(
            t,
            if options.is_empty() { "Model ID" } else { "Or type any model ID" },
            field(k, &f.model, "provider-flow-model", "Model ID", "e.g. gpt-4o-mini", |a| {
                &mut a.settings.flow.as_mut().expect("flow").model
            }),
        ))
}

fn review_step(app: &App, f: &Flow) -> El {
    let t = &app.theme;
    let key = if !f.key.text.trim().is_empty() {
        "Will be saved to the keychain"
    } else if has_key(f, app) {
        "Stored in the keychain"
    } else {
        "None yet (add it later from this provider)"
    };
    let line = |label: &str, value: String| {
        row()
            .w_full()
            .gap(12.0)
            .py(10.0)
            .border_sides([0.0, 0.0, 1.0, 0.0], t.border)
            .child(text(label.to_string()).font(ui::SMALL).color(t.text3).w(90.0))
            .child(text(value).font(ui::LABEL).color(t.text1).wrap_anywhere().grow(1.0).min_w(0.0))
    };
    col()
        .key("provider-flow-review")
        .w_full()
        .gap(4.0)
        .child(line("Provider", f.name.text.trim().to_string()))
        .child(line("Address", f.url.text.trim().to_string()))
        .child(line("Model", f.model.text.trim().to_string()))
        .child(line("Key", key.to_string()))
        .child(
            row()
                .key("provider-flow-use")
                .role("switch")
                .label("Use it for the assistant")
                .checked(f.use_it)
                .focusable(true)
                .pt(14.0)
                .gap(10.0)
                .center_y()
                .pressable_app(|app: &mut App| {
                    if let Some(f) = app.settings.flow.as_mut() {
                        f.use_it = !f.use_it;
                    }
                })
                .child(ui::switch(t, f.use_it))
                .child(text("Use it for the assistant").font(ui::LABEL).color(t.text1)),
        )
}

pub fn view(app: &App) -> Option<El> {
    let f = app.settings.flow.as_ref()?;
    let t = &app.theme;
    let k = Kit::neutral(t.dark).with_fill_fields(true);
    let preset = preset_key(f, app);
    let name =
        if f.name.text.trim().is_empty() { "Your own server".to_string() } else { f.name.text.trim().to_string() };
    let subtitle = match &f.source {
        Source::Existing(_) => "Change its key or model.".to_string(),
        _ => blurb(preset.unwrap_or("")).to_string(),
    };
    let body = match f.step {
        Step::Connect => connect_step(app, f, &k),
        Step::Model => model_step(app, f, &k),
        Step::Review => review_step(app, f),
    };
    let last = f.step == Step::Review;
    let footer = row()
        .w_full()
        .gap(8.0)
        .center_y()
        .pt(8.0)
        .children((f.step != Step::Connect).then(|| ui::button(t, "provider-flow-back", "Back", |app, _| back(app))))
        .child(el().grow(1.0))
        .child(ui::button(t, "provider-flow-cancel", "Cancel", |app, _| close(app)))
        .child(if f.busy {
            ui::button(t, "provider-flow-next", "Saving…", |_, _| {})
        } else {
            ui::primary(t, "provider-flow-next", if last { "Finish" } else { "Continue" }, |app, _| next(app))
        });
    let panel = col()
        .key("provider-flow")
        .role("dialog")
        .label(format!("Set up {name}"))
        .w_full()
        .max_w(560.0)
        .max_h(700.0)
        .radius(14.0)
        .fill(t.main)
        .border(1.0, t.border_strong)
        .shadow(8.0, 32.0, Color::BLACK.alpha(if t.dark { 0.5 } else { 0.18 }))
        .clip_rounded(14.0)
        .modal(true, close)
        .child(
            col()
                .w_full()
                .padding(24.0)
                .gap(18.0)
                .scroll(rune::ScrollSpec { stick_bottom: false })
                .child(
                    row()
                        .w_full()
                        .gap(14.0)
                        .center_y()
                        .child(crate::brands::mark(
                            t,
                            preset.or_else(|| crate::brands::which(&f.url.text)),
                            &name,
                            44.0,
                        ))
                        .child(
                            col()
                                .grow(1.0)
                                .min_w(0.0)
                                .gap(2.0)
                                .child(
                                    text(name.clone())
                                        .key("provider-flow-title")
                                        .role("heading")
                                        .font(ui::HEADING)
                                        .color(t.text1)
                                        .truncate(),
                                )
                                .child(text(subtitle).font(ui::SMALL).color(t.text3).wrap()),
                        )
                        .child(ui::icon_button(t, "provider-flow-close", &crate::icons::X, "Close", |app, _| {
                            close(app)
                        })),
                )
                .child(steps(t, f.step))
                .child(body)
                .child(footer),
        );
    Some(
        col()
            .key("provider-flow-scrim")
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .padding(16.0)
            .center()
            .fill(t.scrim)
            .child(panel),
    )
}
