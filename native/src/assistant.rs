use crate::ui::Pressable;
use std::collections::HashMap;

use quill_core::chat::{self, ChatOptions, ChatReply, ChatTurn};
use quill_core::providers::{self, Provider, ProviderPatch};
use rune::{Cx, El, FileDialogOptions, TextEdit, Tx, col, el, row, text};
use rune_kit::{Kit, TextArea, TextInput};
use serde_json::Value;

use crate::app::App;
use crate::attachments::{self, Attachment, MAX_ATTACHMENTS};
use crate::backend::Ctx;
use crate::concept::{self, Concept};
use crate::editor;
use crate::interview;
use crate::theme::Theme;
use crate::ui;

const SUGGESTIONS: [&str; 3] = ["Summarize draft", "Tighten intro", "Suggest three titles"];
const WELCOME: &str = "Ask about this draft, or ask me to write, rewrite or format it.";

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Role {
    User,
    Assistant,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Live {
    #[default]
    Done,
    Running,
    Paused,
    Held(String),
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Message {
    pub role: Role,
    pub text: String,
    /// What the provider reads when it differs from what the transcript shows
    /// (a turn with attachments).
    pub prompt: Option<String>,
    pub error: bool,
    pub turn: String,
    #[serde(skip)]
    pub live: Live,
    pub steps: Vec<Step>,
    #[serde(skip)]
    pub thoughts_open: bool,
    pub sources: Vec<(String, String)>,
    pub draft: Option<String>,
    pub wrote_document: bool,
    /// The clarifying questionnaire this reply asks.
    pub card: Option<interview::Card>,
    /// What the assistant understood a write-shaped request to be about.
    pub concept: Option<Concept>,
    #[serde(skip)]
    pub concept_open: bool,
    /// When the reply started, on the app clock, and the whole turn's span once it ended.
    pub started: f64,
    pub duration: Option<f64>,
}

impl Message {
    pub fn user(text: String) -> Message {
        Message {
            role: Role::User,
            text,
            prompt: None,
            error: false,
            turn: String::new(),
            live: Live::Done,
            steps: vec![],
            thoughts_open: false,
            sources: vec![],
            draft: None,
            wrote_document: false,
            card: None,
            concept: None,
            concept_open: false,
            started: 0.0,
            duration: None,
        }
    }
}

#[derive(Default)]
pub struct Assistant {
    pub provider: Option<Provider>,
    pub provider_error: Option<String>,
    pub picker: Option<TextEdit>,
    pub models: Option<Result<Vec<String>, String>>,
    pub composer: TextEdit,
    pub attachments: Vec<Attachment>,
    /// "Ask clarifying questions": the next send asks for a questionnaire first.
    pub interview: bool,
    /// The open questionnaire's "Something else" row.
    pub other: TextEdit,
    /// A chosen file is being converted.
    pub attaching: bool,
    /// The composer's `@` picker: the `@query` as bytes of the composer, the items
    /// and the active row.
    pub mention: Option<(std::ops::Range<usize>, Vec<crate::mention::Item>, usize)>,
    sessions: HashMap<String, crate::chats::Sessions>,
    /// The Conversations list in the header.
    pub sessions_open: bool,
    pub document: Option<String>,
    turns: u64,
}

/// `pickDocumentPaths`: what MarkItDown converts. Rune's dialog returns one file a pick.
const ATTACHABLE: [&str; 19] = [
    "md", "markdown", "txt", "text", "html", "htm", "pdf", "docx", "pptx", "xlsx", "xls", "csv", "json", "xml", "epub",
    "rtf", "odt", "ods", "odp",
];

/// `pickDocumentPaths`: several files at once, documents first, then any file.
fn choose_attachment(_: &mut App, tx: &mut Tx) {
    let options = FileDialogOptions { title: "Attach documents".into(), ..Default::default() }
        .filter("Documents", &ATTACHABLE)
        .filter("All files", &["*"]);
    tx.open_files(options, |app: &mut App, answer, tx| match answer {
        Ok(Some(paths)) if !paths.is_empty() => attach_paths(app, paths, tx),
        Ok(_) => {}
        Err(e) => app.toast(format!("No file chooser is available: {e}"), true),
    });
}

/// `pickDocument`: each file through the sidecar's `/convert`, in the order picked;
/// a failure is a chip saying why, and a toast. The chips are added together and the
/// list kept to `MAX_ATTACHMENTS`.
pub fn attach_paths(app: &mut App, paths: Vec<std::path::PathBuf>, tx: &mut Tx) {
    app.assistant.attaching = true;
    tx.instant();
    app.run(move |ctx| {
        let converted: Vec<_> = paths
            .iter()
            .map(|path| {
                let name = path
                    .file_name()
                    .map_or_else(|| path.to_string_lossy().into_owned(), |n| n.to_string_lossy().into_owned());
                // Text, HTML, DOCX, PDF, CSV and JSON convert here; only the formats Rust
                // does not read (slides, spreadsheets, e-books) wake the pipeline.
                // Scanned PDFs are read with the bundled OCR model.
                let result = match quill_core::convert::to_markdown_with_ocr(path, &crate::ocr::pdf_engine()) {
                    Ok(quill_core::convert::Converted::Markdown(markdown)) => Ok(markdown),
                    Ok(quill_core::convert::Converted::Unsupported) => {
                        let _ = ctx.ensure_sidecar();
                        ctx.block(chat::convert_document(&path.to_string_lossy()))
                    }
                    Err(reason) => Err(reason),
                };
                (name, result)
            })
            .collect();
        Box::new(move |app: &mut App| {
            app.assistant.attaching = false;
            for (name, result) in converted {
                let item = match result {
                    Ok(markdown) => Attachment::picked(name, &markdown),
                    Err(e) => {
                        app.toast(e.clone(), true);
                        Attachment::failed(name, e)
                    }
                };
                app.assistant.attachments.push(item);
            }
            app.assistant.attachments.truncate(MAX_ATTACHMENTS);
        })
    });
}

/// The `.attachment-list` chips: name and size, or the reason it failed, and a remove button.
fn attachment_chips(t: &crate::theme::Theme, a: &Assistant) -> El {
    let mut list = row().key("attachment-list").gap(6.0).flex_wrap();
    for (i, file) in a.attachments.iter().enumerate() {
        let mut label = file.name.clone();
        match &file.error {
            Some(error) => label.push_str(&format!(": {error}")),
            None if file.size > 0 => label.push_str(&format!(" · {}", attachments::format_bytes(file.size))),
            None => {}
        }
        if file.truncated {
            label.push_str(if file.outline.is_empty() {
                " · first 12,000 characters"
            } else {
                " · shortened, outline kept"
            });
        }
        let mut chip = row()
            .key(format!("attachment-{i}"))
            .gap(4.0)
            .pl(8.0)
            .center_y()
            .radius(6.0)
            .border(1.0, if file.error.is_some() { t.danger } else { t.border })
            .child(
                text(label)
                    .font(ui::SMALL)
                    .color(if file.error.is_some() { t.danger } else { t.text2 })
                    .truncate()
                    .max_w(240.0),
            )
            .child(
                ui::button(t, &format!("attachment-remove-{i}"), "×", move |app, _| {
                    if i < app.assistant.attachments.len() {
                        app.assistant.attachments.remove(i);
                    }
                })
                .label(format!("Remove {}", file.name)),
            );
        if file.error.is_some() {
            chip = chip.role("alert");
        }
        list = list.child(chip);
    }
    list
}

/// `syncMention` in ChatComposer: an `@` at the start or after a space, then
/// letters, digits, spaces, `_` or `-` up to the caret.
fn sync_mention(app: &mut App) {
    let sources = editor::mention_sources(app);
    let composer = &app.assistant.composer;
    let (caret, end) = composer.range();
    app.assistant.mention = (caret == end)
        .then(|| crate::mention::query(&composer.text[..caret], true))
        .flatten()
        .and_then(|(chars, query)| {
            let items = crate::mention::filter(&sources, &query);
            let start = composer.text[..caret].char_indices().nth(chars.start).map_or(caret, |(b, _)| b);
            (!items.is_empty()).then_some((start..caret, items, 0))
        });
}

fn live_mention(a: &Assistant) -> Option<&(std::ops::Range<usize>, Vec<crate::mention::Item>, usize)> {
    let caret = a.composer.range();
    a.mention.as_ref().filter(|(query, ..)| caret == (query.end, query.end))
}

fn composer_key(app: &mut App, ev: &rune::KeyEvent, tx: &mut Tx) -> bool {
    if ev.mods.shift || ev.mods.cmd || ev.mods.ctrl || ev.mods.alt || live_mention(&app.assistant).is_none() {
        return false;
    }
    let Some((_, items, active)) = app.assistant.mention.as_mut() else { return false };
    let n = items.len();
    match ev.key {
        rune::Key::Down => *active = (*active + 1) % n,
        rune::Key::Up => *active = (*active + n - 1) % n,
        rune::Key::Enter | rune::Key::Tab => {
            let choice = *active;
            pick_mention(app, choice, tx);
        }
        rune::Key::Escape => app.assistant.mention = None,
        _ => return false,
    }
    true
}

/// `pickMention`: the `@query` becomes `@Label ` with the caret after it.
fn pick_mention(app: &mut App, choice: usize, _: &mut Tx) {
    let Some((query, items, _)) = app.assistant.mention.take() else { return };
    let Some(item) = items.get(choice) else { return };
    let composer = &mut app.assistant.composer;
    composer.set_selection(query.start, query.end);
    composer.insert(&format!("@{} ", item.label));
    composer.focused = true;
}

pub fn load_now(app: &mut App, ctx: &Ctx) {
    match ctx.block(providers::get_active(&ctx.pool)) {
        Ok(active) => app.assistant.provider = active,
        Err(e) => app.assistant.provider_error = Some(e.to_string()),
    }
}

/// `NON_CHAT_MODEL` in ChatPanel.jsx: listed by some providers, unusable for a chat turn.
const NON_CHAT: [&str; 3] = ["whisper", "orpheus", "prompt-guard"];

/// `modelOptions` then `filteredModels` in ChatPanel.jsx: the selected model first, then
/// what the provider lists (or has stored), without non-chat models, matching the search.
pub fn model_options(a: &Assistant) -> Vec<String> {
    let Some(p) = &a.provider else { return vec![] };
    let mut out = chat_models(p, a);
    let query = a.picker.as_ref().map(|q| q.text.trim().to_lowercase()).unwrap_or_default();
    if !query.is_empty() {
        out.retain(|o| o.to_lowercase().contains(&query));
    }
    out
}

/// `modelOptions` in SettingsPage.jsx: the default model, then the provider's live
/// list (when it was read for this provider) or its stored models, chat models only.
pub fn chat_models(p: &Provider, a: &Assistant) -> Vec<String> {
    let live = a.provider.as_ref().filter(|q| q.id == p.id).and(match &a.models {
        Some(Ok(live)) if !live.is_empty() => Some(live.clone()),
        _ => None,
    });
    let listed = live.unwrap_or_else(|| p.models.clone());
    let mut out: Vec<String> = Vec::new();
    for option in std::iter::once(p.default_model.clone()).chain(listed) {
        let lower = option.to_lowercase();
        let non_chat = option != p.default_model && NON_CHAT.iter().any(|n| lower.contains(n));
        if !option.is_empty() && !non_chat && !out.contains(&option) {
            out.push(option);
        }
    }
    out
}

fn trigger_label(a: &Assistant) -> String {
    match &a.provider {
        None => "Set up a provider…".into(),
        Some(p) if !p.default_model.is_empty() => p.default_model.clone(),
        Some(_) => match &a.models {
            None if a.picker.is_some() => "Reading models…",
            Some(Err(_)) => "Models unavailable",
            _ => "No models",
        }
        .into(),
    }
}

fn toggle_picker(app: &mut App, tx: &mut Tx) {
    if app.assistant.provider.is_none() {
        return crate::settings::open(app, tx);
    }
    if app.assistant.picker.take().is_none() {
        app.assistant.picker = Some(TextEdit::new(""));
        load_models(app);
        tx.focus("model-search", false);
    }
}

fn load_models(app: &mut App) {
    let Some(id) = app.assistant.provider.as_ref().map(|p| p.id.clone()) else { return };
    app.assistant.models = None;
    app.run(move |ctx| {
        let listed = ctx.block(quill_core::model_catalog::list(&ctx.pool, &id)).map_err(|e| e.to_string());
        Box::new(move |app: &mut App| {
            if app.assistant.provider.as_ref().is_some_and(|p| p.id == id) {
                app.assistant.models = Some(listed);
            }
        })
    });
}

/// `selectModel` in main.jsx: the choice becomes the active provider's default model.
fn choose_model(app: &mut App, model: String) {
    app.assistant.picker = None;
    let Some(id) = app.assistant.provider.as_ref().map(|p| p.id.clone()) else { return };
    app.run(move |ctx| {
        let patch = ProviderPatch { id, default_model: Some(model), ..Default::default() };
        let saved = ctx.block(providers::update(&ctx.pool, patch));
        Box::new(move |app: &mut App| match saved {
            Ok(p) => app.assistant.provider = Some(p),
            Err(e) => app.toast(format!("Could not switch the model: {e}"), true),
        })
    });
}

fn picker_view(t: &Theme, a: &Assistant, k: &Kit) -> El {
    let options = model_options(a);
    let current = a.provider.as_ref().map(|p| p.default_model.clone()).unwrap_or_default();
    let query = a.picker.as_ref().map(|q| q.text.trim().to_string()).unwrap_or_default();
    let first = options.first().cloned();
    let search = TextInput::new(a.picker.as_ref().unwrap_or(&TextEdit::new("")))
        .placeholder("Search models")
        .label("Search models")
        .on_edit(|app: &mut App| app.assistant.picker.get_or_insert_with(|| TextEdit::new("")))
        .on_submit(move |app: &mut App, _| {
            if let Some(m) = &first {
                choose_model(app, m.clone());
            }
        })
        .build(k)
        .key("model-search");
    let mut list = col().key("model-list").role("listbox").label("AI model").w_full().gap(2.0).focus_group();
    if a.models.is_none() {
        list = list.child(text("Reading models…").font(ui::SMALL).color(t.text3).px(10.0));
    }
    for (i, option) in options.iter().enumerate() {
        let selected = *option == current;
        let pick = option.clone();
        list = list.child(
            row()
                .key(format!("model-option-{i}"))
                .role("option")
                .label(option.clone())
                .checked(selected)
                .focusable(true)
                .w_full()
                .h(30.0)
                .px(10.0)
                .gap(8.0)
                .center_y()
                .justify_between()
                .radius(3.0)
                .hover(t.hover)
                .focus_ring(2.0, 1.0, t.focus)
                .pressable_app(move |app: &mut App| choose_model(app, pick.clone()))
                .child(text(option.clone()).font(ui::SMALL).color(t.text1).truncate().a11y_hidden())
                .child(if selected { el().size(6.0, 6.0).radius(3.0).fill(t.publish) } else { el() }),
        );
    }
    if options.is_empty() && !query.is_empty() {
        list = list.child(text(format!("No models match “{query}”.")).font(ui::SMALL).color(t.text3).px(10.0));
    }
    if let Some(Err(e)) = &a.models {
        list = list
            .child(text(e.clone()).key("models-error").font(ui::SMALL).color(t.danger).px(10.0).wrap())
            .child(ui::button(t, "models-retry", "Try again", |app, _| load_models(app)));
    }
    list = list.child(el().h(1.0).w_full().fill(t.border)).child(ui::button(
        t,
        "models-connect",
        "Connect a provider…",
        |app, tx| {
            app.assistant.picker = None;
            crate::settings::open(app, tx)
        },
    ));
    col()
        .key("model-popover")
        .w_full()
        .padding(10.0)
        .gap(8.0)
        .fill(t.chat)
        .border_sides([0.0, 0.0, 1.0, 0.0], t.border)
        .modal(true, |app: &mut App| app.assistant.picker = None)
        .child(search)
        .child(list)
}

pub fn open_document(app: &mut App, id: &str) {
    app.assistant.document = Some(id.to_string());
    app.assistant.composer = TextEdit::new("");
    app.assistant.sessions_open = false;
    if !app.assistant.sessions.contains_key(id) {
        let now = crate::local::now_ms();
        let loaded = match &app.data_dir {
            Some(dir) => crate::chats::load(dir, id, now),
            None => crate::chats::Sessions::fresh(now),
        };
        app.assistant.sessions.insert(id.to_string(), loaded);
    }
}

pub fn messages(a: &Assistant) -> &[Message] {
    a.document
        .as_ref()
        .and_then(|d| a.sessions.get(d))
        .and_then(crate::chats::Sessions::active)
        .map(|s| s.messages.as_slice())
        .unwrap_or_default()
}

/// Writes the conversations of the document holding `turn`, or the open one.
fn save_chats(app: &App, turn: Option<&str>) {
    let doc = match turn {
        Some(turn) => app
            .assistant
            .sessions
            .iter()
            .find(|(_, s)| s.sessions.iter().any(|c| c.messages.iter().any(|m| m.turn == turn)))
            .map(|(d, _)| d.clone()),
        None => app.assistant.document.clone(),
    };
    if let Some(doc) = doc
        && let Some(sessions) = app.assistant.sessions.get(&doc)
    {
        crate::chats::save(app, &doc, sessions);
    }
}

/// `startNewChat`, `switchSession` and `removeSession`; refused while a reply runs.
fn manage_sessions(app: &mut App, change: impl FnOnce(&mut crate::chats::Sessions, i64)) {
    if busy(&app.assistant) {
        return;
    }
    let Some(doc) = app.assistant.document.clone() else { return };
    let Some(sessions) = app.assistant.sessions.get_mut(&doc) else { return };
    change(sessions, crate::local::now_ms());
    app.assistant.composer = TextEdit::new("");
    app.assistant.attachments.clear();
    save_chats(app, None);
}

fn sessions_view(t: &Theme, a: &Assistant) -> El {
    let Some(sessions) = a.document.as_ref().and_then(|d| a.sessions.get(d)) else { return el() };
    let now = crate::local::now_ms();
    let ordered = sessions.ordered();
    let mut list = col()
        .key("session-list")
        .role("listbox")
        .label("Chats")
        .w_full()
        .gap(2.0)
        .padding(8.0)
        .border_sides([0.0, 0.0, 1.0, 0.0], t.border)
        .child(
            row()
                .w_full()
                .justify_between()
                .child(text("Chats").font(ui::LABEL).color(t.text1))
                .child(text(ordered.len().to_string()).font(ui::SMALL).color(t.text3)),
        );
    for (i, s) in ordered.iter().enumerate() {
        let (id, gone) = (s.id.clone(), s.id.clone());
        let active = s.id == sessions.active_id;
        let n = s.messages.len();
        let mut line = row().key(format!("session-{i}")).w_full().gap(6.0).center_y().child(
            col()
                .key(format!("session-pick-{i}"))
                .role("option")
                .label(s.title.clone())
                .checked(active)
                .focusable(true)
                .grow(1.0)
                .min_w(0.0)
                .padding(6.0)
                .radius(4.0)
                .fill(if active { t.active } else { rune::Color::TRANSPARENT })
                .hover(t.hover)
                .focus_ring(2.0, 1.0, t.focus)
                .pressable_app(move |app: &mut App| {
                    manage_sessions(app, |s, _| s.switch(&id));
                    app.assistant.sessions_open = false;
                })
                .child(text(s.title.clone()).font(ui::SMALL).color(t.text1).truncate().a11y_hidden())
                .child(
                    text(format!(
                        "{n} {} · {}",
                        if n == 1 { "message" } else { "messages" },
                        crate::chats::age(s.updated_at, now)
                    ))
                    .font(ui::SMALL)
                    .color(t.text3)
                    .a11y_hidden(),
                ),
        );
        if sessions.sessions.len() > 1 {
            line = line.child(
                ui::button(t, &format!("session-delete-{i}"), "Delete", move |app, _| {
                    manage_sessions(app, |s, now| s.delete(&gone, now))
                })
                .label(format!("Delete {}", s.title)),
            );
        }
        list = list.child(line);
    }
    list.child(ui::button(t, "session-new", "New chat", |app, _| {
        manage_sessions(app, |s, now| s.start(now));
        app.assistant.sessions_open = false;
    }))
}

fn busy(a: &Assistant) -> bool {
    messages(a).iter().any(|m| m.live != Live::Done)
}

fn find_turn<'a>(app: &'a mut App, turn: &str) -> Option<&'a mut Message> {
    app.assistant
        .sessions
        .values_mut()
        .flat_map(|s| s.sessions.iter_mut())
        .flat_map(|s| s.messages.iter_mut())
        .find(|m| !m.turn.is_empty() && m.turn == turn)
}

