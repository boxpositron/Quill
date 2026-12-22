use crate::ui::Pressable;
use quill_core::account::{self, CustomTheme};
use quill_core::providers::{self, NewProvider, Protocol, Provider, ProviderPatch, Vendor};
use quill_core::settings::{self, Settings, SettingsPatch};
use quill_core::{documents, secrets};
use rune::{Cx, El, TextEdit, Tx, col, el, row, text};
use rune_kit::{Kit, TextInput};

use crate::app::App;
use crate::theme::Theme;
use crate::ui;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Tab {
    #[default]
    Assistant,
    Connectors,
    Usage,
    Appearance,
    Writing,
    System,
}

const TABS: [(Tab, &str, &str); 6] = [
    (Tab::Assistant, "Assistant", "Workspace"),
    (Tab::Connectors, "Connectors", "Workspace"),
    (Tab::Usage, "Usage", "Workspace"),
    (Tab::Appearance, "Appearance", "Preferences"),
    (Tab::Writing, "Writing", "Preferences"),
    (Tab::System, "System", "System"),
];

/// The OpenRouter sign-in, as the web's `openRouterState` tracks it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SignIn {
    #[default]
    Idle,
    Waiting,
    Failed,
}

#[derive(Default)]
pub struct SettingsView {
    pub open: bool,
    pub tab: Tab,
    pub settings: Option<Settings>,
    pub providers: Vec<(Provider, bool)>,
    pub themes: Vec<CustomTheme>,
    pub error: Option<String>,
    pub key: TextEdit,
    pub new_label: TextEdit,
    pub new_url: TextEdit,
    pub new_model: TextEdit,
    pub key_for: Option<String>,
    /// "Use another model".
    pub custom_model: TextEdit,
    /// The active provider's endpoint (or a CLI's command) being edited, and whose it is.
    pub endpoint: TextEdit,
    pub endpoint_for: Option<String>,
    /// The Model, Thinking model or Writing model select that is open.
    pub select_open: Option<&'static str>,
    pub openrouter: SignIn,
    pub usage: Option<serde_json::Value>,
    pub usage_history: bool,
    pub system: SystemCheck,
    pub study: crate::profile::Study,
    pub study_running: bool,
    /// The key saved in this session (`sessionApiKey`): never read back from the vault.
    pub session_key: Option<String>,
    pub key_visible: bool,
    /// "Scan this machine" turned off. Not in the shared settings, so it resets each launch,
    /// as the Tauri app's `localTools` does.
    pub scan_off: bool,
    pub theme_editor: crate::theme_editor::Editor,
}

/// `SystemPanel`: the sidecar's own report (`/diagnostics`) and the pipeline's state.
#[derive(Default)]
pub struct SystemCheck {
    pub checking: bool,
    pub busy: bool,
    pub report: Option<serde_json::Value>,
    pub pipeline: Option<quill_core::sidecar::PipelineStatus>,
}

/// `refresh`: asks the running sidecar what it sees, alongside the pipeline's state.
pub fn load_system(app: &mut App) {
    app.settings.system.checking = true;
    app.run(|ctx| {
        let report = ctx.block(quill_core::chat::system_status()).ok();
        let pipeline = ctx.sidecar_status();
        Box::new(move |app: &mut App| {
            let check = &mut app.settings.system;
            (check.checking, check.report, check.pipeline) = (false, report, Some(pipeline));
        })
    });
}

/// `restart`: `pipelineStart`, then the checks again.
fn restart_system(app: &mut App) {
    app.settings.system.busy = true;
    app.run(|ctx| {
        let _ = ctx.restart_sidecar();
        Box::new(|app: &mut App| {
            app.settings.system.busy = false;
            load_system(app);
        })
    });
}

pub fn open_quietly(app: &mut App) {
    app.settings.error = None;
    reload(app);
}

pub fn open(app: &mut App, tx: &mut Tx) {
    app.settings.open = true;
    app.settings.error = None;
    reload(app);
    // main.jsx looks for local tools whenever Settings opens.
    if !app.settings.scan_off {
        crate::onboarding::detect(app);
    }
    tx.focus("settings-tab-assistant", false);
}

pub(crate) fn reload(app: &App) {
    app.run(|ctx| {
        let loaded = (|| -> Result<_, String> {
            let s = ctx.block(settings::load(&ctx.pool)).map_err(|e| e.to_string())?;
            let list = ctx.block(providers::list(&ctx.pool)).map_err(|e| e.to_string())?;
            let mut with_keys = Vec::new();
            for p in list {
                let has = p.protocol != Protocol::Cli
                    && ctx.block(secrets::status(&ctx.pool, &p.id)).map(|s| s.has_credential).unwrap_or(false);
                with_keys.push((p, has));
            }
            let themes = ctx.block(account::list_themes(&ctx.pool)).map_err(|e| e.to_string())?;
            Ok((s, with_keys, themes))
        })();
        Box::new(move |app: &mut App| match loaded {
            Ok((s, p, t)) => {
                if let Some((active, _)) = p.iter().find(|(p, _)| p.is_active)
                    && app.settings.endpoint_for.as_deref() != Some(active.id.as_str())
                {
                    app.settings.endpoint = TextEdit::new(&active.base_url);
                    app.settings.endpoint_for = Some(active.id.clone());
                }
                app.settings.settings = Some(s);
                app.settings.providers = p;
                app.settings.themes = t;
            }
            Err(e) => app.settings.error = Some(e),
        })
    });
}

pub(crate) fn patch(app: &mut App, change: SettingsPatch) {
    app.run(move |ctx| {
        let saved = ctx.block(settings::apply_patch(&ctx.pool, &change)).map_err(|e| e.to_string());
        Box::new(move |app: &mut App| match saved {
            Ok(s) => {
                app.writing = crate::app::Writing::from(&s);
                app.library.compact = s.density == "compact";
                app.settings.settings = Some(s);
            }
            Err(e) => app.toast(format!("Could not save the setting: {e}"), true),
        })
    });
}

pub fn choose_theme(app: &mut App, id: String, tokens: Option<serde_json::Value>) {
    app.theme = tokens.as_ref().map(Theme::from_tokens).unwrap_or_else(Theme::night);
    patch(app, SettingsPatch { theme: Some(id), ..Default::default() });
}

