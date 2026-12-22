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