pub fn send(app: &mut App, prompt: String, tx: &mut Tx) {
    let value = prompt.trim().to_string();
    if app.assistant.document.is_none() {
        return;
    }
    let readable = app.assistant.attachments.iter().any(|a| !a.text.is_empty());
    if (value.is_empty() && !readable) || busy(&app.assistant) {
        return;
    }
    // The transcript shows the files' names; the provider gets their contents.
    let files = std::mem::take(&mut app.assistant.attachments);
    let quoted = attachments::prompt(&files);
    let names = files.iter().map(|a| a.name.as_str()).collect::<Vec<_>>().join(", ");
    let joined =
        |parts: [&str; 2], sep: &str| parts.into_iter().filter(|p| !p.is_empty()).collect::<Vec<_>>().join(sep);
    let prompt = joined([&value, &quoted], "\n\n");
    let shown = joined([&value, &if files.is_empty() { String::new() } else { format!("Attached: {names}") }], "\n");
    if app.assistant.interview {
        ask_questions(app, shown, prompt, tx);
    } else {
        dispatch(app, shown, prompt, tx);
    }
}

/// Puts the reader's message and a running reply in the transcript, and returns
/// the reply's turn id, the draft and the history the provider reads.
fn begin_turn(app: &mut App, shown: String, prompt: String, tx: &mut Tx) -> Option<(String, String, Vec<ChatTurn>)> {
    let doc = app.assistant.document.clone()?;
    app.assistant.turns += 1;
    let turn = format!("native-{}-{}", std::process::id(), app.assistant.turns);
    let draft = editor::markdown(app);
    let started = app.now;
    let sessions =
        app.assistant.sessions.entry(doc).or_insert_with(|| crate::chats::Sessions::fresh(crate::local::now_ms()));
    let current = sessions.active_mut();
    current.updated_at = crate::local::now_ms();
    let session = &mut current.messages;
    session.push(Message { prompt: (prompt != shown).then_some(prompt), ..Message::user(shown) });
    if current.title == "New conversation" {
        current.title = crate::chats::title_for(&current.messages);
    }
    let session = &mut current.messages;
    let history: Vec<ChatTurn> = session
        .iter()
        .filter(|m| !m.error && !m.text.is_empty())
        .map(|m| ChatTurn {
            role: if m.role == Role::User { "user" } else { "assistant" }.into(),
            content: m.prompt.clone().unwrap_or_else(|| m.text.clone()),
        })
        .collect();
    session.push(Message {
        role: Role::Assistant,
        turn: turn.clone(),
        live: Live::Running,
        started,
        ..Message::user(String::new())
    });
    app.assistant.composer.clear();
    tx.scroll_to_bottom("assistant-messages");
    save_chats(app, None);
    Some((turn, draft, history))
}

