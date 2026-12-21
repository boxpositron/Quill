# Quill desktop UI inventory (gui/src, React + Tauri)

## 1. App shell (src/main.jsx)

- **Routing:** there is no router. `Root()` renders `NotFound` for any path other than `/` or `/index.html`, otherwise `App`, inside `ErrorBoundary` (main.jsx:~1185-1204).
- **Layers:** the shell `.app-shell[data-view]` always mounts these (main.jsx:~1010-1060):
  - `.library-layer` holds `Library`.
  - `.editor-layer` holds `Editor`, keyed by doc id, with pointer events only when `view==='editor'`.
  - `DetailsDialog`, `SettingsPage` (an overlay), `ToastHost`, `BootLayer`, and `OnboardingFlow`.
  - `BootLayer` only shows a boot failure ("Quill could not open your library", Try again).
- **Screens and state:**
  - `view` is `'library'` or `'editor'`.
  - Overlay flags are `settingsOpen`, `detailsId` and `onboarding`.
  - `openDoc` sets currentId and view=editor; `goLibrary` sets view=library.
  - A library "Download" sets the current doc, switches to the editor and bumps the `exportRequest` counter, which opens the export dialog.
- **Boot:**
  1. `bootstrap`, then settings and density.
  2. `list_custom_themes`.
  3. `list_documents {includeDeleted:true}`, split into live docs and trashed.
  4. A dev-only seed of 8 sample docs when the library is empty (`DEV_BUILD`, localStorage `quill:seeded:v1`).
  5. `onboarding_value('completed','false')`; onboarding opens unless it is `'true'`.
  6. A separate effect later calls `account_state`; it is used only for the export author name.
- **Library operations (App level):**
  - Delete is a soft delete (`delete_document`); there are also restore, purge and bulk versions.
  - Create from a template uses provenance `template:<id>`.
  - Import goes through a native picker, then `read_text_file`, then `fileToDocument` (tidied when `formatOnImport !== false`).
  - Errors surface as toasts via `notify`.
- **Panels:**
  - The left (Sections) and right (assistant) panels toggle independently.
  - Below 1200px they become drawers: opening one closes the other, and both close on entering that width.
  - Zen mode saves and restores the panel state.