pub(crate) fn activate(app: &mut App, id: String) {
    app.run(move |ctx| {
        let done = ctx.block(providers::set_active(&ctx.pool, &id)).map_err(|e| e.to_string());
        Box::new(move |app: &mut App| match done {
            Ok(p) => {
                app.assistant.provider = Some(p.clone());
                reload(app);
            }
            Err(e) => app.toast(format!("Could not switch provider: {e}"), true),
        })
    });
}

fn save_key(app: &mut App, id: String) {
    let key = app.settings.key.text.trim().to_string();
    app.settings.key.clear();
    if key.is_empty() {
        return;
    }
    app.run(move |ctx| {
        let done = ctx
            .block(secrets::set(&ctx.pool, &id, &key))
            .and_then(|_| ctx.block(providers::mark_key_user_owned(&ctx.pool, &id)))
            .map_err(|e| e.to_string());
        Box::new(move |app: &mut App| {
            match done {
                Ok(()) => {
                    app.settings.session_key = Some(key);
                    app.toast("Key saved to the system keyring", false)
                }
                Err(e) => app.toast(format!("The key was not saved: {e}"), true),
            }
            app.settings.key_for = None;
            reload(app);
        })
    });
}

fn remove_key(app: &mut App, id: String) {
    app.run(move |ctx| {
        let done = ctx
            .block(secrets::delete(&ctx.pool, &id))
            .and_then(|_| ctx.block(providers::clear_key_source(&ctx.pool, &id)))
            .map_err(|e| e.to_string());
        Box::new(move |app: &mut App| {
            match done {
                Ok(()) => app.settings.session_key = None,
                Err(e) => app.toast(format!("The key was not removed: {e}"), true),
            }
            reload(app);
        })
    });
}

/// `PROVIDER_PRESETS` in SettingsPage.jsx: key, label, endpoint, default model, models.
pub(crate) const PRESETS: [(&str, &str, &str, &str, &[&str]); 6] = [
    ("groq", "Groq", "https://api.groq.com/openai/v1", "openai/gpt-oss-120b", &[]),
    ("openai", "OpenAI", "https://api.openai.com/v1", "gpt-4o-mini", &[]),
    ("openrouter", "OpenRouter", "https://openrouter.ai/api/v1", "openai/gpt-4o-mini", &[]),
    ("puter", "Puter", PUTER_BASE_URL, "gpt-5.4-nano", &PUTER_MODELS),
    ("deepseek", "DeepSeek", "https://api.deepseek.com/v1", "deepseek-chat", &[]),
    ("mistral", "Mistral", "https://api.mistral.ai/v1", "mistral-small-latest", &[]),
];
const PUTER_BASE_URL: &str = "https://api.puter.com/puterai/openai/v1";
/// Puter has no `GET /models`, so the web lists these starter ids.
const PUTER_MODELS: [&str; 7] = [
    "gpt-5.4-nano",
    "gpt-5.5",
    "claude-sonnet-5-5",
    "gemini-3-flash-preview",
    "deepseek-chat",
    "grok-4",
    "moonshotai/kimi-k3",
];

/// Choosing a preset in the web's Provider select: the saved provider with the same
/// endpoint (trailing slashes aside) if there is one, else a new row as the web
/// creates it; either way it becomes the active provider.
pub(crate) fn choose_preset(app: &mut App, key: &'static str) {
    let Some(&(_, label, base_url, model, models)) = PRESETS.iter().find(|p| p.0 == key) else { return };
    app.run(move |ctx| {
        let done = (|| -> Result<_, String> {
            let list = ctx.block(providers::list(&ctx.pool)).map_err(|e| e.to_string())?;
            let same = |url: &str| url.trim_end_matches('/') == base_url.trim_end_matches('/');
            let id = match list.iter().find(|p| same(&p.base_url)) {
                Some(existing) => existing.id.clone(),
                None => {
                    let input = NewProvider {
                        id: documents::slugify(label),
                        label: Some(label.to_string()),
                        vendor: Some(Vendor::Compatible),
                        protocol: Some(Protocol::OpenaiChat),
                        base_url: Some(base_url.to_string()),
                        default_model: Some(model.to_string()),
                        models: Some(models.iter().map(|m| m.to_string()).collect()),
                        ..Default::default()
                    };
                    ctx.block(providers::create(&ctx.pool, input)).map_err(|e| e.to_string())?.id
                }
            };
            ctx.block(providers::set_active(&ctx.pool, &id)).map_err(|e| e.to_string())
        })();
        Box::new(move |app: &mut App| match done {
            Ok(p) => {
                app.assistant.provider = Some(p);
                reload(app);
            }
            Err(e) => app.toast(format!("Could not set up {label}: {e}"), true),
        })
    });
}

/// `onSaveProvider` / `onSelectModel` on the active provider: the patch written
/// through `providers::update`, the page and the assistant's provider refreshed.
fn patch_active(app: &mut App, patch: impl FnOnce(String) -> ProviderPatch + Send + 'static) {
    app.settings.select_open = None;
    let Some(id) = app.settings.providers.iter().find(|(p, _)| p.is_active).map(|(p, _)| p.id.clone()) else { return };
    app.run(move |ctx| {
        let saved = ctx.block(providers::update(&ctx.pool, patch(id))).map_err(|e| e.to_string());
        Box::new(move |app: &mut App| match saved {
            Ok(p) => {
                app.settings.endpoint = TextEdit::new(&p.base_url);
                app.assistant.provider = Some(p);
                reload(app);
            }
            Err(e) => app.toast(format!("The provider was not saved: {e}"), true),
        })
    });
}

fn use_custom_model(app: &mut App) {
    let model = app.settings.custom_model.text.trim().to_string();
    if model.is_empty() {
        return;
    }
    app.settings.custom_model.clear();
    patch_active(app, move |id| ProviderPatch { id, default_model: Some(model), ..Default::default() });
}

/// `saveEndpoint`: a changed, non-empty address is written; anything else is left.
fn save_endpoint(app: &mut App) {
    let next = app.settings.endpoint.text.trim().to_string();
    let current = app.settings.providers.iter().find(|(p, _)| p.is_active).map(|(p, _)| p.base_url.clone());
    if next.is_empty() || current.as_deref() == Some(next.as_str()) {
        return;
    }
    patch_active(app, move |id| ProviderPatch { id, base_url: Some(next), ..Default::default() });
}