/// Tools > Format with the assistant: the web panel's `quill:ai-format` turn, a FORMAT task
/// with its own words, so the reply writes the formatted document back.
pub fn format_document(app: &mut App, tx: &mut Tx) {
    let prompt = "Format this document: tidy the Markdown, fix the spacing and keep every fact, name and number exactly as written. Return the formatted document only.".to_string();
    if !app.show_assistant {
        app.set_panel(false, true);
    }
    dispatch_task(app, prompt.clone(), prompt, Some("FORMAT".into()), tx);
}

fn dispatch(app: &mut App, shown: String, prompt: String, tx: &mut Tx) {
    dispatch_task(app, shown, prompt, None, tx);
}

fn dispatch_task(app: &mut App, shown: String, prompt: String, task: Option<String>, tx: &mut Tx) {
    let readout = concept::wanted(&prompt).then(|| prompt.clone());
    let profile = app.writing.writing_profile.clone();
    let document = app.editor.as_ref().map(|e| e.id.clone());
    let query = prompt.clone();
    let Some((turn, draft, history)) = begin_turn(app, shown, prompt, tx) else { return };
    app.run(move |ctx| {
        let (pool, outbox) = (ctx.pool.clone(), ctx.outbox.clone());
        let embed = ctx.embed;
        // Alongside the turn, never before it: the write does not wait on a card,
        // and a failed readout is simply absent.
        if let Some(prompt) = readout {
            let (pool, outbox, turn, draft) = (pool.clone(), outbox.clone(), turn.clone(), draft.clone());
            ctx.rt.spawn(async move {
                let read = chat::concept(&pool, &prompt, &draft).await.ok().and_then(|v| concept::parse(&v));
                outbox.post(Box::new(move |app: &mut App| {
                    if let (Some(read), Some(m)) = (read, find_turn(app, &turn)) {
                        m.concept = Some(read);
                    }
                }));
            });
        }
        ctx.rt.spawn(async move {
            let answered = async {
                let provider = chat::resolve_provider(&pool).await?;
                let profile = quill_core::workspace::guidance(&pool, document.as_deref(), &query, &profile).await;
                let options = ChatOptions {
                    draft: Some(draft.clone()),
                    writing_profile: Some(profile),
                    task,
                    ..Default::default()
                };
                let events = outbox.clone();
                let mut emit = |channel: &str, event: Value| {
                    let channel = channel.to_string();
                    events.post(Box::new(move |app: &mut App| on_event(app, &channel, &event)));
                };
                // Rust routes the turn and runs its task: small talk, explaining or searching the
                // draft and formatting are one model call; writing, rewriting, critiquing and
                // research are composed from the engines. The turn is registered under its id so
                // the pause, play and stop buttons reach it.
                let events = outbox.clone();
                let live = quill_core::pipeline::begin_turn(&turn, move |channel, event| {
                    let channel = channel.to_string();
                    events.post(Box::new(move |app: &mut App| on_event(app, &channel, &event)));
                });
                let mut services = quill_core::pipeline::Services {
                    embed,
                    control: live.control(),
                    pool: Some(&pool),
                    answerer: None,
                    search_base: None,
                    ocr: Some(crate::ocr::pdf_engine()),
                };
                quill_core::pipeline::answer_turn(
                    &turn,
                    &provider,
                    &history,
                    &draft,
                    &options,
                    &mut services,
                    &mut emit,
                )
                .await
            }
            .await
            .map_err(|e| e.to_string());
            outbox.post(Box::new(move |app: &mut App| finish(app, &turn, answered)));
        });
        Box::new(|_: &mut App| {})
    });
}

