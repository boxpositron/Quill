use crate::ui::Pressable;
use quill_core::account;
use quill_core::cli_tools::{self, DetectedTool};
use quill_core::providers::{self, NewProvider, Protocol, ProviderPatch, Vendor};
use rune::{El, Tx, col, el, row, text};

use crate::app::App;
use crate::backend::Ctx;
use crate::settings;
use crate::theme::Theme;
use crate::ui;

#[derive(Default)]
pub struct Onboarding {
    pub open: bool,
    pub step: usize,
    pub error: Option<String>,
    pub thinking: String,
    pub writing: String,
    pub completed: bool,
    /// The key form: open, the provider it files under (an id, or `preset:<key>`), the
    /// key typed, saved, and why it was not.
    pub key_open: bool,
    pub key_provider: String,
    pub key: rune::TextEdit,
    pub key_saved: bool,
    pub key_saving: bool,
    pub key_error: Option<String>,
    /// A local tool being made the provider: Continue reads "Connecting…" meanwhile.
    pub adopting: bool,
}

pub fn load_now(app: &mut App, ctx: &Ctx) {
    let count = app.library.docs.len() as i64 + app.library.trashed.len() as i64;
    let state = ctx.block(async {
        account::reconcile_onboarding_completed(&ctx.pool, count).await?;
        account::onboarding_value(&ctx.pool, "completed", "false").await
    });
    app.onboarding.open = state.is_ok_and(|v| v != "true");
}

fn next(app: &mut App, tx: &mut Tx) {
    tx.instant();
    app.onboarding.step = (app.onboarding.step + 1).min(3);
    app.onboarding.error = None;
    match app.onboarding.step {
        1 => settings::open_quietly(app),
        2 if app.local_tools.is_none() => detect(app),
        3 => {
            let (thinking, writing) = app
                .settings
                .providers
                .iter()
                .find(|(p, _)| p.is_active)
                .map(|(p, _)| (p.thinking_model.clone(), p.writing_model.clone()))
                .unwrap_or_default();
            app.onboarding.thinking = thinking;
            app.onboarding.writing = writing;
        }
        _ => {}
    }
}

fn back(app: &mut App, tx: &mut Tx) {
    tx.instant();
    app.onboarding.step = app.onboarding.step.saturating_sub(1);
}

/// Looks for CLIs and local servers on this machine. Only the app itself scans: the scan
/// runs installed tools, so tests set `App::local_tools` instead.
pub(crate) fn detect(app: &App) {
    if !app.automatic {
        return;
    }
    app.run(|ctx| {
        let tools = ctx.block(cli_tools::detect());
        Box::new(move |app: &mut App| app.local_tools = Some(tools))
    });
}

/// The web app's `adoptTool`: a CLI becomes a `cli` provider whose address is
/// its exec prefix, a local server an OpenAI-compatible one; either way the
/// tool's own model namespace is the default, and it becomes the active one.
pub(crate) fn adopt(app: &mut App, tool: DetectedTool) {
    if tool.exec.is_empty() && tool.models.is_empty() {
        return;
    }
    let models = if tool.models.is_empty() { vec![tool.id.clone()] } else { tool.models.clone() };
    let model =
        models.iter().find(|m| m.starts_with(&format!("{}/", tool.id))).cloned().unwrap_or_else(|| models[0].clone());
    let (protocol, base_url) = if tool.exec.is_empty() {
        (Protocol::OpenaiChat, tool.base_url.clone())
    } else {
        (Protocol::Cli, tool.exec.clone())
    };
    let label = tool.label.clone();
    app.onboarding.adopting = true;
    app.onboarding.error = None;
    app.run(move |ctx| {
        let done = ctx.block(async {
            let exists = providers::get(&ctx.pool, &tool.id).await.is_ok();
            if exists {
                providers::update(
                    &ctx.pool,
                    ProviderPatch {
                        id: tool.id.clone(),
                        label: Some(tool.label.clone()),
                        protocol: Some(protocol),
                        base_url: Some(base_url.clone()),
                        default_model: Some(model.clone()),
                        models: Some(models.clone()),
                        ..Default::default()
                    },
                )
                .await?;
            } else {
                providers::create(
                    &ctx.pool,
                    NewProvider {
                        id: tool.id.clone(),
                        label: Some(tool.label.clone()),
                        vendor: Some(Vendor::Compatible),
                        protocol: Some(protocol),
                        base_url: Some(base_url.clone()),
                        default_model: Some(model.clone()),
                        models: Some(models.clone()),
                        ..Default::default()
                    },
                )
                .await?;
            }
            providers::set_active(&ctx.pool, &tool.id).await
        });
        Box::new(move |app: &mut App| {
            app.onboarding.adopting = false;
            match done {
                Ok(p) => {
                    app.assistant.provider = Some(p.clone());
                    settings::open_quietly(app);
                }
                Err(_) => {
                    app.onboarding.error =
                        Some(format!("Could not connect to {label}. Start the server and try again."))
                }
            }
        })
    });
}

