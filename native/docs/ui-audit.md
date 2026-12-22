# UI audit: native Quill (Rune)

Run on 2026-12-22 with the design-system audit kit (`ui-audit` for the scored review,
`design-system-audit` for the foundations). The kit's scripts measure web pages through
Playwright and Storybook, so they do not apply to a native app; the method was applied by
hand instead: inventory the values in `native/src`, compare them with the web app's tokens
(`gui/src/tokens.css`, the visual identity the port keeps), and judge rendered screens.

Evidence is the real binary, headless, at 1280 x 840, with Rune's `--chrome` overlay drawing
the macOS window controls and reporting any element under them. Screenshots are in
`native/out/` (ignored by git): `native-61` and `native-63` before, `native-62`,
`native-64` and `native-65` after.

Scoring follows `ui-audit`: each check passes (1), warns (0.5) or fails (0); a section's score
is its total over the checks that apply.

## Scores

| Section | Before | After |
|---|---|---|
| Visual hierarchy (8 checks) | 56% | 88% |
| Visual style (6) | 58% | 58% |
| Accessibility (7) | 93% | 93% |
| Navigation (5) | 80% | 100% |
| Usability (6) | 83% | 92% |
| Layout and content (5) | 30% | 90% |
| **Overall** | **67%** | **87%** |

## What changed

- **Window controls band.** The app draws a blank, draggable band across the top of every
  screen (`App::titlebar`, `ui::WINDOW_BAND`, 40 points, `--space-xl`), sized from
  `Cx::chrome_insets` so macOS's traffic lights, the caption buttons Rune draws on Windows and
  Rune's own frame on Linux all sit in it; in full screen, or where a native title bar stays,
  there is no band. Every screen starts below it, with 0 elements under the controls on the
  library, list, editor and Settings. Replaces the earlier per-view insets.
- **Library header.** The view controls are two visible groups (`ui::segmented`): Grid or List,
  and Comfortable or Compact. Density shows only in grid view, where it does something.
- **Cards.** Details and Trash are quiet secondary actions (`ui::quiet`: 24 points, small type,
  muted colour) instead of competing with the title. Excerpts skip headings, so a card no
  longer repeats its title ("Coastal Light Survey Summary We propose" is now "We propose").
- **Assistant panel.** The header gives its width to the model picker (the panel is already
  named Assistant), so Chats, New and Prompt no longer run off the edge. Suggestion chips are
  outlined, so their edges line up with the panel's text. The composer row puts Questions,
  Record and Attach as quiet actions on the left and Send at the trailing edge, on one line.

## Findings

Visual hierarchy: heading distinction pass; primary action pass; grouping fail then pass (view
controls grouped); reading flow warn then pass (chrome in its own band); type scale warn (seven
text styles against the web's six); colour hierarchy pass; whitespace warn (three bars above the
editor's page, and the grid stops short of the right edge); visual weight fail then pass (card
actions quiet).

Visual style: spacing fail (15 gap values from 1 to 28, many off the web's scale of 2, 4, 8, 12,
16, 24, 40, 64, 96); palette pass; elevation pass; typography warn; radius fail (nine radii, 2 to
11, against the web's 3 for cards, 2 nested and a pill; the new group follows the nested rule,
5 outside and 3 inside); motion pass (200 ms, Reduce motion honoured).

Accessibility: keyboard, focus rings, contrast, labels, reduced motion pass; screen reader warn
(roles and names checked by tests, not with Orca). The new groups carry `role="group"` and a
name; the assistant panel keeps its name after losing its visible title.

Navigation: current location, menus, way back, search pass; window controls fail then pass.

Usability: feedback, error prevention, recovery, loading pass; discoverability warn (the
formatting toolbar scrolls sideways behind an edge fade at 1280 wide); cognitive load warn then
pass (assistant header and composer).

Layout and content: excerpts repeating titles fail then pass; clipped assistant controls fail
then pass; controls band fail then pass; density shown in list view warn then pass; grid leaves
a ragged right edge warn.

## Not done yet

- Spacing and radius: give the web's scales owners in `ui.rs` and move the remaining raw
  values onto them (most of the Visual style score).