const SAME_AS_CHAT: &str = "Same as chat model";

fn model_select(
    s: &SettingsView,
    which: &'static str,
    label: &str,
    options: &[String],
    current: &str,
    layer: &mut Vec<El>,
) -> El {
    rune_kit::Select::new(format!("settings-{which}"), options)
        .current(Some(current))
        .label(label)
        .width(280.0)
        .open(s.select_open == Some(which))
        .on_toggle(move |app: &mut App| {
            app.settings.select_open = if app.settings.select_open == Some(which) { None } else { Some(which) };
        })
        .on_close(|app: &mut App| app.settings.select_open = None)
        .on_choose(move |app: &mut App, v: &str, _| {
            let v = v.to_string();
            match which {
                "model" => {
                    patch_active(app, move |id| ProviderPatch { id, default_model: Some(v), ..Default::default() })
                }
                _ => {
                    let v = if v == SAME_AS_CHAT { String::new() } else { v };
                    patch_active(app, move |id| match which {
                        "thinking-model" => ProviderPatch { id, thinking_model: Some(v), ..Default::default() },
                        _ => ProviderPatch { id, writing_model: Some(v), ..Default::default() },
                    })
                }
            }
        })
        .build(&rune_kit::Kit::neutral(true), layer)
}

fn settings_row(t: &Theme, label: &str, description: &str, control: El) -> El {
    row()
        .w_full()
        .gap(16.0)
        .center_y()
        .child(
            col()
                .w(220.0)
                .gap(2.0)
                .child(text(label.to_string()).font(ui::LABEL).color(t.text1))
                .child(text(description.to_string()).font(ui::SMALL).color(t.text3).wrap()),
        )
        .child(control)
}

/// The web Assistant panel's rows for the active provider: Model, Use another model,
/// Thinking model, Writing model, Endpoint (or Command for a CLI).
fn active_provider(app: &App, k: &Kit, p: &Provider, layer: &mut Vec<El>) -> El {
    let t = &app.theme;
    let s = &app.settings;
    let models = crate::assistant::chat_models(p, &app.assistant);
    let mut roles: Vec<String> = vec![SAME_AS_CHAT.to_string()];
    for m in [&p.thinking_model, &p.writing_model].into_iter().cloned().chain(models.iter().cloned()) {
        if !m.is_empty() && !roles.contains(&m) {
            roles.push(m);
        }
    }
    let role = |m: &str| if m.is_empty() { SAME_AS_CHAT.to_string() } else { m.to_string() };
    let puter = p.base_url.contains("api.puter.com/puterai/openai/v1");
    let cli = p.protocol == Protocol::Cli;
    col()
        .key("active-provider")
        .w_full()
        .gap(14.0)
        .child(settings_row(
            t,
            "Model",
            "The model the assistant asks for by default.",
            model_select(s, "model", "Model", &models, &p.default_model, layer),
        ))
        .child(settings_row(
            t,
            "Use another model",
            if puter {
                "Puter's full catalogue is at developer.puter.com/ai/models. Any id there works here."
            } else {
                "Type any model id the provider accepts."
            },
            row()
                .gap(8.0)
                .child(
                    TextInput::new(&s.custom_model)
                        .placeholder(if puter { "e.g. gpt-5.5 or claude-sonnet-5-5" } else { "provider/model" })
                        .label("Use another model")
                        .width(Some(220.0))
                        .on_edit(|app: &mut App| &mut app.settings.custom_model)
                        .on_submit(|app: &mut App, _| use_custom_model(app))
                        .build(k)
                        .key("custom-model"),
                )
                .child(ui::primary(t, "custom-model-use", "Use", |app, _| use_custom_model(app))),
        ))
        .child(settings_row(
            t,
            "Thinking model",
            "Used for planning and research. Same as the chat model by default.",
            model_select(s, "thinking-model", "Thinking model", &roles, &role(&p.thinking_model), layer),
        ))
        .child(settings_row(
            t,
            "Writing model",
            "Leave both on \u{201c}Same as chat model\u{201d} to use one model for thinking and writing.",
            model_select(s, "writing-model", "Writing model", &roles, &role(&p.writing_model), layer),
        ))
        .child(settings_row(
            t,
            if cli { "Command" } else { "Endpoint" },
            if cli {
                "The one-shot invocation kahku runs for each turn."
            } else {
                "The API base URL requests are sent to."
            },
            row()
                .gap(8.0)
                .child(
                    TextInput::new(&s.endpoint)
                        .placeholder(if cli { "/path/to/tool run --format json" } else { "https://api.example.com/v1" })
                        .label(if cli { "Command" } else { "Endpoint" })
                        .width(Some(320.0))
                        .on_edit(|app: &mut App| &mut app.settings.endpoint)
                        .on_submit(|app: &mut App, _| save_endpoint(app))
                        .build(k)
                        .key("endpoint"),
                )
                .child(ui::button(t, "endpoint-save", "Save", |app, _| save_endpoint(app))),
        ))
        .child(if cli {
            let ready = s.providers.iter().any(|(q, ready)| q.id == p.id && *ready);
            settings_row(
                t,
                "Authentication",
                "The command above is the tool's one-shot invocation. Its own login is the credential; no API key is stored in kahku.",
                status_chip(t, "provider-auth", if ready { "CLI ready" } else { "Login required" }, ready.then_some(true)),
            )
        } else {
            stored_key(app)
        })
}

/// "Stored key": the key saved in this session, masked until revealed. The vault is never
/// read back; a key saved in an earlier session shows only as a mask, as on the web.
fn stored_key(app: &App) -> El {
    let t = &app.theme;
    let s = &app.settings;
    let shown = match &s.session_key {
        Some(key) if s.key_visible => key.clone(),
        Some(_) => "\u{2022}".repeat(12),
        None => {
            "sk-\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}".into()
        }
    };
    let mut control = row()
        .gap(6.0)
        .center_y()
        .child(text(shown).key("stored-key").font(ui::MONO).color(t.text1).a11y_hidden())
        .child(ui::button(t, "stored-key-show", if s.key_visible { "Hide key" } else { "Show key" }, |app, _| {
            app.settings.key_visible = !app.settings.key_visible
        }));
    if let Some(key) = s.session_key.clone() {
        control = control.child(ui::button(t, "stored-key-copy", "Copy key", move |app, tx| {
            tx.copy_secret(key.clone(), std::time::Duration::from_secs(60));
            app.toast("Key copied. The clipboard clears in a minute.", false);
        }));
    }
    settings_row(t, "Stored key", "Masked until you reveal it. Copy it without editing the field below.", control)
}