fn finish(app: &mut App, save_roles: bool, tx: &mut Tx) {
    tx.instant();
    app.onboarding.open = false;
    let active = app.settings.providers.iter().find(|(p, _)| p.is_active).map(|(p, _)| p.clone());
    let (thinking, writing) = (app.onboarding.thinking.clone(), app.onboarding.writing.clone());
    app.run(move |ctx| {
        let done = ctx.block(async {
            if let (true, Some(p)) = (save_roles, active)
                && (p.thinking_model != thinking || p.writing_model != writing)
            {
                let patch = ProviderPatch {
                    id: p.id.clone(),
                    thinking_model: Some(thinking),
                    writing_model: Some(writing),
                    ..Default::default()
                };
                providers::update(&ctx.pool, patch).await?;
            }
            account::set_onboarding_value(&ctx.pool, "completed", "true").await
        });
        Box::new(move |app: &mut App| match done {
            Ok(()) => app.onboarding.completed = true,
            Err(e) => app.toast(format!("Could not save the setup: {e}"), true),
        })
    });
}

/// "Add an API key" and "Hide API key": the form opens on the active provider, else the
/// first saved one, else the first preset, as `keyProvider` starts.
fn toggle_key_form(app: &mut App) {
    if app.onboarding.key_open {
        app.onboarding.key_open = false;
        return;
    }
    let providers = &app.settings.providers;
    let first = providers.iter().find(|(p, _)| p.is_active).or(providers.first()).map(|(p, _)| p.id.clone());
    let provider = first.unwrap_or_else(|| format!("preset:{}", settings::PRESETS[0].0));
    open_key_form(app, &provider);
}

fn open_key_form(app: &mut App, provider: &str) {
    let ob = &mut app.onboarding;
    ob.key_open = true;
    ob.key_provider = provider.to_string();
    ob.key_saved = false;
    ob.key_error = None;
}

/// `saveKey` in OnboardingFlow.jsx: a preset becomes its provider row (made active, as
/// the web's `createProvider` makes it), then the key is stored for the chosen provider.
fn save_key(app: &mut App) {
    let secret = app.onboarding.key.text.trim().to_string();
    if secret.is_empty() {
        return;
    }
    let choice = app.onboarding.key_provider.clone();
    app.onboarding.key_error = None;
    app.onboarding.key_saving = true;
    app.run(move |ctx| {
        let done = (|| -> Result<(), String> {
            let id = match choice.strip_prefix("preset:") {
                Some(key) => {
                    let &(key, label, base_url, model, models) = settings::PRESETS
                        .iter()
                        .find(|p| p.0 == key)
                        .ok_or("Could not create that provider. Try another one.")?;
                    let input = quill_core::providers::NewProvider {
                        id: key.to_string(),
                        label: Some(label.to_string()),
                        vendor: Some(quill_core::providers::Vendor::Compatible),
                        protocol: Some(quill_core::providers::Protocol::OpenaiChat),
                        base_url: Some(base_url.to_string()),
                        default_model: Some(model.to_string()),
                        models: Some(models.iter().map(|m| m.to_string()).collect()),
                        ..Default::default()
                    };
                    let row = ctx
                        .block(quill_core::providers::create(&ctx.pool, input))
                        .map_err(|_| "Could not create that provider. Try another one.".to_string())?;
                    row.id
                }
                None => choice.clone(),
            };
            let stored = ctx
                .block(quill_core::secrets::set(&ctx.pool, &id, &secret))
                .and_then(|_| ctx.block(quill_core::providers::mark_key_user_owned(&ctx.pool, &id)))
                .and_then(|_| ctx.block(quill_core::providers::set_active(&ctx.pool, &id)).map(|_| ()));
            stored.map_err(|_| "That key was not accepted. Check it and try again.".to_string())
        })();
        Box::new(move |app: &mut App| {
            app.onboarding.key_saving = false;
            match done {
                Ok(()) => {
                    app.onboarding.key_saved = true;
                    app.onboarding.key.clear();
                }
                Err(e) => app.onboarding.key_error = Some(e),
            }
            settings::reload(app);
        })
    });
}