/// The prompt inspector: what `/prompt` said about the request, while it is open.
#[derive(Clone, Debug, PartialEq)]
pub struct Inspect {
    pub prompt: String,
    pub state: Result<Option<Value>, String>,
}

/// `PromptInspector`: the request in the composer, or the last one asked, as a turn
/// would carry it. Opening it sends nothing to a model.
fn open_inspector(app: &mut App) {
    let typed = app.assistant.composer.text.trim().to_string();
    let prompt = if typed.is_empty() {
        messages(&app.assistant).iter().rev().find(|m| m.role == Role::User).map(|m| m.text.clone()).unwrap_or_default()
    } else {
        typed
    };
    let profile = app.writing.writing_profile.clone();
    let document = app.editor.as_ref().map(|e| e.id.clone());
    app.dialog = crate::dialogs::Dialog::Prompt(Box::new(Inspect { prompt: prompt.clone(), state: Ok(None) }));
    app.run(move |ctx| {
        let profile = ctx.block(quill_core::workspace::guidance(&ctx.pool, document.as_deref(), &prompt, &profile));
        let got = ctx.block(chat::prompt_info(&prompt, "auto", "", &profile)).map_err(|e| e.to_string());
        Box::new(move |app: &mut App| {
            if let crate::dialogs::Dialog::Prompt(open) = &mut app.dialog
                && open.prompt == prompt
            {
                open.state = got.map(Some);
            }
        })
    });
}

fn inspector_block(t: &Theme, key: &str, label: &str, meta: Option<String>, value: String) -> El {
    let mut head = row().w_full().justify_between().child(text(label.to_uppercase()).font(ui::SMALL).color(t.text2));
    if let Some(meta) = meta {
        head = head.child(text(meta).font(ui::SMALL).color(t.text3));
    }
    col().key(key.to_string()).w_full().gap(5.0).child(head).child(
        col()
            .w_full()
            .max_h(190.0)
            .scroll(rune::ScrollSpec { stick_bottom: false })
            .padding(10.0)
            .radius(9.0)
            .fill(t.hover)
            .border(1.0, t.border)
            .child(text(value).font(ui::MONO).color(t.text1).wrap().selectable(true)),
    )
}

pub fn inspector_view(t: &Theme, inspect: &Inspect) -> El {
    let mut c = col().w_full().gap(12.0).child(
        text("The type rule and writing profile sent with this request, and the document type they resolve to. Provider keys and the full system prompt are not shown.")
            .font(ui::SMALL)
            .color(t.text3)
            .wrap(),
    );
    match &inspect.state {
        Ok(None) => c = c.child(text("Loading…").key("prompt-loading").font(ui::SMALL).color(t.text3)),
        Err(e) => c = c.child(text(e.clone()).key("prompt-error").role("alert").font(ui::SMALL).color(t.danger).wrap()),
        Ok(Some(data)) => {
            let field = |key: &str| data[key].as_str().map(str::trim).unwrap_or_default().to_string();
            let inferred = field("inferred_type");
            let (rule, profile) = (field("type_rule"), field("writing_profile"));
            let doc_type = field("document_type");
            let source = field("profile_source");
            c = c
                .child(inspector_block(
                    t,
                    "prompt-type",
                    "Document type",
                    Some(if inferred.is_empty() {
                        "set explicitly or by kind".into()
                    } else {
                        format!("inferred: {inferred}")
                    }),
                    if doc_type.is_empty() { "auto".into() } else { doc_type },
                ))
                .child(inspector_block(
                    t,
                    "prompt-rule",
                    "Type rule",
                    None,
                    if rule.is_empty() { "No type rule applies.".into() } else { rule },
                ))
                .child(inspector_block(
                    t,
                    "prompt-profile",
                    "Writing profile",
                    Some(if source.is_empty() { "none".into() } else { source }),
                    if profile.is_empty() { "No writing profile applies.".into() } else { profile },
                ));
        }
    }
    c
}