/// The `.assistant-notes` cards at the top of the Assistant page.
fn assistant_notes(app: &App, cli: bool) -> El {
    let t = &app.theme;
    let card = |title: &str, body: &str| {
        col()
            .role("note")
            .gap(4.0)
            .padding(14.0)
            .radius(8.0)
            .border(1.0, t.border)
            .grow(1.0)
            .child(text(title.to_string()).font(ui::LABEL).color(t.text1))
            .child(text(body.to_string()).font(ui::SMALL).color(t.text2).wrap())
    };
    let mut notes = row().key("assistant-notes").w_full().gap(10.0);
    if !cli {
        notes = notes.child(card(
            "Your keys are encrypted at rest",
            "API keys are stored in a secure vault and never exposed in logs.",
        ));
    }
    notes.child(
        card("Local models need no key", "Ollama and CLI tools answer from this machine, with nothing to paste.")
            .child(ui::button(t, "notes-local-tools", "Local tools", |_, tx| tx.scroll_into_view("local-tools"))),
    )
}

/// The "Local tools" group: the scan switch, what was found, and each tool's Use.
fn local_tools(app: &App) -> El {
    let t = &app.theme;
    let s = &app.settings;
    let mut body = col().key("local-tools").w_full().gap(10.0).child(toggle_row(
        t,
        "local-tools-scan",
        "Scan this machine",
        !s.scan_off,
        |app| {
            app.settings.scan_off = !app.settings.scan_off;
            if app.settings.scan_off {
                app.local_tools = Some(Vec::new());
            } else {
                crate::onboarding::detect(app);
            }
        },
    ));
    if s.scan_off {
        return section(t, "Local tools", body);
    }
    let found = app.local_tools.as_deref().unwrap_or_default();
    body = body.child(settings_row(
        t,
        "On this machine",
        if found.is_empty() {
            "A local model server needs no key, so it can answer with nothing else set up."
        } else {
            "Found in your PATH and on the usual local ports."
        },
        status_chip(
            t,
            "local-tools-found",
            &if found.is_empty() { "None found".to_string() } else { format!("{} found", found.len()) },
            None,
        ),
    ));
    let active = s.providers.iter().find(|(p, _)| p.is_active).map(|(p, _)| p.id.clone());
    for tool in found {
        let n = tool.models.len();
        let what = if n > 0 {
            format!("{n} {}", if n == 1 { "model" } else { "models" })
        } else if !tool.exec.is_empty() {
            "Answers turns through the CLI itself — no key needed".to_string()
        } else {
            "CLI only — nothing to route a turn to".to_string()
        };
        let version = (!tool.version.is_empty()).then(|| format!("v{}", tool.version));
        let place = if !tool.command.is_empty() {
            tool.command.clone()
        } else if n > 0 {
            "running".into()
        } else {
            String::new()
        };
        let line: Vec<String> =
            [Some(what), version, Some(place)].into_iter().flatten().filter(|s| !s.is_empty()).collect();
        let routable = n > 0 || !tool.exec.is_empty();
        let adopted =
            active.as_deref() == Some(tool.id.as_str()) && !(tool.base_url.is_empty() && tool.exec.is_empty());
        let key = format!("local-tool-{}", tool.id);
        let control = if routable {
            let picked = tool.clone();
            ui::button(t, &key, if adopted { "Refresh models" } else { "Use" }, move |app, _| {
                crate::onboarding::adopt(app, picked.clone())
            })
        } else {
            status_chip(t, &key, "Not routable", None)
        };
        body = body.child(settings_row(t, &tool.label, &line.join(" · "), control));
    }
    section(
        t,
        "Local tools",
        col()
            .gap(6.0)
            .child(text("Installed CLIs and servers this machine can lend to kahku.").font(ui::SMALL).color(t.text3))
            .child(body),
    )
}

/// `connectOpenRouter`: the browser sign-in (`quill_core::openrouter::connect`), which
/// stores the key it receives and makes OpenRouter the active provider.
pub(crate) fn connect_openrouter(app: &mut App) {
    app.settings.openrouter = SignIn::Waiting;
    crate::connectors::spawn(
        app,
        |pool, outbox| async move {
            quill_core::openrouter::connect(&pool, crate::connectors::opener(outbox)).await.map_err(|e| e.to_string())
        },
        |app: &mut App, got| match got {
            Ok(p) => {
                app.settings.openrouter = SignIn::Idle;
                app.assistant.provider = Some(p);
                reload(app);
            }
            Err(e) => {
                app.settings.openrouter = SignIn::Failed;
                app.toast(e, true);
            }
        },
    );
}

fn add_provider(app: &mut App) {
    let label = app.settings.new_label.text.trim().to_string();
    let base_url = app.settings.new_url.text.trim().to_string();
    let model = app.settings.new_model.text.trim().to_string();
    if label.is_empty() || base_url.is_empty() {
        app.toast("A provider needs a name and an address", true);
        return;
    }
    let input = NewProvider {
        id: documents::slugify(&label),
        label: Some(label),
        vendor: Some(Vendor::Compatible),
        protocol: Some(Protocol::OpenaiChat),
        base_url: Some(base_url),
        default_model: Some(model),
        ..Default::default()
    };
    app.run(move |ctx| {
        let done = ctx.block(providers::create(&ctx.pool, input)).map_err(|e| e.to_string());
        Box::new(move |app: &mut App| match done {
            Ok(_) => {
                app.settings.new_label.clear();
                app.settings.new_url.clear();
                app.settings.new_model.clear();
                reload(app);
            }
            Err(e) => app.toast(format!("Could not add the provider: {e}"), true),
        })
    });
}

pub(crate) fn section(t: &Theme, title: &str, body: El) -> El {
    col().w_full().gap(10.0).child(text(title.to_string()).font(ui::HEADING).color(t.text1)).child(body)
}