/// The OpenRouter and Puter rows and, when open, the key form.
fn hosted(app: &App, k: &rune_kit::Kit) -> El {
    let t = &app.theme;
    let ob = &app.onboarding;
    let connected = app.settings.providers.iter().any(|(p, key)| *key && p.base_url.contains("openrouter.ai"));
    let waiting = app.settings.openrouter == settings::SignIn::Waiting;
    let row_of = |title: &str, note: &str, actions: El| {
        row()
            .w_full()
            .gap(12.0)
            .center_y()
            .padding(12.0)
            .radius(6.0)
            .border(1.0, t.border)
            .child(
                col()
                    .grow(1.0)
                    .gap(2.0)
                    .child(text(title.to_string()).font(ui::LABEL).color(t.text1))
                    .child(text(note.to_string()).font(ui::SMALL).color(t.text3)),
            )
            .child(actions)
    };
    let connect_label = if waiting {
        "Waiting…"
    } else if connected {
        "Connected"
    } else {
        "Connect"
    };
    let connect = if waiting || connected {
        ui::button(t, "onboarding-openrouter-connect", connect_label, |_, _| {})
    } else {
        ui::button(t, "onboarding-openrouter-connect", connect_label, |app, _| settings::connect_openrouter(app))
    };
    let mut body = col()
        .gap(8.0)
        .child(row_of(
            "OpenRouter",
            "Hosted models on your own OpenRouter account",
            row().gap(6.0).child(connect).child(ui::button(t, "onboarding-openrouter-key", "Use a key", |app, _| {
                open_key_form(app, "preset:openrouter")
            })),
        ))
        .child(row_of(
            "Puter",
            "500+ models, billed to your Puter account",
            row()
                .gap(6.0)
                .child(ui::button(t, "onboarding-puter-token", "Token", |app, tx| {
                    if let Err(e) = tx.open_url("https://puter.com/dashboard#account") {
                        app.toast(format!("Could not open the Puter dashboard: {e}"), true);
                    }
                }))
                .child(ui::button(t, "onboarding-puter-use", "Use Puter", |app, _| open_key_form(app, "preset:puter"))),
        ));
    if !ob.key_open {
        if let Some(e) = &ob.key_error {
            body = body.child(ui::notice_error(t, e));
        }
        return body;
    }
    let mut choices =
        row().key("onboarding-provider").role("radiogroup").label("Provider").gap(4.0).flex_wrap().focus_group();
    let saved = app.settings.providers.iter().map(|(p, _)| (p.id.clone(), p.label.clone()));
    let presets = settings::PRESETS.iter().map(|p| (format!("preset:{}", p.0), p.1.to_string()));
    for (id, label) in saved.chain(presets) {
        let pick = id.clone();
        choices = choices.child(ui::toggle(
            t,
            &format!("onboarding-provider-{id}"),
            &label,
            &label,
            ob.key_provider == id,
            move |app, _| open_key_form(app, &pick),
        ));
    }
    let base_url = match ob.key_provider.strip_prefix("preset:") {
        Some(key) => settings::PRESETS.iter().find(|p| p.0 == key).map(|p| p.2.to_string()),
        None => app.settings.providers.iter().find(|(p, _)| p.id == ob.key_provider).map(|(p, _)| p.base_url.clone()),
    }
    .unwrap_or_default();
    let mut form =
        col().key("onboarding-keyform").gap(8.0).child(text("Provider").font(ui::LABEL).color(t.text2)).child(choices);
    if base_url.contains("openrouter.ai") {
        let label = if waiting {
            "Waiting for your browser…"
        } else if ob.key_saved || connected {
            "OpenRouter connected"
        } else {
            t!("connectors.connect_with_openrouter")
        };
        form = form
            .child(row().child(if waiting || ob.key_saved || connected {
                ui::button(t, "onboarding-openrouter-signin", label, |_, _| {})
            } else {
                ui::primary(t, "onboarding-openrouter-signin", label, |app, _| settings::connect_openrouter(app))
            }))
            .child(note_with_link(
                t,
                "OpenRouter keys need a signed-in account.",
                ("onboarding-openrouter-signup", "Create one first", "https://openrouter.ai/sign-up"),
                ".",
            ));
    }
    let puter = base_url.contains("api.puter.com/puterai/openai/v1");
    if puter {
        form = form.child(note_with_link(
            t,
            "Puter uses a personal auth token.",
            ("onboarding-puter-dashboard", "Create one in your dashboard", "https://puter.com/dashboard#account"),
            ". Your Puter account covers the model usage.",
        ));
    }
    form =
        form.child(text(if puter { "then paste the token" } else { "or paste a key" }).font(ui::SMALL).color(t.text3));
    let field = if puter { "Puter auth token" } else { "API key" };
    form = form.child(
        row()
            .gap(8.0)
            .center_y()
            .child(
                rune_kit::TextInput::new(&ob.key)
                    .secure()
                    .placeholder(if puter { "Puter auth token" } else { "sk-…" })
                    .label(field)
                    .width(Some(320.0))
                    .on_edit(|app: &mut App| &mut app.onboarding.key)
                    .on_submit(|app: &mut App, _| save_key(app))
                    .build(k)
                    .key("onboarding-key"),
            )
            .child(if ob.key_saving || ob.key.text.trim().is_empty() {
                ui::button(t, "onboarding-key-save", if ob.key_saving { "Saving…" } else { "Connect" }, |_, _| {})
            } else {
                ui::primary(t, "onboarding-key-save", if ob.key_saved { "Saved" } else { "Connect" }, |app, _| {
                    save_key(app)
                })
            }),
    );
    form = form.child(if ob.key_saved {
        text("Key saved. Continue to choose role models.")
            .key("onboarding-key-saved")
            .role("status")
            .font(ui::SMALL)
            .color(t.publish)
    } else if let Some(e) = &ob.key_error {
        ui::notice_error(t, e)
    } else {
        text("Stored in the local credential vault. It never goes into the document.").font(ui::SMALL).color(t.text3)
    });
    body = body.child(form);
    body
}