/// `askQuestions`: the same history, answered with a questionnaire instead of prose.
fn ask_questions(app: &mut App, shown: String, prompt: String, tx: &mut Tx) {
    let Some((turn, draft, history)) = begin_turn(app, shown, prompt, tx) else { return };
    app.run(move |ctx| {
        let asked = ctx
            .block(chat::questionnaire(&ctx.pool, &history, &draft, false))
            .map_err(|e| e.to_string())
            .and_then(|payload| interview::parse(&payload));
        Box::new(move |app: &mut App| {
            if let Err(e) = &asked {
                app.toast(e.clone(), true);
            }
            app.assistant.other.clear();
            let now = app.now;
            let Some(m) = find_turn(app, &turn) else { return };
            settle(m, now);
            match asked {
                Ok(questions) => {
                    m.text =
                        "A few decisions will change the result. Pick the closest answers, or type your own.".into();
                    m.card = Some(interview::Card::new(questions));
                }
                Err(_) => {
                    m.text = "Could not prepare the questions. Try sending the request again.".into();
                    m.error = true;
                }
            }
            save_chats(app, Some(&turn));
        })
    });
}

/// A press on the open card: `Some(label)` picks an option, `None` is Skip, Next
/// or Enter in "Something else" (whose text counts only then).
fn answer_step(app: &mut App, turn: &str, label: Option<String>, typed: bool, tx: &mut Tx) {
    let other = app.assistant.other.text.clone();
    let Some(card) = find_turn(app, turn).and_then(|m| m.card.as_mut()).filter(|c| c.answers.is_none()) else { return };
    let step = card.step;
    let done = match label {
        Some(label) => card.choose(&label),
        None => card.advance(typed.then_some(other.as_str())),
    };
    let Some(answers) = card.answers.clone().filter(|_| done) else {
        if card.step != step {
            app.assistant.other.clear();
        }
        return;
    };
    app.assistant.other.clear();
    app.assistant.interview = false;
    let original = messages(&app.assistant)
        .iter()
        .rev()
        .find(|m| m.role == Role::User && !m.text.is_empty())
        .map(|m| m.text.clone())
        .unwrap_or_default();
    let body = interview::amendment(&original, &answers);
    dispatch(app, body.clone(), body, tx);
}

fn card_view(t: &Theme, k: &Kit, other: &TextEdit, m: &Message, card: &interview::Card) -> El {
    let mut c = col().key("interview-card").w_full().gap(6.0).padding(10.0).radius(6.0).border(1.0, t.border);
    if let Some(answers) = &card.answers {
        c = c.child(text("✓ Answers sent").font(ui::SMALL).color(t.text2));
        for (header, picked) in answers.iter().filter(|(_, p)| !p.is_empty()) {
            c = c.child(text(format!("{header} {}", picked.join("; "))).font(ui::SMALL).color(t.text2).wrap());
        }
        return c;
    }
    let q = card.current();
    c = c
        .child(
            row()
                .w_full()
                .justify_between()
                .child(text(q.header.clone()).font(ui::SMALL).color(t.text3))
                .child(text(format!("{} of {}", card.step + 1, card.questions.len())).font(ui::SMALL).color(t.text3)),
        )
        .child(text(q.question.clone()).key("interview-question").font(ui::LABEL).color(t.text1).wrap());
    let mut options = col().key("interview-options").role(if q.multi { "group" } else { "radiogroup" }).gap(4.0);
    for (i, (label, description)) in q.options.iter().enumerate() {
        let on = card.chosen().contains(label);
        let (turn, pick) = (m.turn.clone(), label.clone());
        let mut copy = col().grow(1.0).child(text(label.clone()).font(ui::BODY).color(t.text1).wrap());
        if !description.is_empty() {
            copy = copy.child(text(description.clone()).font(ui::SMALL).color(t.text3).wrap());
        }
        let mut option = row()
            .key(format!("interview-option-{i}"))
            .role("button")
            .label(label.clone())
            .checked(on)
            .focusable(true)
            .w_full()
            .gap(8.0)
            .padding(8.0)
            .center_y()
            .radius(4.0)
            .hover(t.hover)
            .focus_ring(2.0, 1.0, t.focus)
            .pressable(move |app: &mut App, tx| answer_step(app, &turn, Some(pick.clone()), false, tx))
            .child(text(format!("{}", i + 1)).font(ui::SMALL).color(t.text3).a11y_hidden())
            .child(copy);
        if on {
            option = option.fill(t.active).child(text("✓").font(ui::SMALL).color(t.text1).a11y_hidden());
        }
        options = options.child(option);
    }
    let submit = m.turn.clone();
    options = options.child(
        TextInput::new(other)
            .placeholder("Something else")
            .label("Something else")
            .on_edit(|app: &mut App| &mut app.assistant.other)
            .on_submit(move |app: &mut App, tx| answer_step(app, &submit, None, true, tx))
            .build(k)
            .key("interview-other"),
    );
    let (skip, next) = (m.turn.clone(), m.turn.clone());
    let mut actions = row()
        .gap(6.0)
        .child(ui::button(t, "interview-skip", "Skip", move |app, tx| answer_step(app, &skip, None, false, tx)));
    if q.multi {
        let label = if card.step + 1 < card.questions.len() { "Next" } else { "Finish" };
        actions = actions
            .child(ui::primary(t, "interview-next", label, move |app, tx| answer_step(app, &next, None, true, tx)));
    }
    c.child(options).child(actions)
}

fn on_event(app: &mut App, channel: &str, event: &Value) {
    let Some(turn) = event["turnId"].as_str() else { return };
    let Some(message) = find_turn(app, turn) else { return };
    match channel {
        "quill://chat-stage" => {
            if let Some(entry) = stage_entry(event)
                && !message.steps.iter().any(|s| s.step == entry.step)
            {
                message.steps.push(entry);
            }
        }
        "quill://chat-draft" => message.draft = event["markdown"].as_str().map(str::to_string),
        "quill://chat-control" => {
            message.live = match event["state"].as_str() {
                Some("paused") => Live::Paused,
                Some("error") => Live::Held(event["reason"].as_str().unwrap_or("The model stopped").to_string()),
                _ => Live::Running,
            }
        }
        _ => {}
    }
}

/// A turn has ended, however it ended: the trace keeps its whole span.
fn settle(message: &mut Message, now: f64) {
    message.live = Live::Done;
    message.duration = Some((now - message.started).max(0.0));
}

/// Keeps the clock and the orb moving while a turn runs: wakes the window again
/// and reports the change, so the view is drawn at the new time.
pub fn tick(app: &mut App, now: f64, tx: &mut Tx) -> bool {
    let running = busy(&app.assistant);
    if running {
        tx.wake_at(now + if app.writing.reduce_motion { 0.1 } else { 1.0 / 30.0 });
    }
    running
}

/// `fmt` in ThoughtLine.jsx, from seconds.
pub fn format_elapsed(seconds: f64) -> String {
    let ds = (seconds.max(0.0) * 10.0).floor() as u64;
    if ds < 600 {
        format!("{:.1}s", ds as f64 / 10.0)
    } else {
        format!("{}m {:.1}s", ds / 600, (ds % 600) as f64 / 10.0)
    }
}