fn assistant_tab(app: &App, k: &Kit, layer: &mut Vec<El>) -> El {
    let t = &app.theme;
    let s = &app.settings;
    let mut list = col().key("provider-list").role("list").w_full().gap(8.0);
    if s.providers.is_empty() {
        list = list.child(
            text("No providers yet. Add one below, or set one up in kahku's onboarding.").font(ui::BODY).color(t.text3),
        );
    }
    for (p, has_key) in &s.providers {
        let id = p.id.clone();
        let cli = p.protocol == Protocol::Cli;
        let status = if cli {
            "Uses the tool's own sign-in".to_string()
        } else if *has_key {
            "Key saved".to_string()
        } else {
            "No key".to_string()
        };
        let model = if p.default_model.is_empty() { "No model chosen".to_string() } else { p.default_model.clone() };
        let mut actions = row().gap(4.0).center_y();
        if p.is_active {
            actions = actions.child(text("Active").font(ui::SMALL).color(t.publish).px(8.0));
        } else {
            let a = id.clone();
            actions = actions
                .child(ui::button(t, &format!("activate-{id}"), "Use this", move |app, _| activate(app, a.clone())));
        }
        if !cli {
            let k_id = id.clone();
            actions = actions.child(ui::button(
                t,
                &format!("key-{id}"),
                if *has_key { "Replace key" } else { "Add key" },
                move |app, tx| {
                    app.settings.key_for = Some(k_id.clone());
                    tx.focus("provider-key", false);
                },
            ));
            if *has_key {
                let r = id.clone();
                actions = actions.child(ui::button(t, &format!("remove-key-{id}"), "Remove key", move |app, _| {
                    remove_key(app, r.clone())
                }));
            }
        }
        let mut card = col()
            .key(format!("provider-{id}"))
            .role("listitem")
            .label(p.label.clone())
            .w_full()
            .padding(12.0)
            .gap(6.0)
            .radius(3.0)
            .border(1.0, if p.is_active { t.border_strong } else { t.border })
            .child(
                row()
                    .w_full()
                    .justify_between()
                    .center_y()
                    .child(col().gap(2.0).child(text(p.label.clone()).font(ui::LABEL).color(t.text1)).child(
                        text(format!("{} · {} · {}", p.vendor.as_str(), model, status)).font(ui::SMALL).color(t.text3),
                    ))
                    .child(actions),
            );
        let openrouter = p.id == "openrouter" || p.base_url.contains("openrouter.ai");
        if openrouter && !cli && !*has_key {
            let label = match s.openrouter {
                SignIn::Idle => "Connect to OpenRouter",
                SignIn::Waiting => "Waiting for OpenRouter…",
                SignIn::Failed => "Try OpenRouter again",
            };
            card = card.child(
                col()
                    .gap(6.0)
                    .child(
                        text("OpenRouter issues keys only to a signed-in account. Connect once and kahku stores the key it receives.")
                            .font(ui::SMALL)
                            .color(t.text3)
                            .wrap(),
                    )
                    .child(row().child(if s.openrouter == SignIn::Waiting {
                        ui::button(t, "openrouter-connect", label, |_, _| {})
                    } else {
                        ui::primary(t, "openrouter-connect", label, |app, _| connect_openrouter(app))
                    })),
            );
        }
        if s.key_for.as_deref() == Some(p.id.as_str()) {
            let save_id = id.clone();
            card = card.child(
                row()
                    .gap(8.0)
                    .center_y()
                    .child(
                        TextInput::new(&s.key)
                            .secure()
                            .placeholder("Paste the API key")
                            .label("API key")
                            .width(Some(360.0))
                            .on_edit(|app: &mut App| &mut app.settings.key)
                            .build(k)
                            .key("provider-key"),
                    )
                    .child(ui::primary(t, "save-key", "Save key", move |app, _| save_key(app, save_id.clone())))
                    .child(ui::button(t, "cancel-key", "Cancel", |app, _| {
                        app.settings.key_for = None;
                        app.settings.key.clear();
                    })),
            );
        }
        list = list.child(card);
    }
    let field = |edit: &TextEdit, placeholder: &str, label: &str, get: fn(&mut App) -> &mut TextEdit| {
        TextInput::new(edit).placeholder(placeholder).label(label).width(Some(260.0)).on_edit(get).build(k)
    };
    let add = col()
        .key("add-provider")
        .gap(8.0)
        .child(
            row()
                .gap(8.0)
                .flex_wrap()
                .child(field(&s.new_label, "Name", "Provider name", |a| &mut a.settings.new_label))
                .child(field(&s.new_url, "https://… (OpenAI-compatible)", "Provider address", |a| {
                    &mut a.settings.new_url
                }))
                .child(field(&s.new_model, "Model", "Default model", |a| &mut a.settings.new_model)),
        )
        .child(row().child(ui::primary(t, "add-provider-submit", "Add provider", |app, _| add_provider(app))));
    let mut presets = row().key("provider-presets").role("group").label("Set up a provider").gap(6.0).flex_wrap();
    for &(key, label, ..) in &PRESETS {
        presets = presets.child(ui::button(t, &format!("preset-{key}"), &format!("{label}…"), move |app, _| {
            choose_preset(app, key)
        }));
    }
    let active = s.providers.iter().find(|(p, _)| p.is_active).map(|(p, _)| p);
    let cli = active.is_some_and(|p| p.protocol == Protocol::Cli);
    let mut page = col().w_full().gap(28.0).child(assistant_notes(app, cli)).child(section(t, "Providers", list));
    if let Some(p) = active {
        page = page.child(section(t, &format!("{} settings", p.label), active_provider(app, k, p, layer)));
    }
    page.child(section(t, "Set up a provider", presets))
        .child(section(t, "Add an OpenAI-compatible provider", add))
        .child(local_tools(app))
}