- **Global keys (main.jsx:~1000):**
  - Cmd/Ctrl+`\` toggles the left panel.
  - Cmd/Ctrl+J toggles the right panel.
  - Escape exits zen.
  - All are ignored while settings or details are open.
  - The DOM event `quill:toggle-right` toggles the right panel.
  - `window` error and unhandledrejection events become toasts.
- **Theme application (effect ~main.jsx:300-380):**
  - Sets `body[data-theme]` and `body[data-mode]`, and `color-scheme` on `<html>`.
  - Toggles the `body.reduce-motion` class.
  - Sets `--reading-font` from `settings.font`: Arial, Georgia, DM Mono, Inter, otherwise the Funnel Display stack.
  - Writes background custom properties from `backgroundProperties(settings, {mode})`.
  - A custom theme's full token set goes inline on `<html>`, and `--on-accent` is recomputed with `readableInk`.
  - Any non-dark theme is forced back to `night` (main.jsx effect on `theme.mode`), so the app is dark-only.
- **Motion:** reduced motion is the OS preference OR `settings.reduceMotion`. The assistant panel follows the OS preference only.
- **Settings persistence:** there is no Save button. `persistSettings(next)` merges and calls `set_settings`, skipping unchanged values. Settings has a draft inside the dialog; the onboarding theme pick persists immediately.
- **Provider glue:**
  - Connect, disconnect and select-provider actions.
  - `connectOpenRouter` and `adoptTool`: a local server becomes an `openai_chat` row, a CLI becomes a `cli` row with its exec prefix in `baseUrl`.
  - `selectModel` writes the provider's `defaultModel`.
  - The CLI model list is synced on Settings open.
  - `detect_cli_tools` runs on Settings or onboarding open when `settings.localTools !== false`.

## 2. Library (src/library/Library.jsx)

- **Layout:** sidebar plus main. The sidebar has the wordmark `/quill-brand.png` and nav groups with counts.
  - Library: Library (home) and All documents.
  - Status: Drafts, Revising, Published (collapsible).
  - Labels: the union of Essays, Chapters, Notes and any label in use, sorted (collapsible).
  - Trash, pinned at the bottom.
  - A Settings button in the footer.
- **Header buttons:** open a file (upload icon), settings, "Getting started" (re-opens onboarding) and "New document" (opens the template picker).
- **Toolbar:**
  - Search matches title, kind, labels and plain content, case-insensitively.
  - The filter popup is a radio menu of All, Status and Labels.
  - Sort toggles Recent/Oldest, which just reverses the `updated_at DESC` list.
  - Grid/list toggle; Comfortable/Compact density.
- **Selection mode:** Select all and Cancel. Outside Trash, "Move to Trash". In Trash, "Restore" and "Delete forever". Confirmation uses `window.confirm`.
- **Tile (book cover):**
  - Deterministic from the doc id via `coverTreatment`/`coverStyle` (cover.js).
  - Shows the title, a 240-character plain-text excerpt (or "No text yet") and the `kind` as an edition label (in Trash: "Deleted · kind").
  - List mode adds "kind · N words".
  - Tiles show no dates.
  - A trailing "new document" tile appears outside Trash.
  - A click in Trash restores.
- **Context menu** (right-click, ContextMenu key, Shift+F10):
  - Normal: Open, Details, Download, Select, Move to Trash.
  - Trash: Select, Restore, Delete forever.
- **States:** loading shows 4 ASCII skeleton tiles. A genuinely empty library shows only the new tile. An empty filter, search or Trash shows `EmptyState` with actions.
- **Templates (templates.js:24-232):** thesis, essay, report, paper, proposal, cv, notes, chapter, blank. Each has a title, kind, color, collections and HTML content. The picker is `TemplatePicker.jsx`.
- **Import entry points:** the library upload button and the editor's File > Open file, both through `pickImportPaths`. Also `convert_document` and `read_text_file`, plus `legacy_scan`/`legacy_import` (UNVERIFIED: which UI calls the legacy pair).
- **Organisation:** there are no projects, notebooks or folders. It is `collections` (labels) plus `status` and `kind`.
- **Details dialog** (SettingsPage.jsx:166-290): "Name and labels", with the title and a new-label input.

## 3. Editor (src/library/Editor.jsx, src/editor/*)

**Layout**
- `main.editor-shell` has a left "Sections" outline, a centre page with ruler, and the assistant on the right.
- The outline comes from `collectHeadings` (outline.js; h1-h3, numbered, active-heading tracking).
- Page margins persist in localStorage `quill:page-margins` (Editor.jsx:146,169).
- Modes (Editor.jsx:143): editing, suggesting, viewing. Viewing calls `setEditable(false)`. Suggesting sets `storage.suggestionMode.enabled`. Accept all unsets the `suggestion` mark; reject all deletes the marked ranges (Editor.jsx:~640-670).
- Stats are words, chars, paragraphs and read minutes (words/220), published 250ms after an update.

**Menubar (EditorMenuBar.jsx:56-160)**
- File: New document, Open file, Export, Document details, Share, Move to Trash, Back to library.
- Edit: Undo (⌘Z), Redo (⇧⌘Z), Select all, Comments, Version history.
- Insert: Image, Formula, Table (3x3 with header row), Horizontal rule.
- Format:
  - Normal text, H1-H3, Bold (⌘B), Italic (⌘I), Underline (⌘U), Strike.
  - Bulleted list, Numbered list, Quote, Code block.
  - Align left/centre/right/justify.
  - Highlight tags: Idea `#fde68a`, To research `#bfdbfe`, Quote `#e9d5ff`, Cut later `#fecaca`.
  - Clear formatting.
