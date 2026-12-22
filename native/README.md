# kahku, native (Rune)

A second kahku desktop app drawn with [Rune](https://github.com/anomalyco/rune)
instead of a WebView, beside the Tauri app in `gui/`. Both share one backend,
`gui/quill-core`, and one data folder, so a document written in either opens in
the other. What is done and what is not is tracked in
[docs/parity.md](docs/parity.md).

## Run

Rust 1.99.1 (the version Rune pins). On Linux the build needs
`libxkbcommon`, `libwayland-client` and `libdbus-1` development files; a window
needs a Vulkan driver (Mesa's lavapipe works without a GPU).

Rune is built from its official repository at the pinned revision with the native
app's three patches applied (`patches/`). Fetch it once, before the first build:

```bash
bash native/scripts/vendor-rune.sh                     # into native/vendor/rune (ignored by git)
cd native
RUSTUP_TOOLCHAIN=1.99.1 cargo run                      # opens your real kahku library
QUILL_DATA_DIR=/tmp/quill-try cargo run -- --seed-demo # a throwaway library with sample documents
```

- `QUILL_DATA_DIR` or `--data-dir DIR` picks the folder holding `quill.db`.
  Without it the app opens the Tauri app's own folder
  (`~/.local/share/app.quill.workspace` on Linux).
- `--seed-demo` adds synthetic documents to an **empty** library only.
- `--open DOCUMENT_ID` opens a document at launch.

Running both apps on the same document at the same time is not supported:
each loads the body when it opens it, and neither sees the other's live edits
until it reopens the document.

## Check

```bash
RUSTUP_TOOLCHAIN=1.99.1 cargo fmt --check
RUSTUP_TOOLCHAIN=1.99.1 cargo clippy --all-targets -- -D warnings
RUSTUP_TOOLCHAIN=1.99.1 cargo test                     # native: model, round trip, UI flow
RUSTUP_TOOLCHAIN=1.99.1 cargo test -p quill-core       # the shared backend's own suite
```

Headless frames come from the real entry point:

```bash
QUILL_DATA_DIR=/tmp/q ./target/debug/quill-native --seed-demo --snap out/library.png --size 1280x840
QUILL_DATA_DIR=/tmp/q ./target/debug/quill-native --script qa/scripts/create-edit-save.json
```

`qa/window-session.sh` runs the app in Xvfb, drives it through XTest
(`qa/x11.py`, needs python-xlib) and captures the screen.
`qa/yjs-interop.mjs` checks the body encoding against the web app's own Yjs
(`bun native/qa/yjs-interop.mjs read path/to/quill.db`).

## Light mode

Settings > Appearance offers Light, Dark or System. Light mode paints one of the light
themes (Light, Paper and the five light presets, or one you make); dark mode keeps the dark
theme the Tauri app also paints. The Tauri app is dark-only, so light mode and light themes
exist in the native app alone and leave the Tauri app as it was.

## Languages

The interface comes in English, French, Spanish, German and Arabic (right to left), chosen in
Settings > Language or, by default, from the system's preferred languages. Messages live in
`locales/app/<id>.json` under keys; `build.rs` compiles them in with `rune-i18n`, and the
code reads them with `t!("key")`, `t!("key", name = value)` for `{{name}}` placeholders, and
`tp!("base", count)` for plurals. A key missing from English fails the build; a message missing
from another language reads in English, and a test checks every language has every message
with the same placeholders.

To add a language, add it to `locales/locales.json` (with `"rtl": true` for a right-to-left
one) and add `locales/app/<id>.json`. So far the catalog covers Settings; the rest of the app
still reads in English.

## Releases and updates

`.github/workflows/native.yml` builds the app on Linux, macOS and Windows for
every pull request and push that touches it, after the format, lint and test
gate. Each build packages the Python pipeline sidecar with the app and bundles
it with `rune bundle`: an AppImage and a `.deb` on Linux, a `.app` and `.dmg`
on macOS (Apple Silicon), a folder and `.zip` on Windows.

A push to `main` publishes `native-build-<run>` and refreshes `native-latest`,
whose `quill-native.json` is the update manifest. Installed copies check it
shortly after launch and then periodically, download a newer release in the
background, verify it against the key compiled into the app, and offer
**Restart to update** in Settings > System. The AppImage, the `.app` and the
Windows folder update themselves; a `.deb` install is updated by its package
manager and says so. Native releases never become the repository's "latest"
release, which the Tauri app's updater reads.

Setting up signing, once:

```bash
cargo run --release --manifest-path native/tools/quill-release/Cargo.toml -- keygen
```

Store the printed `QUILL_UPDATE_PUBLIC_KEY` as a repository **variable** and
`QUILL_UPDATE_SIGNING_KEY` as a repository **secret**. Until both exist, the
workflow still builds and uploads every artifact, but the app's updater stays
off and nothing is published. On macOS, updates also need a Developer ID
signature (`APPLE_SIGN_IDENTITY` secret and a signing certificate on the
runner); ad-hoc builds install by hand.

A local build has no feed or key, so it never checks for updates; neither do
headless runs (`--snap`, `--script`).

## How it fits together

- `src/doc`: the document body. Reads the Yjs fragment `quill-body` the web
  editor binds to, splits it into editable runs (one Rune `TextEdit` each) and
  read-only nodes, and writes each edit back as the smallest Yjs change, keeping
  every mark and attribute the editor does not display.
- `src/editor.rs`: the editor view, autosave through `quill_core::ydoc`, the
  HTML mirror in `documents.content`, compaction.
- `src/library.rs`, `src/assistant.rs`: the library and the assistant pane.
- `src/backend.rs`: one worker thread with a Tokio runtime for every database,
  keyring and network call; results come back to the UI through Rune's waker.
- `src/updates.rs`: automatic updates through `rune-update`;
  `tools/quill-release` packs and signs the release workflow's update payloads.

Rune is pinned to `4cb7c47f` on its `dev` branch (`Cargo.toml`), with the native
app's patches for numbered-list starts, paragraph alignment and paragraph spacing in
`patches/` until they are upstream.