fn appearance_tab(app: &App, k: &Kit) -> El {
    let t = &app.theme;
    let font = app.settings.settings.as_ref().map(|s| s.font.as_str()).unwrap_or("Arial");
    let mut fonts = row().key("reading-fonts").role("radiogroup").label("Reading font").gap(8.0).flex_wrap().w_full();
    for name in ["Arial", "Funnel Display", "Inter", "Georgia", "DM Mono"] {
        let on = font == name;
        fonts = fonts.child(
            row()
                .key(format!("font-{name}"))
                .role("radio")
                .label(name)
                .checked(on)
                .focusable(true)
                .h(40.0)
                .px(14.0)
                .center_y()
                .radius(3.0)
                .border(if on { 2.0 } else { 1.0 }, if on { t.accent } else { t.border })
                .hover(t.hover)
                .focus_ring(2.0, 1.0, t.focus)
                .pressable_app(move |app: &mut App| {
                    patch(app, SettingsPatch { font: Some(name.to_string()), ..Default::default() })
                })
                .child(text(name).font(ui::prose(crate::fonts::reading(name))).color(t.text1).a11y_hidden()),
        );
    }
    col()
        .w_full()
        .gap(28.0)
        .child(crate::theme_editor::view(app, k))
        .child(section(t, "Reading font", fonts))
        .child(section(t, "Library density", density_cards(app)))
        .child(section(t, "Background", crate::backgrounds::picker(app, k)))
}

/// `DENSITIES`, each drawn as `DensityThumb` draws it: two rows of tiles at the grid's two measures.
const DENSITIES: [(&str, &str, &str); 2] = [
    ("comfortable", "Comfortable", "Larger covers with room to breathe."),
    ("compact", "Compact", "More documents on one screen."),
];

fn density_cards(app: &App) -> El {
    let t = &app.theme;
    let current = app.settings.settings.as_ref().map(|s| s.density.as_str()).unwrap_or("comfortable");
    let mut cards = row().key("density-cards").role("radiogroup").label("Library density").gap(12.0);
    for (id, name, note) in DENSITIES {
        let on = current == id;
        let (per_row, w, h, gap) = if id == "compact" { (4, 27.0, 17.0, 5.0) } else { (3, 40.0, 24.0, 11.0) };
        let mut thumb = col().gap(7.0).padding(11.0).radius(7.0).fill(t.sidebar).a11y_hidden();
        for _ in 0..2 {
            let mut tiles = row().gap(gap);
            for _ in 0..per_row {
                tiles = tiles.child(el().w(w).h(h).radius(2.0).fill(t.main).border(1.0, t.border));
            }
            thumb = thumb.child(tiles);
        }
        cards = cards.child(
            col()
                .key(format!("density-{id}-card"))
                .role("radio")
                .label(name)
                .checked(on)
                .focusable(true)
                .w(194.0)
                .padding(10.0)
                .gap(6.0)
                .radius(6.0)
                .border(if on { 2.0 } else { 1.0 }, if on { t.accent } else { t.border })
                .hover(t.hover)
                .focus_ring(2.0, 1.0, t.focus)
                .pressable_app(move |app: &mut App| {
                    patch(app, SettingsPatch { density: Some(id.to_string()), ..Default::default() })
                })
                .child(thumb)
                .child(text(name).font(ui::LABEL).color(t.text1).a11y_hidden())
                .child(text(note).font(ui::SMALL).color(t.text3).wrap().a11y_hidden()),
        );
    }
    col().gap(10.0).child(text("How much of the shelf fits on one screen.").font(ui::SMALL).color(t.text2)).child(cards)
}

pub(crate) fn toggle_row(t: &Theme, key: &str, label: &str, on: bool, flip: impl Fn(&mut App) + 'static) -> El {
    row()
        .key(key)
        .role("switch")
        .label(label)
        .checked(on)
        .focusable(true)
        .w_full()
        .h(44.0)
        .px(12.0)
        .center_y()
        .justify_between()
        .radius(3.0)
        .hover(t.hover)
        .focus_ring(2.0, 1.0, t.focus)
        .pressable_app(flip)
        .child(text(label.to_string()).font(ui::BODY).color(t.text1).a11y_hidden())
        .child(
            el().size(38.0, 22.0)
                .radius(11.0)
                .fill(if on { t.publish } else { t.active })
                .a11y_hidden()
                .child(el().size(18.0, 18.0).radius(9.0).fill(t.text1).absolute(if on { 18.0 } else { 2.0 }, 2.0)),
        )
}

type WritingToggle = (&'static str, &'static str, bool, fn(bool) -> SettingsPatch);

fn writing_tab(app: &App) -> El {
    let t = &app.theme;
    let Some(s) = &app.settings.settings else { return text("Loading…").font(ui::BODY).color(t.text3) };
    let rows: [WritingToggle; 7] = [
        ("set-autosave", "Autosave edits", s.autosave, |v| SettingsPatch { autosave: Some(v), ..Default::default() }),
        ("set-spellcheck", "Spellcheck", s.spellcheck, |v| SettingsPatch { spellcheck: Some(v), ..Default::default() }),
        ("set-wordcount", "Show word count", s.word_count, |v| SettingsPatch {
            word_count: Some(v),
            ..Default::default()
        }),
        ("set-voice", "Natural voice", s.natural_voice, |v| SettingsPatch {
            natural_voice: Some(v),
            ..Default::default()
        }),
        ("set-completions", "Inline completions", s.completions, |v| SettingsPatch {
            completions: Some(v),
            ..Default::default()
        }),
        ("set-tidy", "Tidy imported formatting", s.format_on_import, |v| SettingsPatch {
            format_on_import: Some(v),
            ..Default::default()
        }),
        ("set-motion", "Reduce motion", s.reduce_motion, |v| SettingsPatch {
            reduce_motion: Some(v),
            ..Default::default()
        }),
    ];
    let mut list = col().key("writing-toggles").w_full().gap(2.0);
    for (key, label, on, make) in rows {
        list = list.child(toggle_row(t, key, label, on, move |app| patch(app, make(!on))));
    }
    col().w_full().gap(24.0).child(section(t, "Editor", list)).child(writing_profile(app, &s.writing_profile))
}