- Tools: Suggest a completion (⌘Space), Comments, Version history, Verify citations & plagiarism, Format with the assistant (fires window event `quill:ai-format`), Accept/Reject all suggestions, Settings.
- Help: Editing, Suggesting and Viewing mode.
- Format toolbar: `FormatToolbar`, ChatPanel.jsx:466-680.
  - Groups: font family, font size, alignment, table size (max 12, tableSize.js), highlight tags and text colour.
  - Fonts, ChatPanel.jsx:147: Funnel Display, Arial, Arial Black, Calibri, Calibri Light, Cambria, Comic Sans MS, Consolas, Courier New, Franklin Gothic, Garamond, Georgia, Impact, Lucida Sans, Palatino Linotype, Segoe UI, Tahoma, Times New Roman, Trebuchet MS, Verdana, Inter, DM Mono.
  - Sizes: 8, 9, 10, 11, 12, 14, 16, 18, 20, 22, 24, 28, 32, 36, 48, 72.
  - Default font/size: Arial 12.
- Highlight tags also carry hotkey digits 1-4 (ChatPanel.jsx:136) (UNVERIFIED: where they are bound).

**TipTap schema (useCollaborativeDocument.js:38-72)**
- StarterKit: paragraph, heading levels 1-3, bold, italic, strike, underline, link, code, codeBlock, blockquote, bullet and ordered lists, listItem, hardBreak, horizontalRule. History is off (Yjs undo).
- `TextStyleWithTracking` (typography.js:19; textStyle plus letter-spacing), `FontFamily`, `FontSize`, `LineHeight` (typography.js:50).
- `Highlight` (color attribute), `Markdown`, `Mathematics` (KaTeX inline/block), `Image`.
- `TextAlign` (heading and paragraph; left/center/right/justify).
- `TableKit` (resizable).
- `CommentMark` (`comment`, attr `id`), `SuggestionMark` (`suggestion`), `SuggestionMode`.
- `GhostText` (plugin `ghost-text`; Tab accepts, Escape dismisses).
- `MentionNode` (`mention`, inline atom, `@`) and `MentionPicker` (arrows, Enter/Tab, Escape; items are live sections and files).
- Editor attributes: class `d
...[elided 6078 chars]...
jsx:174): working, searching, solving, listening, connecting, weaving, composing, breathing, shaping, derived from the newest step text.
- **Message model:** UI messages are `{id, role: 'user'|'ai', text, status, task, sources, steps, duration, questions}`; the wire format is `{role, content}`. The view shows the last 40 (`MESSAGE_WINDOW`).
- **Sessions** (chatSessions.js):
  - Keys: `quill:chat-sessions:v1:<docId>` holding `{activeId, sessions[]}`. The legacy `quill:chat-transcript:v1[:<docId>]` is migrated on first load.
  - Max 200 messages per session; the session title is the first user message, cut to 42 chars.
  - Functions: `newChatSession`, `switchChatSession`, `deleteChatSession`; deleting the last session creates a fresh one.
  - The welcome text is `WELCOME` (chatSessions.js:16).
- **Prompt inspector** (PromptInspector.jsx:155): a modal "Prompt inspector" backed by `api_prompt` (UNVERIFIED: its fields).
- **Usage** (UsagePanel.jsx:67): per-model token rows with a cost estimate (`pricingFor`, `costOf`, `formatCost`), a refresh button and totals. It is also a Settings tab (data from `usage_stats`, UNVERIFIED which command feeds each row).
- **PromptBar.jsx** (:119) is a standalone prompt-bar component with a morphing send/stop glyph, Effort (Low to Max), model and source pickers and a listen toggle. It is not referenced anywhere in gui/src, so it is not a parity requirement.

## 5. Settings, connectors, themes, onboarding

**Settings page** (SettingsPage.jsx:71-128, 1102-1450): a full-screen overlay with a vertical tablist and `aria-label="Close settings"`.
1. **Assistant** (Workspace), `AssistantPanel` :1510.
   - Provider select, model, "Use another model", Thinking model, Writing model.
   - API key with a copy button, Connect and Disconnect, OpenRouter sign-in, BYOK presets.
   - "Local tools" with "Scan this machine" (:2055-2061).
2. **Connectors** (Workspace), `ConnectorsPanel` :810.
   - "Model accounts" (:957) and "Library and research" (:1063).
   - `DropboxCard` :396, `ZoteroCard` :512, `OrcidCard` :693, each with `ConnectorHeader` showing "Not connected" or connected.
3. **Usage** (Workspace): `UsagePanel`, "Token usage".
4. **Appearance** (Preferences), `AppearancePanel` :2149.
   - "Reading" (:2186): Reading font, Library density (comfortable or compact, with `DensityThumb` previews).
   - "Background" (:2245): texture, wallpaper, `surfaceAlpha`, `scrim`, `textureWash` (BackgroundPicker.jsx).
   - Themes: built-in Dark, the curated list, saving and deleting custom themes (ThemePicker.jsx).
5. **Writing** (Preferences), `WritingPanel` :2301.
   - "Editor": Autosave edits, Spellcheck, Show word count, Natural voice, Inline completions, Completion pause (choice group), Tidy imported formatting, Reduce motion.
   - "Writing profile" (:2454), "Updates" (:2478).
6. **System** (System), `SystemPanel` :2534: "Services" (Writing service, Research search) and "Records" (Generation ledger, This machine).

I did not read the control bodies inside AppearancePanel, WritingPanel and SystemPanel beyond the labels above (UNVERIFIED for options and validation). `ToggleRow` (:2706) is the shared toggle component.

**Settings defaults** (store.js:298-340): theme `night`, colorMode `dark`, font Arial, density comfortable, autosave true, spellcheck true, wordCount true, reduceMotion false, editorTexture/editorTextureData/wallpaper empty, surfaceAlpha 100, scrim 0, textureWash null, localTools true, tokenSaving false, completions true, completionDelay 900, formatOnImport true, naturalVoice true, writingProfile empty. Bundled textures are `BUNDLED_TEXTURES` (:348). The browser fallback stores settings in localStorage `quill:settings`.

**Connectors:** commands `connector_{orcid,dropbox,zotero}_{status,connect,disconnect,test}`, plus `connector_zotero_items` and `connector_zotero_libraries`. The frontend wrappers are connectors/orcid.js, dropbox.js and zotero.js (zotero.js:175-209). Their argument shapes are UNVERIFIED.

**Account:** there is no account UI. `account_state`, `account_sign_up`, `account_sign_in`, `account_refresh`, `account_sign_out` and `sync_config_write {baseUrl, syncEnabled}` exist (store.js:1422-1466). The App reads only `account_state`, for the export author name.

**Onboarding** (OnboardingFlow.jsx, `STEPS = 4` at :29, steps in :332-673):
- Step 0: welcome, with the feather stroke animation.
- Step 1: "Pick a Look", with the theme list. A pick applies and persists immediately.
- Step 2: "Connect your tools": local-tool detection and adoption, an API key, OpenRouter, provider creation.
- Step 3: "Thinking and writing", where the role models are chosen (`thinkingModel`/`writingModel`).
- Back from step 1 onward; progress dots.
- Finish writes `onboarding_set('completed','true')` on exit only, so quitting midway shows it again. It can be re-opened from the library's "Getting started".

## 6. platform/store.js: commands, events, local storage

Args are camelCase. Line numbers are from the grep of `tauriInvoke` calls.

**Documents**
- `list_documents {includeDeleted}` :139
- `get_document {id}` :207
- `create_document {...}` :216
- `update_document {id, patch...}` :246
- `delete_document {id}` :273
- `purge_document {id}` :281
- `restore_document {id}` :289
- `convert_document {path}` :196
- `read_text_file {path}` :202
- `read_image_as_data_url {path}` :1357
- `export_document {path, format, title, document, markdown, author}` :1323
- `export_formats` (registered; the JS keeps its own list at :1303)
- `legacy_scan {path}` :1281
- `legacy_import {path}` :1287
- `bootstrap` :704

**Settings and secrets**
- `get_settings` :364
- `set_settings {value}` :388 (merges and returns the merged value)
- `set_provider_secret {provider, secret}` :409
- `get_provider_secret_status {provider}` :417
- `delete_provider_secret {provider}` :445
- `openrouter_connect` :435
- `openrouter_disconnect` :440

**Providers**
- `list_providers` :530
- `get_active_provider` :537
- `set_active_provider {id}` :543
- `create_provider {input}` :561
- `update_provider {input}` :568
- `list_provider_models {id}` :576
- `detect_cli_tools` :592
- `get_provider` and `delete_provider` are registered in lib.rs but have no JS call in store.js.
- Row fields: id, label, vendor, protocol (`openai_chat` or `cli`), baseUrl, defaultModel, models, thinkingModel, writingModel (:478-520).

**Themes and onboarding**
- `list_custom_themes` :647
- `save_custom_theme {name, tokens, mode}` :674
- `delete_custom_theme {themeId}` :694
- `onboarding_value {key, default}` :739
- `onboarding_set {key, value}` :747

**Assistant and pipeline**
- `api_complete {before, after}` :827
- `api_chat_stream {turnId, ...}` :956
- `api_cancel_chat {turnId}` :982
- `api_pause_chat {turnId}` :992
- `api_resume_chat {turnId}` :999
- `api_questionnaire {messages, draft, tokenSaving}` :1011
- `api_verify {text}` :1132
- `api_audit {text, documentId}` :1143
- `api_prompt {prompt, documentType, kind, writingProfile}` :1157
- `api_concept {prompt, draft}` :1173
- `api_profile {texts}` :1089
- `api_transcribe {audio, mime, filename, model}` :1121
- `api_start_run {prompt, documentId, sessionName, conceptMode}` :862
- `api_run_status {runId}` :1181
- `api_cancel_run {runId}` :1186
- `api_stream_run {runId, since}` :1201
- `pipeline_status` :789
- `pipeline_start` :838
- `pipeline_stop` :847
- `usage_stats` :799
- `system_status` :816
- `check_updates` :1025
- `api_chat` and `api_health` are registered in lib.rs but have no call in store.js.

**Account**
- `account_state` :1423, `account_sign_up` :1437, `account_sign_in` :1442, `account_refresh` :1447, `account_sign_out` :1453, `sync_config_write` :1466.

**Yjs** (called from ydoc.js, not store.js): `ydoc_load`, `ydoc_append_update`, `ydoc_compact`, `ydoc_pending_count`.

**Connectors:** the 14 `connector_*` commands from section 5.

The full command registry is src-tauri/src/lib.rs:115-199.

**Events** (listened to in JS via `subscribe`, store.js:39-47, 1209-1240; emitted by Rust in pipeline.rs:32, 1168-1237, 1623):
- `quill://chat-stage`: `{turnId, step, event, source, took, data, t}`
- `quill://chat-draft`: `{turnId, markdown, task}`
- `quill://chat-control`: `{turnId, state, reason, stage, model, section, index, total, completed, written}`
- `quill://run-event`
- `quill://pipeline-status` (exposed as `onPipelineStatus`, :1221)

