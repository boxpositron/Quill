# Changelog

Seeded from the git history. Entries are short and unversioned where the
history doesn't name a version.

## Unreleased

- Rebranded the product and the native app to kahku.
- Added the native app in `native/`, drawn with Rune, beside the Tauri app. Both share one backend in `gui/quill-core`.
- Added light and system appearance, and five interface languages (English, French, Spanish, German, Arabic) to the native app.
- Added signed automatic updates, and CI builds for Linux, macOS and Windows, to the native app.
- Added a marketing site in `web/`.
- Brought the native editor's formatting to Word's everyday level: font colour and highlight palettes with a last-used split button, superscript and subscript, clear formatting that keeps links, change case, alignment buttons with Word's shortcuts, line spacing, list indent and a format painter, in a toolbar grouped as Word's Home tab is.

## 0.35.8

- Added pause and resume for generation, and a generation duration readout.
- Removed the Voice settings.

## 0.35.7

- Kept attachment outlines and used them for chapter-format requests.

## 0.35.6

- Granted microphone access directly on WebKitGTK and fixed voice and caret issues.

## 0.35.3

- Fixed voice transcription and added the ORCID, Dropbox and Zotero connectors.
