# Contributing to kahku

Thanks for helping. This guide covers setting up both apps, the checks a change
has to pass, and how reviews work. Please read the [code of conduct](CODE_OF_CONDUCT.md) first.

Internal identifiers (crate names, data folders, `QUILL_*` environment
variables) still say quill. Leave them as they are. In prose and user-facing
text, the product is **kahku**, always lowercase.

## Before you start

For a bug fix or a small improvement, open a pull request directly. For a new
feature or a large change, open an [issue](https://github.com/mars-shal/Quill/issues)
first so we can agree on the approach before you spend time on it.

If an issue carries a `good first issue` label, it is scoped for newcomers.
If you'd like to take one, say so in the issue so two people don't do the same work.

## Set up

You need Node.js 20+, [uv](https://docs.astral.sh/uv/) and
[rustup](https://rustup.rs). [`docs/development.md`](docs/development.md) lists
the Linux system libraries and every command.

**Tauri app** (`gui/`, Rust 1.88+):

```bash
uv sync
cd gui
npm install
npm run tauri:dev
```

**Native app** (`native/`, Rust 1.99.1):

```bash
bash native/scripts/vendor-rune.sh   # fetches Rune into native/vendor/rune, once
cd native
RUSTUP_TOOLCHAIN=1.99.1 cargo run
```

The vendor step is needed before the first native build. Use
`QUILL_DATA_DIR=/tmp/quill-try cargo run -- --seed-demo` to work against a
throwaway library instead of your own.

Both apps share the backend in `gui/quill-core`. A change there can affect
both, so run both sets of checks.

## Run the checks

Native app, from `native/`:

```bash
RUSTUP_TOOLCHAIN=1.99.1 cargo fmt --check
RUSTUP_TOOLCHAIN=1.99.1 cargo clippy --all-targets -- -D warnings
RUSTUP_TOOLCHAIN=1.99.1 cargo test
RUSTUP_TOOLCHAIN=1.99.1 cargo test -p quill-core
```

Tauri app, from `gui/`:

```bash
npm test               # JS suites
npm run check:rust     # rustfmt, clippy and cargo tests
npm run check:contrast # when you change themes or colors
```

Python pipeline, from the repository root:

```bash
for f in tests/test_*.py; do uv run --frozen python "$f"; done
```

CI runs the same checks in `.github/workflows/` for Linux, macOS and Windows.
Cap parallel test workers at a number your machine can spare.

## Branches and commits

- Branch from `main`. Name the branch for its kind of change, for example
  `feature/<topic>` or `fix/<topic>`.
- Write the commit subject as a short imperative sentence in sentence case,
  with no prefix and no trailing period: "Fix voice transcription and add ORCID,
  Dropbox, and Zotero connectors", "Add signed automatic updates to the native app".
- Explain the reason in the body when the diff doesn't make it obvious.
- Keep one logical change per commit.

## Add an interface language

The native app's languages live in `native/locales`. See
[`native/README.md`](native/README.md#languages) for how messages are compiled
and read.

1. Add an entry to `native/locales/locales.json` with an `id`, a `tag`, the
   language's own name as `label`, and `"rtl": true` for a right-to-left language.
2. Copy `native/locales/app/en.json` to `native/locales/app/<id>.json` and translate the values.
   Keep every `{{placeholder}}` exactly as written.
3. Run `cargo test` in `native/`. A test checks that every language has every
   message with the same placeholders. A message you leave out reads in English.

## Pull request checklist

- [ ] The change does one thing and the description says why.
- [ ] The checks above pass for every app the change touches.
- [ ] New behavior has a test, or the description says why it can't.
- [ ] User-facing text uses "kahku" and, in the native app, goes through `locales/`.
- [ ] Screenshots are attached for visual changes, in light and dark.
- [ ] Docs are updated when commands, requirements or behavior changed.
- [ ] No secrets, API keys or personal data in the diff.

## How reviews work

A maintainer reviews each pull request. Expect questions and requests for
changes, and reply in the thread or push a fix. CI must be green before a merge.
Review time varies because this is a small project, so a polite nudge after a
week is fine.

Report security problems through [SECURITY.md](SECURITY.md), not in a public issue.

## License

kahku is licensed under [Apache-2.0](LICENSE). By contributing, you agree that
your contribution is licensed under it too, as section 5 of the licence describes.