JS never calls `emit`. Other Tauri APIs used: file dialogs (`pickImportPaths` :153, `pickDocumentPaths` :170, `pickImageAsDataUrl` :1347, `pickExportPath` :1364), updater (`updateAvailable` :1036, `installUpdate` :1054, `restartApp` :1070), `openExternal` :1076, `setWindowTitle` :1379.

**Persisted in localStorage, not Rust**
- Chat sessions: `quill:chat-sessions:v1:<docId>`.
- Chat preferences: `quill:chat-mode`, `quill:concept-mode`, `quill:model-variant`.
- Version history: `quill:versions:<docId>`.
- Comments: a per-doc key (comments.js:6-26).
- Page margins: `quill:page-margins`.
- Client id: `quill:client-id`.
- Seed flag: `quill:seeded:v1`.
- Browser-only fallbacks: documents, settings, themes, onboarding.

## 7. Visual identity

- **Fonts** (tokens.css): display "Funnel Display", body Inter, mono "DM Mono".
- **Type scale:** 11, 12, 14, 16, 19.2, 23, 27.6px. Leading 1.2 and 1.55; display weight 600; tracking -0.02em.
- **Spacing:** 2, 4, 8, 12, 16, 24, 40, 64, 96px.
- **Control heights:** 24, 28, 32, 36px; hit target 44px.
- **Radii:** card 3px, nested 2px, pill 999px.
- **Layout:** sidebar 256px, left panel 282px, right panel 430px, measure 68ch.
- **Motion:** 120ms and 200ms, `cubic-bezier(0.16, 1, 0.3, 1)`.
- **Z layers:** 1, 10, 100, 200, 400 (modal), 500 (toast), 600.
- **tokens.css `:root`:** a light "paper" palette (paper `#F9F9F9`, ink `#0F0F0F`, accent `#1A1A1A`, success `#2b7d4f`, error `#b3261e`, warn `#8a5300`). The app does not paint it: `night` is applied.
- **Default theme `night`, named "Dark"** (themes.js:36-80):
  - Surfaces: `--main #1A1A1A`, `--sidebar #0F0F0F`, `--chat #181818`, `--backdrop #0A0A0A`.
  - Text: `--text-1 #F9F9F9`, `--text-2 #D1D5DB`, `--text-3 #9CA3AF`, `--prose #F1F1F1`.
  - Accent: `--accent #F9F9F9`, `--on-accent #1A1A1A`.
  - Publish and danger: `--publish #52B788`, `--publish-hover #63C496`, `--on-publish #0D1117`, `--danger #FF8A80`.
  - Highlight: `--highlight-bg #E5E7EB`, `--highlight-ink #0F0F0F`.
  - Alpha tokens: `--border rgba(249,249,249,.14)`, `--border-strong .32`, `--hover .07`, `--active .12`, `--selection .22`, `--focus-ring .62`, `--accent-soft .12`.
  - Others: `--scrim rgba(0,0,0,.72)`, `--scrollbar-thumb rgba(255,255,255,.18)`, `--brand-filter invert(1)` at opacity 0.94, `--accent-hover` as a `color-mix` over `var(--accent)`, `--backdrop-gradient` (radial plus linear), three shadows.
  - A built-in is painted by its CSS block; a custom theme's tokens are written inline.