/// `orbStateFor`: which ThinkingOrb state matches the newest step.
pub fn orb_state(steps: &[Step]) -> &'static str {
    let last = steps.last().map(|s| s.step.to_lowercase()).unwrap_or_default();
    let has = |words: &[&str]| words.iter().any(|w| last.contains(w));
    if last.is_empty() {
        "breathing"
    } else if has(&["sleuth", "search", "searxng", "the web", "source"]) {
        "searching"
    } else if has(&["writ", "draft", "assembl"]) {
        "composing"
    } else if has(&["check", "plagiar", "ground", "coheren"]) {
        "solving"
    } else if has(&["plan", "lay out", "outline", "section"]) {
        "weaving"
    } else if has(&["subject", "concept", "thinking it"]) {
        "shaping"
    } else {
        "working"
    }
}

/// The ThinkingOrb beside the typing label: the package's 64px preset for the state,
/// shown at 28px, its dots painted far to near in the dark themes' mirrored ink.
/// Under Reduce motion, or once the turn stops, it holds the frame the package shows
/// for reduced motion (`t = 0.6`). Decorative, as the web hides its canvas from readers.
fn orb(state: &str, now: f64, still: bool) -> El {
    const SIZE: f64 = 64.0;
    const SHOWN: f64 = 28.0;
    let (mode, speed, opts) = crate::orb::resolve(state);
    let frame = crate::orb::frame(mode, SIZE, if still { 0.6 } else { now * speed }, &opts);
    let s = SHOWN / SIZE;
    let ink = |white: f64, alpha: f64| {
        let g = ((1.0 - white.clamp(0.0, 1.0)) * 255.0).round() as u8;
        rune::Color::srgba_u8(g, g, g, (alpha.clamp(0.0, 1.0) * 255.0).round() as u8)
    };
    let point = |key: String, x: f64, y: f64, r: f64, colour: rune::Color| {
        el().key(key)
            .absolute(((x - r) * s) as f32, ((y - r) * s) as f32)
            .w((2.0 * r * s) as f32)
            .h((2.0 * r * s) as f32)
            .radius((r * s) as f32)
            .fill(colour)
    };
    let mut canvas = el().key("assistant-orb").w(SHOWN as f32).h(SHOWN as f32).a11y_hidden();
    for (i, l) in frame.lines.iter().enumerate() {
        let steps = ((l.x2 - l.x1).hypot(l.y2 - l.y1) / l.w).ceil().max(1.0) as usize;
        for k in 0..=steps {
            let f = k as f64 / steps as f64;
            let (x, y) = (l.x1 + (l.x2 - l.x1) * f, l.y1 + (l.y2 - l.y1) * f);
            canvas = canvas.child(point(format!("l{i}-{k}"), x, y, l.w / 2.0, ink(l.white, l.a)));
        }
    }
    for (i, d) in frame.dots.iter().enumerate() {
        canvas = canvas.child(point(format!("d{i}"), d.x, d.y, d.r, ink(d.white, d.a)));
    }
    canvas
}

fn finish(app: &mut App, turn: &str, answered: Result<ChatReply, String>) {
    finish_reply(app, turn, answered);
    save_chats(app, Some(turn));
}

fn finish_reply(app: &mut App, turn: &str, answered: Result<ChatReply, String>) {
    let now = app.now;
    let Some(message) = find_turn(app, turn) else { return };
    settle(message, now);
    match answered {
        Ok(reply) => {
            message.wrote_document =
                reply.wrote_document && matches!(reply.task.as_str(), "WRITE" | "REWRITE" | "FORMAT");
            message.draft = message.wrote_document.then(|| reply.reply.clone());
            message.text = reply.reply;
            message.sources = reply.sources.into_iter().map(|s| (s.title, s.url)).collect();
        }
        // The stop button has already said so.
        Err(e) if e == quill_core::pipeline::CANCELLED => {}
        Err(e) => {
            message.text = e;
            message.error = true;
        }
    }
}

fn control(app: &mut App, turn: String, action: &'static str) {
    // A turn that just ended is no longer registered; the button then has nothing to do.
    quill_core::pipeline::control_turn(&turn, action);
    if action == "cancel" {
        let now = app.now;
        if let Some(m) = find_turn(app, &turn) {
            settle(m, now);
            m.error = true;
            m.text = "Stopped.".into();
            save_chats(app, Some(&turn));
        }
    }
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Step {
    pub step: String,
    pub took: f64,
    pub event: String,
    pub data: Option<Value>,
}

fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|n| n != 0.0),
        Value::String(s) => !s.is_empty(),
        _ => true,
    }
}

fn js_string(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

/// `Number(x) || 0`, printed as JavaScript prints it.
fn count(v: &Value) -> String {
    let n = match v {
        Value::Number(n) => n.as_f64().unwrap_or(0.0),
        Value::String(s) => s.trim().parse().unwrap_or(0.0),
        Value::Bool(b) => f64::from(u8::from(*b)),
        _ => 0.0,
    };
    let n = if n.is_finite() { n } else { 0.0 };
    if n.fract() == 0.0 { format!("{}", n as i64) } else { n.to_string() }
}

/// `stageEntry` in ChatPanel.jsx: a stage or an evidence event as one trace row.
pub fn stage_entry(payload: &Value) -> Option<Step> {
    let step = payload["step"].as_str().unwrap_or_default().trim();
    let event = payload["event"].as_str().unwrap_or_default().trim().to_string();
    let data = payload.get("data").filter(|d| d.is_object()).cloned();
    if step.is_empty() && event.is_empty() {
        return None;
    }
    let field = |key: &str| data.as_ref().map(|d| &d[key]).filter(|v| truthy(v)).map(js_string);
    let label = if !step.is_empty() {
        step.to_string()
    } else {
        match event.as_str() {
            "grounding" => match field("section") {
                Some(section) => format!("Checked “{section}” against its sources"),
                None => "Checked the draft against its sources".into(),
            },
            "section" => format!("Reviewed “{}”", field("section").unwrap_or_else(|| "a section".into())),
            "structure" => "Checked the document structure".into(),
            "write_gate" => "Checked the draft for placeholders".into(),
            "drift" => format!("Research drift: {}", field("signal").unwrap_or_else(|| "signal".into())),
            "entity" => format!("Resolved {}", field("detail").unwrap_or_else(|| "the subject".into())),
            _ => event.clone(),
        }
    };
    let took = payload["took"].as_f64().filter(|n| n.is_finite()).unwrap_or(0.0);
    Some(Step { step: label, took, event, data })
}

/// `evidenceText` in ChatPanel.jsx: the numbers behind an evidence row.
pub fn evidence_text(entry: &Step) -> String {
    let Some(data) = &entry.data else { return String::new() };
    let present = |key: &str| !data[key].is_null();
    match entry.event.as_str() {
        "grounding" => {
            let mut parts = vec![];
            if present("claims") {
                let n = count(&data["claims"]);
                parts.push(format!("{n} claim{}", if n == "1" { "" } else { "s" }));
            }
            if present("corroborated") {
                parts.push(format!("{} corroborated", count(&data["corroborated"])));
            }
            if count(&data["unverified"]) != "0" {
                parts.push(format!("{} unverified", count(&data["unverified"])));
            }
            parts.join(" · ")
        }
        "write_gate" => {
            let p = count(&data["placeholder"]);
            format!("{} written · {p} placeholder{}", count(&data["written"]), if p == "1" { "" } else { "s" })
        }
        "structure" => {
            if truthy(&data["ok"]) {
                return "complete".into();
            }
            match data["missing"].as_array().filter(|m| !m.is_empty()) {
                Some(missing) => format!("missing: {}", missing.iter().map(js_string).collect::<Vec<_>>().join(", ")),
                None => "incomplete".into(),
            }
        }
        "section" => [
            if truthy(&data["verdict"]) { js_string(&data["verdict"]) } else { String::new() },
            if present("words") { format!("{} words", count(&data["words"])) } else { String::new() },
        ]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" · "),
        "drift" if truthy(&data["signal"]) => js_string(&data["signal"]),
        "entity" if truthy(&data["detail"]) => js_string(&data["detail"]),
        _ => String::new(),
    }
}