- The Details dialog has both Close and Cancel; one is enough.
- The grid keeps fixed-width tiles, so a strip stays empty at the right at some widths.
- Checked headless on Linux with simulated macOS controls; the band on a real Mac, on Windows
  and in Rune's Linux frame is to be seen on those machines.

# Settings audit (2026-12-22)

Same method as above: `ui-audit` checks scored by hand against real screenshots of every
Settings tab, before (`native/out/native-68` to `-70`), after (`-71` to `-75`), and in Arabic, French and German (`-76` to `-79`).

## Scores

| Section | Before | After |
|---|---|---|
| Visual hierarchy (8 checks) | 44% | 94% |
| Visual style (6) | 50% | 83% |
| Accessibility (7) | 79% | 93% |
| Navigation (5) | 60% | 100% |
| Usability (6) | 58% | 92% |
| Internationalisation (5) | 0% | 90% |
| **Overall** | **51%** | **92%** |

## What was wrong

- No page titles: a tab opened straight into its content (Assistant into two info cards), and
  only the highlighted tab said where you were.
- Close was a loose text button floating over the sheet's corner, overlapping the theme
  header and drifting outside the sheet.
- No icons anywhere: the navigation was a list of words.
- Theme cards repeated "Body text / Metadata / A link / mark" eight times and carried a
  "Select" or "Selected" word instead of a selected state; "Make a theme" was clipped at the
  bottom, its text running past its border, and "Set new theme" duplicated it.
- Provider presets read as plain text ("Groq…", "OpenAI…").
- Writing: seven toggles with no descriptions ("Natural voice", "Inline completions" unexplained),
  no grouping, and the web's Completion pause setting missing.
- System: rows without separators; detail lines floating between rows.
- No way to choose a language; every word was English and hard-coded.

## What changed

- A header on every page (its name and one line on what it is for) and a close icon with a
  tooltip; the sheet's navigation has the web's own icons (`build.rs` generates them from
  `gui/src/assets/icons`), grouped under Workspace, Preferences and System.
- Rows live in bordered cards with hairlines between them, each with a label, a description
  and its control; switches are whole-row targets announced as switches.
- Theme blocks: a wordless thumbnail drawn from each theme's colours, a check badge on the
  selected one, a two-line note, one size for every card, and a dashed "Make a theme" tile;
  Edit and Delete for your own theme are icon buttons.
- Presets are tiles with a monogram (OpenRouter's logo) and a plus.
- Writing is grouped (Editing, Assistant help, Accessibility), described, and has
  Completion pause.
- A Language tab: follow the system, or English, Français, Español, Deutsch or العربية, each
  named in its own language and in the current one. Arabic lays the interface out right to
  left.

## Not done yet

- Only Settings is translated. The library, editor, menus and assistant still read in English
  in every language (their strings are not in the catalog yet).
- The French, Spanish, German and Arabic catalogs were drafted by machine translation; they
  need a native speaker's review before release.
- Spellcheck still follows the system's dictionary, not the interface language.

# Polish pass (2026-12-22, later)

- **Overflow audit** (`src/overflow_tests.rs`): every element must stay inside its parent's
  settled layout unless the parent scrolls that way or the text truncates on purpose. The
  full sweep (18 screens: library views, every Settings tab, onboarding, the editor and its
  dialogs; 1280x840 and 1024x700; English, German and Arabic) runs with `--ignored`; English
  and German at the narrow size run with every test run. It found the Zotero form (text
  fields 65pt wider than their columns, the library choices up to 120pt past the card) and
  the German "Make a theme" caption; both are fixed and the sweep is clean.
- **Live preview**: Appearance opens with a small kahku drawn from the current theme,
  reading font, paper texture, wallpaper (panel opacity and dim included) and library
  density. It stays pinned while the controls scroll under it.
- **Controls**: switches with a sliding, shadowed knob on a spring (mirrored right to left),
  radios whose dot springs in, check badges that grow and fade in on chosen tiles, a
  selection that glides between options in segmented controls, the Mode cards, the reading
  fonts and the Settings tabs (`El::matched`), and tiles that press in. There are no
  checkboxes in the app; on/off settings are switches.
- **Copy**: every Settings message rewritten to the house style (plain labels, nothing said
  twice, no dashes, calm errors), with the translations brought in line, and the copy
  outside Settings rewritten the same way. Tests now compare against catalog messages by
  key, not pinned English.
