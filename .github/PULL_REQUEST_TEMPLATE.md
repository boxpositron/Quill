## What this changes

<!-- One or two sentences. Link the issue if there is one. -->

## Why

## Checks

- [ ] Native: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test` (if `native/` or `gui/quill-core` changed)
- [ ] Tauri: `npm test` and `npm run check:rust` in `gui/` (if `gui/` changed)
- [ ] Python: `tests/test_*.py` (if the pipeline changed)
- [ ] Docs updated if commands or behavior changed
- [ ] Screenshots attached for visual changes, in light and dark
- [ ] No secrets or personal data in the diff