fn thoughts(t: &Theme, i: usize, m: &Message) -> El {
    let turn = m.turn.clone();
    let open = m.thoughts_open;
    let mut c = col().key(format!("thoughts-{i}")).w_full().gap(3.0).child(
        row()
            .key(format!("thoughts-toggle-{i}"))
            .role("button")
            .label("Thought process")
            .expanded(open)
            .focusable(true)
            .gap(6.0)
            .px(6.0)
            .py(3.0)
            .radius(4.0)
            .hover(t.hover)
            .focus_ring(2.0, 1.0, t.focus)
            .pressable_app(move |app: &mut App| {
                if let Some(m) = find_turn(app, &turn) {
                    m.thoughts_open = !m.thoughts_open;
                }
            })
            .child(text(if open { "▾" } else { "▸" }).font(ui::SMALL).color(t.text3).a11y_hidden())
            .child(text("Thought process").font(ui::SMALL).color(t.text3).a11y_hidden())
            .child(
                text(m.duration.map(format_elapsed).unwrap_or_default())
                    .key(format!("thoughts-duration-{i}"))
                    .font(ui::SMALL)
                    .color(t.text3)
                    .a11y_hidden(),
            ),
    );
    if open {
        for step in &m.steps {
            let took = if step.took > 0.0 { format!("{:.1}s", step.took) } else { String::new() };
            c = c.child(
                row()
                    .w_full()
                    .gap(8.0)
                    .pl(14.0)
                    .justify_between()
                    .child(text(step.step.clone()).font(ui::SMALL).color(t.text2).wrap().grow(1.0))
                    .child(text(took).font(ui::MONO).color(t.text3)),
            );
        }
    }
    for note in m.steps.iter().map(evidence_text).filter(|n| !n.is_empty()) {
        c = c.child(text(format!("• {note}")).font(ui::SMALL).color(t.text3).pl(14.0).wrap());
    }
    c
}

fn bubble(t: &Theme, k: &Kit, a: &Assistant, (now, still): (f64, bool), i: usize, m: &Message) -> El {
    let user = m.role == Role::User;
    let r = row().key(format!("msg-{i}")).w_full();
    if user {
        let body = text(m.text.clone()).font(ui::BODY).color(t.text1).wrap().selectable(true);
        return r.justify_end().child(col().max_w(320.0).px(12.0).py(8.0).radius(3.0).fill(t.active).child(body));
    }
    let mut c = col().w_full().gap(6.0).role(if m.error { "alert" } else { "article" });
    if m.live != Live::Done {
        let status = match &m.live {
            Live::Paused => "Paused".to_string(),
            Live::Held(reason) => format!("Waiting: {reason}"),
            _ => m.steps.last().map(|s| s.step.clone()).unwrap_or_else(|| "Thinking…".into()),
        };
        let running = m.live == Live::Running;
        c = c.child(
            row()
                .gap(8.0)
                .center_y()
                .child(orb(orb_state(&m.steps), now, still || !running))
                .child(
                    text(status).key("assistant-status").role("status").font(ui::BODY).color(t.text2).wrap().grow(1.0),
                )
                .child(
                    text(if running { format_elapsed(now - m.started) } else { String::new() })
                        .key("assistant-timer")
                        .font(ui::SMALL)
                        .color(t.text3)
                        .a11y_hidden(),
                ),
        );
        for step in m.steps.iter().rev().skip(1).take(4) {
            c = c.child(text(step.step.clone()).font(ui::SMALL).color(t.text3).wrap());
        }
        let turn = m.turn.clone();
        let (pause, stop) = (turn.clone(), turn);
        let paused = matches!(m.live, Live::Paused | Live::Held(_));
        c = c.child(
            row()
                .gap(4.0)
                .child(ui::button(t, "assistant-pause", if paused { "Resume" } else { "Pause" }, move |app, _| {
                    control(app, pause.clone(), if paused { "resume" } else { "pause" })
                }))
                .child(ui::button(t, "assistant-stop", "Stop", move |app, _| control(app, stop.clone(), "cancel"))),
        );
        return r.child(c);
    }
    c = c.child(
        text(m.text.clone()).font(ui::BODY).color(if m.error { t.danger } else { t.text1 }).wrap().selectable(true),
    );
    if let Some(card) = &m.card {
        c = c.child(card_view(t, k, &a.other, m, card));
    }
    if let Some(read) = &m.concept {
        let turn = m.turn.clone();
        c = c.child(concept::card(
            t,
            &format!("concept-{i}"),
            read,
            m.concept_open,
            Some(Box::new(move |app: &mut App| {
                if let Some(m) = find_turn(app, &turn) {
                    m.concept_open = !m.concept_open;
                }
            })),
        ));
    }
    if !m.steps.is_empty() {
        c = c.child(thoughts(t, i, m));
    }
    for (title, url) in &m.sources {
        c = c.child(text(format!("{title} · {url}")).font(ui::SMALL).color(t.text3).truncate());
    }
    if let (true, Some(draft)) = (m.wrote_document, m.draft.clone()) {
        c = c.child(row().child(ui::button(t, &format!("insert-{i}"), "Insert into document", move |app, tx| {
            editor::insert_markdown(app, &draft, tx)
        })));
    }
    r.child(c)
}