/// A note with a link button in it, as the web's `.onboarding-v2-keynote` holds one.
fn note_with_link(t: &Theme, before: &str, (key, label, url): (&str, &str, &'static str), after: &str) -> El {
    row()
        .gap(4.0)
        .center_y()
        .flex_wrap()
        .child(text(before.to_string()).font(ui::SMALL).color(t.text3))
        .child(ui::button(t, key, label, move |app, tx| {
            if let Err(e) = tx.open_url(url) {
                app.toast(format!("Could not open {url}: {e}"), true);
            }
        }))
        .child(text(after.to_string()).font(ui::SMALL).color(t.text3))
}

fn heading(t: &Theme, title: &str, lede: &str) -> El {
    col()
        .gap(8.0)
        .child(text(title.to_string()).font(ui::DISPLAY).color(t.text1))
        .child(text(lede.to_string()).font(ui::BODY).color(t.text2).wrap().max_w(560.0))
}

fn choice(t: &Theme, key: String, title: String, note: String, on: bool, press: impl Fn(&mut App) + 'static) -> El {
    row()
        .key(key)
        .role("radio")
        .label(title.clone())
        .checked(on)
        .focusable(true)
        .w_full()
        .px(14.0)
        .py(10.0)
        .gap(12.0)
        .center_y()
        .radius(8.0)
        .border(1.0, if on { t.accent } else { t.border })
        .hover(t.hover)
        .press_scale(0.985)
        .focus_ring(2.0, 1.0, t.focus)
        .pressable_app(press)
        .child(ui::radio(t, on))
        .child(
            col()
                .gap(2.0)
                .child(text(title).font(ui::LABEL).color(t.text1).a11y_hidden())
                .child(text(note).font(ui::SMALL).color(t.text3).a11y_hidden()),
        )
}

fn look(app: &App) -> El {
    let t = &app.theme;
    let s = app.settings.settings.as_ref();
    let current = if app.theme.dark {
        s.map(|s| s.theme.clone()).unwrap_or_else(|| "night".into())
    } else {
        s.map(|s| s.light_theme.clone()).unwrap_or_else(|| "light".into())
    };
    let mut list = col().key("onboarding-themes").role("radiogroup").label("Theme").gap(6.0).w_full().focus_group();
    // `themeFace` and `themeNote` in OnboardingFlow.jsx, light mode's included.
    let built_in: [(&str, &str, &str, bool); 3] = [
        ("night", "Moon", "Low light", true),
        ("light", "Sun", "Bright page", false),
        ("paper", "Paper", "Warm page", false),
    ];
    let saved = app.settings.themes.iter().map(|th| (th.theme_id.as_str(), th.name.as_str(), th.mode == "dark"));
    let all = built_in.iter().map(|&(id, name, _, dark)| (id, name, dark)).chain(saved);
    for (id, name, dark) in all {
        let note = if dark { "Low light" } else { "Bright page" };
        let on = current == id && app.theme.dark == dark;
        let pick = id.to_string();
        list = list.child(choice(t, format!("look-{id}"), name.to_string(), note.into(), on, move |app| {
            settings::choose_theme(app, pick.clone(), dark)
        }));
    }
    col()
        .w_full()
        .max_w(904.0)
        .gap(20.0)
        .child(heading(t, "Pick a Look", "You can change it any time in Settings."))
        .child(
            row()
                .gap(24.0)
                .w_full()
                .child(
                    col()
                        .h(380.0)
                        .grow(1.0)
                        .min_w(0.0)
                        .max_w(520.0)
                        .scroll(rune::ScrollSpec { stick_bottom: false })
                        .child(list),
                )
                .children((app.width >= 1000.0).then(|| preview(app))),
        )
        .child(row().child(ui::primary(t, "onboarding-continue", "Continue", next)))
}

/// `ThemePreview` in OnboardingFlow.jsx: a page in the chosen look, redrawn as it changes.
fn preview(app: &App) -> El {
    let t = &app.theme;
    let prose = ui::prose(app.writing.reading);
    col()
        .key("onboarding-preview")
        .a11y_hidden()
        .w(360.0)
        .gap(10.0)
        .padding(24.0)
        .radius(10.0)
        .fill(t.main)
        .border(1.0, t.border)
        .child(text("Chapter one").font(ui::SMALL).color(t.text3))
        .child(text("A quiet place").font(ui::HEADING).color(t.text1))
        .child(
            text(
                "It is a truth universally acknowledged, that a single man in possession of a good fortune must be in want of a wife.",
            )
            .font(prose)
            .color(t.prose)
            .wrap(),
        )
        .child(
            text(
                "However little known the feelings or views of such a man may be on his first entering a neighbourhood, this truth is so well fixed in the minds of the surrounding families.",
            )
            .font(prose)
            .color(t.text3)
            .wrap(),
        )
}

fn tools(app: &App) -> El {
    let t = &app.theme;
    let ob = &app.onboarding;
    let active = app.settings.providers.iter().find(|(p, _)| p.is_active).map(|(p, _)| p.clone());
    let mut list =
        col().key("onboarding-tools").role("radiogroup").label("Available connectors").gap(6.0).w_full().max_w(560.0);
    match &app.local_tools {
        None => list = list.child(text("Looking for local tools…").role("status").font(ui::BODY).color(t.text3)),
        Some(found) if found.is_empty() => {
            list = list
                .child(text("No local tools found. You can add one later in Settings.").font(ui::BODY).color(t.text3))
        }
        Some(found) => {
            for tool in found {
                let note = if !tool.models.is_empty() {
                    format!("{} models · change later in Settings", tool.models.len())
                } else if !tool.exec.is_empty() {
                    "Command-line model".into()
                } else {
                    "Local server".into()
                };
                let on = active.as_ref().is_some_and(|p| p.id == tool.id);
                let chosen = tool.clone();
                list = list.child(choice(t, format!("tool-{}", tool.id), tool.label.clone(), note, on, move |app| {
                    adopt(app, chosen.clone())
                }));
            }
        }
    }
    let mut body = col()
        .w_full()
        .max_w(560.0)
        .gap(16.0)
        .child(heading(t, "Connect your tools", "Pick a CLI agent or local server kahku can use, or a hosted account."))
        .child(list)
        .child(hosted(app, &rune_kit::Kit::neutral(app.theme.dark)));
    if let Some(p) = &active {
        let model = if p.default_model.is_empty() { p.id.clone() } else { p.default_model.clone() };
        body = body.child(
            text(format!("Chat model: {model}. Change it any time in Settings.")).font(ui::SMALL).color(t.text3),
        );
    }
    if let Some(e) = &ob.error {
        body = body.child(ui::notice_error(t, e));
    }
    let mut actions = row().gap(8.0).center_y();
    if ob.adopting {
        actions = actions.child(ui::button(t, "onboarding-continue", "Connecting…", |_, _| {}));
    } else if active.is_some() || ob.key_saved {
        actions = actions.child(ui::primary(t, "onboarding-continue", "Continue", next));
    }
    actions = actions
        .child(ui::button(
            t,
            "onboarding-key-toggle",
            if ob.key_open { "Hide API key" } else { "Add an API key" },
            |app, _| toggle_key_form(app),
        ))
        .child(ui::button(t, "onboarding-skip", "Continue without an assistant", |app, tx| finish(app, false, tx)));
    body.child(actions)
}

fn roles(app: &App) -> El {
    let t = &app.theme;
    let ob = &app.onboarding;
    let active = app.settings.providers.iter().find(|(p, _)| p.is_active).map(|(p, _)| p.clone());
    let mut body = col().gap(16.0).child(heading(
        t,
        "Thinking and writing",
        "Thinking handles research, planning and critique. Writing handles the prose. Leave both on the chat model unless you want to split them.",
    ));
    match active {
        None => {
            body = body.child(
                text("No provider is connected yet. You can choose role models later in Settings.")
                    .font(ui::BODY)
                    .color(t.text3),
            )
        }
        Some(p) => {
            let mut models: Vec<String> = vec![p.default_model.clone()];
            models.extend(p.models.iter().cloned());
            let mut seen = std::collections::HashSet::new();
            models.retain(|m| !m.is_empty() && seen.insert(m.clone()));
            for (role, key, current) in
                [("Thinking model", "thinking", &ob.thinking), ("Writing model", "writing", &ob.writing)]
            {
                let mut options =
                    row().key(format!("role-{key}")).role("radiogroup").label(role).gap(4.0).flex_wrap().focus_group();
                for m in std::iter::once(String::new()).chain(models.iter().cloned()) {
                    let label = if m.is_empty() { "Same as chat model".to_string() } else { m.clone() };
                    let value = m.clone();
                    let is_thinking = key == "thinking";
                    options = options.child(ui::toggle(
                        t,
                        &format!("{key}-{label}"),
                        &label,
                        &label,
                        current == &m,
                        move |app, _| {
                            if is_thinking {
                                app.onboarding.thinking = value.clone();
                            } else {
                                app.onboarding.writing = value.clone();
                            }
                        },
                    ));
                }
                body = body.child(col().gap(6.0).child(text(role).font(ui::LABEL).color(t.text2)).child(options));
            }
        }
    }
    body.child(
        row().gap(8.0).child(ui::primary(t, "onboarding-finish", "Finish", |app, tx| finish(app, true, tx))).child(
            ui::button(t, "onboarding-finish-plain", "Finish without choosing", |app, tx| finish(app, false, tx)),
        ),
    )
}

fn progress(t: &Theme, step: usize) -> El {
    let mut dots =
        row().key("onboarding-progress").role("progressbar").label(format!("Step {} of 4", step + 1)).gap(6.0);
    for i in 0..4 {
        dots = dots.child(el().size(if i == step { 18.0 } else { 6.0 }, 6.0).radius(3.0).fill(if i <= step {
            t.text1
        } else {
            t.border_strong
        }));
    }
    dots
}

pub fn view(app: &App) -> El {
    let t = &app.theme;
    let step = app.onboarding.step;
    let stage = match step {
        0 => col()
            .gap(24.0)
            .items_center()
            .child(text("kahku").font(rune::tok::TextStyle::new(56.0, 650.0)).color(t.text1))
            .child(text("A desktop editor for long-form writing").font(ui::BODY).color(t.text2))
            .child(ui::primary(t, "onboarding-start", "Get Started →", next)),
        1 => look(app),
        2 => tools(app),
        _ => roles(app),
    };
    let mut layer = col()
        .key("onboarding")
        .role("dialog")
        .label("Welcome to kahku")
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .fill(t.backdrop)
        .modal(false, |_: &mut App| {})
        .padding(48.0)
        .gap(24.0);
    if step > 0 {
        layer = layer.child(row().child(ui::button(t, "onboarding-back", "← Back", back)));
    }
    layer
        .child(
            col()
                .key("onboarding-stage")
                .grow(1.0)
                .min_h(0.0)
                .w_full()
                .scroll(rune::ScrollSpec { stick_bottom: false })
                .child(col().w_full().min_h_frac(1.0).center().child(stage)),
        )
        .child(row().w_full().justify_center().child(progress(t, step)))
}