- **Curated themes** (custom_themes rows; seeded by migrations, listed with `list_custom_themes`):
  - 0004: midnight, nord, dracula, rose-pine (dark); sepia, solar (light).
  - 0006: catppuccin-latte (light), catppuccin-mocha, tokyo-night, gruvbox-dark (dark), rose-pine-dawn, everforest-light (light).
  - 0009 replaces catppuccin-latte with `--publish #2b7a2b` and `--on-publish #eff1f5`.
  - So there are 12 curated rows plus the built-in `night`. Light ones are stored but, per the main.jsx effect, forced back to `night` when selected (UNVERIFIED: whether ThemePicker even offers them).
- **Custom theme token set:** `--main --backdrop --sidebar --chat --border --border-strong --text-1 --text-2 --text-3 --prose --accent --on-accent --publish --on-publish --danger --highlight-bg --highlight-ink --focus-ring`. They merge over the night base for dark mode (`BASE_FOR_MODE`, themes.js:~90). `REQUIRED_TOKENS` and `REQUIRED_PAIRS` (contrast.js) are enforced at save.

## 8. Data format (src-tauri)

- **`documents`** (0001):
  - `id TEXT PK`, `title` (default 'Untitled document'), `kind` (default 'Draft'), `collections_json` (JSON array), `status` (default 'Drafts').
  - `color`, `filename`, `content` (HTML), `content_format` (default 'html'), `schema_version`.
  - `yjs_snapshot BLOB`, `yjs_state_vector BLOB`, `cloud_id`, `sync_state` (default 'local_only'), `cloud_revision`, `provenance`.
  - `created_at`, `updated_at`, `deleted_at` (soft delete; purge is a hard `DELETE`).
  - Listing orders by `updated_at DESC` (documents.rs:127-134).
  - Each update and delete also writes a `sync_outbox` row (documents.rs:275, 307).