/// The "Writing profile" group: what the stored profile measured, or why there is none.
fn writing_profile(app: &App, stored: &str) -> El {
    use crate::profile::Study;
    let t = &app.theme;
    let studying = app.settings.study == Study::Studying;
    let button = if studying {
        ui::button(t, "profile-refresh", "Studying…", |_, _| {})
    } else {
        ui::button(t, "profile-refresh", "Refresh now", |app, _| crate::profile::study(app))
    };
    let mut body = col()
        .key("writing-profile")
        .w_full()
        .gap(8.0)
        .child(
            row()
                .w_full()
                .gap(16.0)
                .child(
                    text("Studies only the documents in this library. It refreshes automatically each week and when your library changes, and is used to steer generated prose. When empty, long-form writing uses the built-in C6 readability profile.")
                        .font(ui::SMALL)
                        .color(t.text3)
                        .wrap()
                        .grow(1.0),
                )
                .child(button),
        );
    if let crate::profile::Study::Failed(e) = &app.settings.study {
        body = body.child(text(e.clone()).key("profile-error").role("alert").font(ui::SMALL).color(t.danger).wrap());
    }
    let saved: Option<serde_json::Value> =
        serde_json::from_str(stored).ok().filter(|v: &serde_json::Value| v.is_object());
    body = body.child(match saved {
        Some(p) => {
            let number = |v: &serde_json::Value| match v {
                serde_json::Value::Number(n) => n.as_f64().unwrap_or(0.0),
                serde_json::Value::String(s) => s.trim().parse().unwrap_or(0.0),
                _ => 0.0,
            };
            let plain = |v: f64| if v.fract() == 0.0 { format!("{v:.0}") } else { v.to_string() };
            let score = match &p["natural_voice_score"] {
                serde_json::Value::Null => "0".to_string(),
                serde_json::Value::String(s) => s.clone(),
                v => v.to_string(),
            };
            let metrics = [
                (plain(number(&p["documents"])), "documents"),
                (crate::usage::grouped(number(&p["words"])), "words"),
                (plain(number(&p["mean_sentence_words"])), "avg words/sentence"),
                (plain(number(&p["contractions_per_1000_words"])), "contractions/1k"),
                (score, "voice score"),
            ];
            let mut line = row().key("profile-metrics").gap(14.0).center_y().flex_wrap();
            for (value, label) in metrics {
                line = line.child(
                    row()
                        .gap(4.0)
                        .child(text(value).font(ui::LABEL).color(t.text1))
                        .child(text(label).font(ui::SMALL).color(t.text3)),
                );
            }
            line.child(ui::button(t, "profile-forget", "Forget profile", |app, _| {
                patch(app, SettingsPatch { writing_profile: Some(String::new()), ..Default::default() })
            }))
        }
        None => text("No personal profile yet. Long-form writing uses the built-in C6 readability profile. Build one to replace it with your own rhythm and vocabulary.")
            .key("profile-empty")
            .font(ui::SMALL)
            .color(t.text3)
            .wrap(),
    });
    section(t, "Writing profile", body)
}

/// A `.settings-status` chip: green when connected, red when failing, plain otherwise.
fn status_chip(t: &Theme, key: &str, label: &str, tone: Option<bool>) -> El {
    let ink = match tone {
        Some(true) => t.publish,
        Some(false) => t.danger,
        None => t.text3,
    };
    text(label.to_string())
        .key(key)
        .role("status")
        .font(ui::SMALL)
        .color(ink)
        .px(8.0)
        .py(2.0)
        .radius(10.0)
        .border(1.0, ink)
}

fn detail(t: &Theme, line: String) -> El {
    text(line).font(ui::SMALL).color(t.text3).wrap().selectable(true)
}

/// `SystemPanel`: what this installation can actually do right now.
/// The updater's state and the one action it offers: check now, or restart to finish.
fn updates_row(app: &App) -> El {
    let t = &app.theme;
    let (line, action) = match crate::updates::status(app) {
        crate::updates::Status::Off => {
            ("Updates are off in this build. Builds from the releases page update themselves.".to_string(), el())
        }
        crate::updates::Status::Line(line) => (line, el()),
        crate::updates::Status::CanCheck(line) => {
            (line, ui::button(t, "updates-check", "Check now", |app, _| crate::updates::check(app)))
        }
        crate::updates::Status::Ready(line) => {
            (line, ui::primary(t, "updates-restart", "Restart to update", |app, _| crate::updates::restart(app)))
        }
    };
    settings_row(t, "kahku", &line, action)
}

