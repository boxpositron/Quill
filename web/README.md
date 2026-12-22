# kahku marketing site

Vue 3 + Vite marketing site for **kahku** — A desktop editor for long-form
writing with built-in AI — built around real captures from the desktop app in
`gui/` (a large, interactive product film standing alone in the hero and three
app stills inside the page) plus truthful product copy.

The site keeps its existing dark technical editorial look: a rounded floating
dark nav bar with centered links and compact right actions, a centered display
headline in Funnel Display, and a product shot that breaks wider than the text
column, after [Dokki](https://dokki.one/). Beneath it, a scrolling strip names
the tools the desktop app actually detects in Settings (from
`gui/src-tauri/src/cli_tools.rs`). The editorial body keeps its
[OpenCode.ai](https://opencode.ai/) structure and quieter notes from
[Claude Code](https://claude.com/product/claude-code) and
[OpenDesign.ai](https://open-design.ai/), over the supplied blue-lavender
backdrop image. No CSS gradients, no fake UI previews, and no unverified
compatibility claims.

## kahku branding

The supplied kahku brand kit (`kahku-brand.zip`, 2026-12-19) replaces the old
Quill brand on the site: the lowercase **kahku** name and copy, the folded-page
document symbol and wordmark lockups, and the black rounded-square app icon used
as the favicon and touch icon.

- `public/assets/brand/kahku-horizontal-inverse.svg` — white header and footer
  lockup on the dark bar and footer.
- `public/assets/brand/kahku-horizontal.svg` — dark lockup on light surfaces.
- `public/assets/brand/kahku-app-icon.svg` — black rounded-square app icon
  (favicon), with `kahku-app-icon-192.png` fallback.
- `public/assets/brand/kahku-icon.svg`, `kahku-icon-inverse.svg`,
  `kahku-stacked.svg`, `kahku-stacked-inverse.svg` and matching PNG exports.
- Brand kit palette: ink `#111111`, accent `#666666`, paper `#FFFFFF`; the site
  keeps its previous dark UI tokens over that identity and its blue-lavender
  hero backdrop (`public/assets/brand/hero-backdrop.webp`).

The real GitHub repository, release tags, and release asset filenames still use
`mars-shal/Quill` and `Quill_…` because that is what GitHub publishes; release
titles on the download page drop the legacy `Quill ` prefix for display, and
the visible site copy uses kahku throughout.

## Product media

The hero film and stills are captured from the real app in `gui/` (browser
dev mode, dark theme, with its development sample drafts). The film only shows
real interactions — opening a draft, jumping to an outline section, opening the
File menu and Export dialog, choosing PDF, cancelling, and returning to the
library. No AI response or export completion is staged.

| File | Use |
| --- | --- |
| `public/assets/images/app-editor.webp` | Hero film poster (2400×1350) |
| `public/assets/images/app-library.webp` | Library still (1600×900) |
| `public/assets/images/app-menu.webp` | File menu still (1600×900) |
| `public/assets/images/app-export.webp` | Export dialog still (1600×900) |
| `public/assets/video/product-film.webm` / `.mp4` | Silent 17-second hero loop (1600×900) |

`HeroProduct.vue` breaks the film out to `min(1320px, 100vw - 48px)` with no
side panel. Clicking the frame or the floating **Play/Pause film** button toggles it; the
button stays visible over the upper-right of the shot, is keyboard reachable,
and the progress display is decorative rather than a fake control. The muted
inline film autoplays only while at least 35% of it is in view and the tab is
visible. With `prefers-reduced-motion: reduce` or Save-Data
it stays paused on its editor poster until the visitor explicitly plays it.
The control uses a transform-only press transition, `scale(0.97)` on press,
fine-pointer-only hover, and a focus-visible outline. `ProductMedia.vue` keeps
the three lazy-loaded stills in “Inside kahku”; the film is not embedded twice.

## Agent strip

`AgentStrip.vue` lists the eight integrations the desktop app detects and can
adopt with one click: Ollama, LM Studio, Claude Code, Codex CLI, Gemini CLI,
Aider, LLM, and OpenCode. Each is paired with a simple line glyph rather than
a vendor logo file. The marquee repeats the set once for a seamless
transform-only loop, pauses with the explicit button or on fine-pointer hover,
and becomes a static wrapped list under `prefers-reduced-motion: reduce`.

## Download page

`download.html` is a second Vite entry mounted by `src/download.js` and
`DownloadPage.vue`, sharing the site header, footer, tokens, and `styles.css`.
It is served at `/download`: Vite middleware rewrites that path in dev and
preview, and Vercel's `cleanUrls` resolves it in production.

The page opens with the latest public builds from GitHub Releases. On mount it
fetches `api.github.com/repos/mars-shal/Quill/releases`, normalizes release
assets by platform (Linux: AppImage, `.deb`, `.rpm`; Windows: `.exe`, `.msi`),
and links every download directly to its GitHub asset URL. If the API is
unreachable it keeps the truthful snapshot in `src/lib/releases.js` (Linux
Build #107, v0.107.0; Windows Build #106, v0.106.0; saved December 18, 2026)
and says so in the status line. The page also carries copyable install commands
per package and the clone / `uv sync` / Tauri build steps from the repository
README. Both the install cards and the GitHub steps section are icon-led:
format marks (AppImage, Debian, Fedora, Windows), direct download icons on each
asset, icon-bulleted requirements, and a small clone → `uv sync` →
`npm install` → `tauri:dev` flow strip above the command box.

## Icons

Small line icons on the home and download pages come from the
[allsvgicons](https://allsvgicons.com/) shadcn registry as inline SVGs under
`src/icons/`, so builds never fetch them at runtime. `src/lib/icons.js` loads
every file eagerly as raw markup, and `SiteIcon.vue` renders one at a given
size with `currentColor`. To add another icon, take its registry name — the
`<set>:<name>` part of a URL like
`https://i.allsvgicons.com/r/mingcute:windows-line.json` — and run:

```bash
npm run icon:add -- mingcute:windows-line simple-icons:debian
```

The script saves `src/icons/<set>-<name>.svg`; a missing icon simply renders
nothing, so there is no broken image state.

## Run

```bash
cd web
npm install
npm run dev
```

Then open `http://localhost:5173/` (home) or `http://localhost:5173/download`.

## Preview production build

```bash
npm run build
npm run preview
```

Then open `http://localhost:4173/` or `http://localhost:4173/download`.

## Verify

```bash
npm run build
npm run verify
```

`verify.mjs` checks the Vue component tree, kahku brand assets, page content,
reactive interactions, and the compiled production bundle.

## Deploy to Vercel

This folder is a standalone Vite project ready for Vercel. Import the
repository, set **Root Directory** to `web`, and use the included
`vercel.json`:

- Framework Preset: `Vite`
- Build Command: `npm run build`
- Output Directory: `dist`
- Install Command: `npm install`

Then enable **Web Analytics** for the project in the Vercel dashboard; the
site mounts `@vercel/analytics/vue` on both pages and the script is served from
`/_vercel/insights/script.js` by Vercel. That path does not exist on a local
`npm run preview`, so the browser will log a harmless 404 there. No other
environment variables or server functions are required; the site is static.

`@vercel/analytics/vue` imports `useRoute` from `vue-router` (an optional peer),
so `vue-router` is installed for Vite to resolve the import. The site stays a
two-page Vite build without client-side routing: `src/lib/analytics-route.js`
provides a minimal reactive route for the current URL through
`routeLocationKey`, so the Analytics component sends one explicit pageview per
page and turns off the script's built-in auto-tracking.