- **Body storage:**
  - The truth is Yjs: `ydoc_updates` rows (update_id PK derived from document id plus bytes, `update_blob`, `state_vector`, `client_id`, `uploaded_at`), compacted into `documents.yjs_snapshot`.
  - The editor's XmlFragment is `quill-body`.
  - `content` HTML is a mirror written by autosave so library tiles and search work.
  - ProseMirror JSON is not stored; it is produced by the frontend on export.
- **History:** versions and comments are not in SQLite. They are localStorage HTML snapshots, as in section 3.
- **Other tables:**
  - 0001: `sync_outbox`, `sync_state`, `settings` (key/value), `secrets_meta`, `jobs`, `job_events`, `migration_runs`.
  - 0002: `account`, `sync_config`, `custom_themes (theme_id, name, tokens_json, mode)`, `onboarding_state` (key/value).
  - 0003: `secrets_meta` rebuilt with a composite (service, account) key; secrets live in the OS keyring.
  - 0005 `providers`:
    - A vendor column and a protocol column, with a GLOB slug CHECK on the id.
    - A single-active trigger.
  - 0007 adds `thinking_model` and `writing_model`; 0008 rebuilds `providers` to allow protocol `cli`.
- **`export.rs` understands:**
  - **Nodes:** `paragraph`, `heading` (attr `level`), `blockquote`, `codeBlock` (`language`), `bulletList`, `orderedList` (`start`), `listItem`, `horizontalRule`, `image` (`src`, `alt`, `title`), `hardBreak`, `text`, `mention`, and `table`/`tableRow`/`tableCell`/`tableHeader` in the DOCX path (export.rs:937-960).
  - **Marks:** `bold`, `italic`, `underline`, `strike`, `code`, `link` (`href`), `highlight` (`color`), `textStyle` (`color`, `fontFamily`, `fontSize`) (export.rs:194-245; DOCX at :811-821).
  - **Images:** DOCX only warns once (`warn_once`, :970).
  - **Not seen:** math nodes, `comment`/`suggestion` marks, text-align and line-height attrs. I have no grep hit for them (UNVERIFIED that they are dropped).
  - **Formats:** html, pdf, docx, epub, md (export.rs:52-56, 78-82).

## Unverified and not read

- Bodies of AppearancePanel, WritingPanel, SystemPanel, the connector cards, ThemePicker and BackgroundPicker.
- ShareDialog controls, PromptInspector contents, UsagePanel data sources.
- audioRecorder.js, cover.js, backgrounds.js and importFile.js internals.
- Editor.jsx lines 1-495 (toolbar wiring and insert-image/formula flows) and the full ChatPanel message rendering (:2055-2500).
- Rust `bootstrap`, `usage_stats` and `system_status` return shapes, and `ydoc.rs` internals beyond the constants above.