fn system_tab(app: &App) -> El {
    let t = &app.theme;
    let check = &app.settings.system;
    let checking = check.checking;
    let report = check.report.as_ref();
    let search = report.map(|r| &r["search"]).filter(|s| !s.is_null());
    let search_ok = search.is_some_and(|s| s["reachable"].as_bool() == Some(true) && s["json"].as_bool() == Some(true));
    let configured = search.is_some_and(|s| s["configured"].as_bool() == Some(true));
    let ready = check.pipeline.as_ref().is_some_and(|p| p.state == quill_core::sidecar::READY);
    let note = col()
        .role("note")
        .gap(4.0)
        .padding(14.0)
        .radius(8.0)
        .border(1.0, t.border)
        .child(text("These checks describe this computer").font(ui::LABEL).color(t.text1))
        .child(
            text("They do not travel with a document. On a new machine, an API key or a local model is the only thing a reader has to set up before writing.")
                .font(ui::SMALL)
                .color(t.text2)
                .wrap(),
        );
    let service = settings_row(
        t,
        "Writing service",
        if checking {
            "Checking the local pipeline…"
        } else if ready {
            "Running here. kahku starts it with the app and stops it on exit."
        } else {
            "Not answering. Writing, chat and research all need it."
        },
        row()
            .gap(8.0)
            .center_y()
            .child(status_chip(
                t,
                "system-service",
                if checking {
                    "Checking"
                } else if ready {
                    "Running"
                } else {
                    "Not running"
                },
                Some(ready),
            ))
            .child(if check.busy {
                ui::button(t, "system-restart", "Starting…", |_, _| {})
            } else {
                ui::button(t, "system-restart", "Restart", |app, _| restart_system(app))
            }),
    );
    let search_text = if checking {
        "Probing the configured search instance…"
    } else if report.is_none() {
        "The writing service is not running, so it cannot report the search backend yet."
    } else if search_ok {
        "SearXNG answered a live query. Research uses it before the scrapers."
    } else if configured {
        "SearXNG is not answering, so research falls back to DuckDuckGo and Bing."
    } else {
        "Search is switched off for this install."
    };
    let search_chip = if checking {
        "Checking"
    } else if report.is_none() {
        "Unknown"
    } else if search_ok {
        "SearXNG"
    } else if configured {
        "Scrapers"
    } else {
        "Off"
    };
    let search_tone = if search_ok {
        Some(true)
    } else if report.is_some() && configured {
        Some(false)
    } else {
        None
    };
    let mut services = col().w_full().gap(10.0).child(service);
    if let Some(p) = check.pipeline.as_ref().filter(|p| !p.detail.is_empty()) {
        services = services.child(detail(t, p.detail.clone()));
    }
    services = services.child(settings_row(
        t,
        "Research search",
        search_text,
        row().gap(8.0).center_y().child(status_chip(t, "system-search", search_chip, search_tone)).child(if checking {
            ui::button(t, "system-check", "Check again", |_, _| {})
        } else {
            ui::button(t, "system-check", "Check again", |app, _| load_system(app))
        }),
    ));
    if let Some(s) = search {
        let line = if search_ok {
            let n = s["results"].as_u64().unwrap_or(0);
            format!("{n} result{} from {}", if n == 1 { "" } else { "s" }, s["url"].as_str().unwrap_or_default())
        } else {
            [&s["detail"], &s["url"]]
                .iter()
                .filter_map(|v| v.as_str().filter(|v| !v.is_empty()))
                .next()
                .unwrap_or("No search backend configured.")
                .to_string()
        };
        services = services.child(detail(t, line));
    }
    let convex = report.is_some_and(|r| r["telemetry"]["convexConfigured"].as_bool() == Some(true));
    let mut records = col().w_full().gap(10.0).child(settings_row(
        t,
        "Generation ledger",
        "Every long-form write records one metadata row here. The prompt is hashed, never copied.",
        status_chip(
            t,
            "system-ledger",
            if report.is_none() {
                "Unknown"
            } else if convex {
                "Local + Convex"
            } else {
                "Local only"
            },
            convex.then_some(true),
        ),
    ));
    if let Some(ledger) = report.and_then(|r| r["telemetry"]["ledger"].as_str()) {
        records = records.child(detail(t, ledger.to_string()));
    }
    let machine = report.map(|r| &r["pipeline"]).filter(|p| !p.is_null());
    let described = machine.map_or_else(
        || "Waiting for the writing service to report.".to_string(),
        |p| {
            let field = |k: &str| match &p[k] {
                serde_json::Value::String(s) => s.clone(),
                v => v.to_string(),
            };
            format!("{} · Python {} · app {}", field("platform"), field("python"), field("version"))
        },
    );
    records = records.child(settings_row(
        t,
        "This machine",
        &described,
        status_chip(
            t,
            "system-machine",
            if checking {
                "Checking"
            } else if report.is_some() {
                "Reported"
            } else {
                "No report"
            },
            None,
        ),
    ));
    if let Some(workspace) = machine.and_then(|p| p["workspace"].as_str()) {
        records = records.child(detail(t, workspace.to_string()));
    }
    col()
        .key("system-panel")
        .w_full()
        .gap(24.0)
        .child(note)
        .child(section(
            t,
            "Services",
            col()
                .gap(6.0)
                .child(text("What this installation can reach right now.").font(ui::SMALL).color(t.text3))
                .child(services),
        ))
        .child(section(t, "Updates", updates_row(app)))
        .child(section(
            t,
            "Records",
            col()
                .gap(6.0)
                .child(
                    text("Local bookkeeping kept on this machine, not synced with your documents.")
                        .font(ui::SMALL)
                        .color(t.text3),
                )
                .child(records),
        ))
}

pub fn view(app: &App, _cx: &mut Cx<App>, layer: &mut Vec<El>) -> El {
    let t = &app.theme;
    let k = Kit::neutral(true);
    let s = &app.settings;
    let mut tabs = col().key("settings-tabs").role("tablist").label("Settings").w(220.0).gap(2.0).focus_group();
    let mut group = "";
    for (tab, name, heading) in TABS {
        if heading != group {
            group = heading;
            tabs = tabs.child(text(heading.to_uppercase()).font(ui::SMALL).color(t.text3).pl(10.0).pt(12.0).pb(4.0));
        }
        let on = s.tab == tab;
        tabs = tabs.child(
            row()
                .key(format!("settings-tab-{}", name.to_lowercase()))
                .role("tab")
                .label(name)
                .checked(on)
                .focusable(true)
                .h(30.0)
                .px(10.0)
                .center_y()
                .radius(3.0)
                .fill(if on { t.active } else { rune::Color::TRANSPARENT })
                .hover(t.hover)
                .focus_ring(2.0, 1.0, t.focus)
                .pressable_app(move |app: &mut App| {
                    app.settings.tab = tab;
                    if tab == Tab::Usage {
                        crate::usage::load(app);
                    }
                    if tab == Tab::Connectors {
                        crate::connectors::load(app);
                    }
                    if tab == Tab::System {
                        load_system(app);
                    }
                })
                .child(text(name).font(ui::LABEL).color(if on { t.text1 } else { t.text2 }).a11y_hidden()),
        );
    }
    let body = match s.tab {
        Tab::Assistant => assistant_tab(app, &k, layer).key("page-assistant"),
        Tab::Appearance => appearance_tab(app, &k).key("page-appearance"),
        Tab::Writing => writing_tab(app).key("page-writing"),
        Tab::System => system_tab(app).key("page-system"),
        Tab::Connectors => crate::connectors::tab(app, &k).key("page-connectors"),
        Tab::Usage => crate::usage::tab(app).key("page-usage"),
    };
    let mut panel = col().key("settings-body").grow(1.0).min_w(0.0).h_full().padding(28.0).gap(16.0);
    if let Some(e) = &s.error {
        panel = panel.child(ui::notice_error(t, e));
    }
    panel =
        panel.child(col().grow(1.0).min_h(0.0).w_full().scroll(rune::ScrollSpec { stick_bottom: false }).child(body));
    let sheet = row()
        .key("settings-sheet")
        .role("dialog")
        .label("Settings")
        .w(960.0)
        .h(640.0)
        .radius(4.0)
        .fill(t.main)
        .border(1.0, t.border_strong)
        .clip_rounded(4.0)
        .modal(true, |app: &mut App| app.settings.open = false)
        .child(col().h_full().fill(t.sidebar).padding(12.0).child(tabs))
        .child(panel)
        .child(
            el().absolute(912.0, 12.0)
                .child(ui::button(t, "close-settings", "Close", |app, _| app.settings.open = false)),
        );
    col().key("settings-scrim").absolute(0.0, 0.0).w_full().h_full().center().fill(t.scrim).child(sheet)
}