pub fn view(app: &App, _cx: &mut Cx<App>) -> El {
    let t = &app.theme;
    let a = &app.assistant;
    let k = Kit::neutral(app.theme.dark);
    let label = match (&a.provider, &a.provider_error) {
        (None, Some(e)) => format!("Could not load providers: {e}"),
        _ => trigger_label(a),
    };
    let open = a.picker.is_some();
    let trigger = row()
        .key("model-trigger")
        .role("button")
        .label(if a.provider.is_some() { format!("AI model: {label}") } else { "Connect a provider".into() })
        .expanded(open)
        .focusable(true)
        .gap(6.0)
        .px(8.0)
        .h(28.0)
        .center_y()
        .radius(3.0)
        .hover(t.hover)
        .focus_ring(2.0, 1.0, t.focus)
        .pressable(toggle_picker)
        .child(text(label).key("assistant-model").font(ui::SMALL).color(t.text2).truncate().max_w(220.0).a11y_hidden())
        .child(text(if open { "▴" } else { "▾" }).font(ui::SMALL).color(t.text3).a11y_hidden());
    // The panel is already named "Assistant" (and the topbar's toggle says so), so the
    // header gives its width to the model picker rather than repeating the name.
    let header = row()
        .key("assistant-header")
        .w_full()
        .h(44.0)
        .px(14.0)
        .gap(4.0)
        .center_y()
        .border_sides([0.0, 0.0, 1.0, 0.0], t.border)
        .child(trigger.shrink())
        .child(el().grow(1.0))
        .child(
            ui::button(t, "assistant-sessions", "Chats", |app, _| {
                app.assistant.sessions_open = !app.assistant.sessions_open
            })
            .label("Conversations in this document")
            .expanded(a.sessions_open),
        )
        .child(
            ui::button(t, "assistant-new-chat", "New", |app, _| manage_sessions(app, |s, now| s.start(now)))
                .label("New chat"),
        )
        .child(ui::button(t, "assistant-inspect", "Prompt", |app, _| open_inspector(app)).label("Inspect the prompt"));

    let mut list = col().key("assistant-list").w_full().gap(12.0).padding(14.0);
    if messages(a).is_empty() {
        list = list.child(text(WELCOME).font(ui::BODY).color(t.text2).wrap());
    }
    for (i, m) in messages(a).iter().enumerate() {
        list = list.child(bubble(t, &k, a, (app.now, app.writing.reduce_motion), i, m));
    }

    let mut chips = row().key("assistant-suggestions").gap(6.0).flex_wrap();
    for s in SUGGESTIONS {
        // Outlined, so each chip's visible edge lines up with the panel's text.
        chips = chips.child(
            ui::button(t, &format!("suggest-{s}"), s, move |app, tx| send(app, s.to_string(), tx))
                .border(1.0, t.border),
        );
    }

    let composer = TextArea::new(&a.composer)
        .placeholder("Message the assistant")
        .label("Message the assistant")
        .auto_grow(2, 8)
        .on_edit(|app: &mut App| &mut app.assistant.composer)
        .on_change(|app: &mut App, _| sync_mention(app))
        .on_key(composer_key)
        .on_submit(|app: &mut App, tx| {
            let prompt = app.assistant.composer.text.clone();
            send(app, prompt, tx);
        })
        .build(&k)
        .key("assistant-input");

    col()
        .key("assistant")
        .role("complementary")
        .label("Assistant")
        .w(app.panel_widths().1)
        .h_full()
        .fill(crate::backgrounds::surface(app, t.chat))
        .border_sides([0.0, 0.0, 0.0, 1.0], t.border)
        .child(header)
        .child(if a.picker.is_some() { picker_view(t, a, &k) } else { el() })
        .child(if a.sessions_open { sessions_view(t, a) } else { el() })
        .child(
            col()
                .key("assistant-messages")
                .grow(1.0)
                .min_h(0.0)
                .w_full()
                .scroll(rune::ScrollSpec { stick_bottom: true })
                .child(list),
        )
        .child(
            col()
                .key("assistant-composer")
                .w_full()
                .padding(14.0)
                .gap(8.0)
                .child(match messages(a).iter().rev().find(|m| m.live != Live::Done).and_then(|m| m.concept.as_ref()) {
                    Some(read) => concept::card(t, "concept-pending", read, true, None),
                    None => el(),
                })
                .child(chips)
                .child(if a.attachments.is_empty() { el() } else { attachment_chips(t, a) })
                .child(match live_mention(a) {
                    Some((_, items, active)) => crate::mention::menu(
                        t,
                        "composer-mention",
                        None,
                        "↑↓ to choose · ↵ to insert",
                        items,
                        *active,
                        pick_mention,
                    ),
                    None => el(),
                })
                .child(composer)
                .child(match &app.voice.state {
                    crate::voice::State::Error(e) => {
                        text(e.clone()).key("voice-error").role("alert").font(ui::SMALL).color(t.danger).wrap()
                    }
                    _ => el(),
                })
                .child(
                    // Secondary actions quiet on the left, Send at the trailing edge, where a
                    // composer's primary action sits.
                    row()
                        .w_full()
                        .gap(2.0)
                        .center_y()
                        .child(
                            ui::quiet(
                                t,
                                "assistant-interview",
                                if a.interview { "Questions: on" } else { "Questions" },
                                |app, _| app.assistant.interview = !app.assistant.interview,
                            )
                            .label(if a.interview { "Clarifying questions on" } else { "Ask clarifying questions" })
                            .checked(a.interview),
                        )
                        .child({
                            let recording = app.voice.recording();
                            let label = if recording { "Stop" } else { "Record" };
                            ui::quiet(t, "assistant-voice", label, move |app, _| {
                                if recording { crate::voice::stop(app) } else { crate::voice::start(app) }
                            })
                            .label(if recording { "Stop recording" } else { "Record a voice note" })
                            .checked(recording)
                        })
                        .child(if a.attaching {
                            text("Reading the file…").font(ui::SMALL).color(t.text3)
                        } else {
                            ui::quiet(t, "assistant-attach", "Attach", choose_attachment).label("Attach documents")
                        })
                        .child(match &app.voice.state {
                            crate::voice::State::Recording { .. } => {
                                text("Listening…").key("voice-status").role("status").font(ui::SMALL).color(t.text3)
                            }
                            crate::voice::State::Transcribing => {
                                text("Transcribing…").key("voice-status").role("status").font(ui::SMALL).color(t.text3)
                            }
                            _ => el(),
                        })
                        .child(el().grow(1.0))
                        .child(ui::primary(t, "assistant-send", "Send", |app, tx| {
                            let prompt = app.assistant.composer.text.clone();
                            send(app, prompt, tx);
                        })),
                )
                .child(
                    text("The assistant can see this draft and can make mistakes.")
                        .font(ui::SMALL)
                        .color(t.text3)
                        .wrap(),
                ),
        )
}

#[cfg(test)]
mod tests {
    use super::{evidence_text, stage_entry};

    #[test]
    fn the_clock_reads_as_thoughtline_prints_it() {
        use super::format_elapsed;
        assert_eq!(format_elapsed(0.0), "0.0s");
        assert_eq!(format_elapsed(12.34), "12.3s");
        assert_eq!(format_elapsed(59.99), "59.9s");
        assert_eq!(format_elapsed(61.25), "1m 1.2s");
        assert_eq!(format_elapsed(-3.0), "0.0s");
    }

    #[test]
    fn the_orb_follows_the_newest_step() {
        let steps = |s: &str| vec![super::Step { step: s.into(), took: 0.0, event: String::new(), data: None }];
        use super::orb_state;
        assert_eq!(orb_state(&[]), "breathing");
        assert_eq!(orb_state(&steps("Searching the web")), "searching");
        assert_eq!(orb_state(&steps("Drafting a section")), "composing");
        assert_eq!(
            orb_state(&steps("Checked the draft against its sources")),
            "searching",
            "source wins, as in the web order"
        );
        assert_eq!(orb_state(&steps("Checked coherence")), "solving");
        assert_eq!(orb_state(&steps("Planning the outline")), "weaving");
        assert_eq!(orb_state(&steps("Thinking it through")), "shaping");
        assert_eq!(orb_state(&steps("Reading the draft")), "composing", "\"draft\" is a composing word on the web too");
        assert_eq!(orb_state(&steps("Reading the brief")), "working");
    }
    use serde_json::json;

    fn row(payload: serde_json::Value) -> (String, String) {
        let entry = stage_entry(&payload).expect("a row");
        let note = evidence_text(&entry);
        (entry.step, note)
    }

    #[test]
    fn evidence_events_read_as_the_web_panel_writes_them() {
        assert_eq!(stage_entry(&json!({"step": "  "})), None);
        assert_eq!(
            row(json!({"event": "grounding", "data": {"claims": 1, "corroborated": 0, "unverified": 0}})),
            ("Checked the draft against its sources".into(), "1 claim · 0 corroborated".into())
        );
        assert_eq!(
            row(json!({"event": "write_gate", "data": {"written": 4, "placeholder": 1}})),
            ("Checked the draft for placeholders".into(), "4 written · 1 placeholder".into())
        );
        assert_eq!(
            row(json!({"event": "structure", "data": {"ok": false, "missing": ["Abstract", "References"]}})),
            ("Checked the document structure".into(), "missing: Abstract, References".into())
        );
        assert_eq!(row(json!({"event": "structure", "data": {"ok": true}})).1, "complete");
        assert_eq!(
            row(json!({"event": "section", "data": {"section": "Method", "verdict": "pass", "words": "212"}})),
            ("Reviewed “Method”".into(), "pass · 212 words".into())
        );
        assert_eq!(
            row(json!({"event": "drift", "data": {"signal": "topic shift"}})),
            ("Research drift: topic shift".into(), "topic shift".into())
        );
        assert_eq!(row(json!({"event": "entity", "data": {}})), ("Resolved the subject".into(), String::new()));
        assert_eq!(row(json!({"event": "custom", "step": "Sidecar sentence"})).0, "Sidecar sentence");
    }
}
