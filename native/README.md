# Quill, native (Rune)

A second Quill desktop app drawn with [Rune](https://github.com/anomalyco/rune)
instead of a WebView, beside the Tauri app in `gui/`. Both share one backend,
`gui/quill-core`, and one data folder, so a document written in either opens in
the other. What is done and what is not is tracked in
[docs/parity.md](docs/parity.md).

## Run

Rust 1.99.1 (the version Rune pins). On Linux the build needs
`libxkbcommon` and `libwayland-client` development files; a window needs a
Vulkan driver (Mesa's lavapipe works without a GPU).

```bash
cd native
RUSTUP_TOOLCHAIN=1.99.1 cargo run                      # opens your real Quill library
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

Rune is pinned to `78efd4a7` on its `dev` branch, together with the patches its
README asks apps to repeat (`Cargo.toml`).
