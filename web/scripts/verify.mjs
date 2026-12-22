/**
 * kahku marketing web verification.
 * Run after `npm run build` to also verify the production bundle.
 */
import { existsSync, readFileSync, readdirSync } from 'node:fs'
import { join, resolve } from 'node:path'

const root = resolve(process.cwd())
const failures = []
let total = 0
const ok = (name, cond, detail = '') => {
  total += 1
  if (!cond) failures.push(`${name}${detail ? ` — ${detail}` : ''}`)
}
const read = (file) => readFileSync(join(root, file), 'utf8')
const exists = (file) => existsSync(join(root, file))

const required = [
  'index.html',
  'download.html',
  'package.json',
  'vite.config.js',
  'vercel.json',
  'src/main.js',
  'src/download.js',
  'src/App.vue',
  'src/styles.css',
  'src/lib/releases.js',
  'src/lib/icons.js',
  'src/lib/analytics-route.js',
  'src/icons/mingcute-windows-line.svg',
  'src/icons/mingcute-linux-line.svg',
  'src/icons/simple-icons-debian.svg',
  'src/icons/simple-icons-fedora.svg',
  'scripts/fetch-icons.mjs',
  'src/components/SiteHeader.vue',
  'src/components/SiteIcon.vue',
  'src/components/HeroSection.vue',
  'src/components/HeroProduct.vue',
  'src/components/AgentStrip.vue',
  'src/components/InsideSection.vue',
  'src/components/ProductMedia.vue',
  'src/components/SetupSection.vue',
  'src/components/OpenSourceSection.vue',
  'src/components/FaqSection.vue',
  'src/components/SiteFooter.vue',
  'src/components/GetKahkuDialog.vue',
  'src/components/DownloadPage.vue',
  'src/components/CommandBox.vue',
]
for (const file of required) ok(`exists: ${file}`, exists(file))

const pkg = JSON.parse(read('package.json'))
ok('vue dependency present', Boolean(pkg.dependencies?.vue), JSON.stringify(pkg.dependencies))
ok('vite dependency present', Boolean(pkg.devDependencies?.vite), JSON.stringify(pkg.devDependencies))
ok('Vercel Analytics dependency present', Boolean(pkg.dependencies?.['@vercel/analytics']), JSON.stringify(pkg.dependencies))
ok('vue-router peer present for @vercel/analytics/vue', Boolean(pkg.dependencies?.['vue-router']), JSON.stringify(pkg.dependencies))
ok('dev script', pkg.scripts?.dev === 'vite')
ok('build script', pkg.scripts?.build === 'vite build')
ok('preview script', pkg.scripts?.preview === 'vite preview')
const vercel = JSON.parse(read('vercel.json'))
ok('vercel framework vite', vercel.framework === 'vite')
ok('vercel output dist', vercel.outputDirectory === 'dist')
ok('vercel keeps clean URLs for /download', vercel.cleanUrls === true)
const viteConfig = read('vite.config.js')
ok('vite builds both home and download pages', viteConfig.includes("entry('./index.html')") && viteConfig.includes("entry('./download.html')"))
ok('vite rewrites /download for dev and preview', viteConfig.includes("path === '/download'") && viteConfig.includes('configurePreviewServer'))

const index = read('index.html')
ok('index mounts /app', index.includes('id="app"'))
ok('index loads /src/main.js', index.includes('/src/main.js'))
ok('index uses the dark theme color', index.includes('name="theme-color" content="#0c0c0e"'))
ok('index carries kahku metadata and favicon', index.includes('<title>kahku —') && index.includes('content="kahku is a local-first') && index.includes('/assets/brand/kahku-app-icon.svg') && index.includes('/assets/brand/kahku-app-icon-192.png'))
const app = read('src/App.vue')
ok('home page mounts Vercel Analytics', app.includes("import { Analytics } from '@vercel/analytics/vue'") && app.includes('<Analytics />'))
const agentStripRequirements = ['SiteHeader', 'HeroSection', 'AgentStrip', 'InsideSection', 'SetupSection', 'OpenSourceSection', 'FaqSection', 'SiteFooter', 'GetKahkuDialog']
for (const name of agentStripRequirements) {
  ok(`App.vue mounts ${name}`, app.includes(`<${name}`) && app.includes(`${name} from './components/${name}.vue'`))
}
const downloadScript = read('src/download.js')
ok('download.js mounts DownloadPage with shared styles', downloadScript.includes("DownloadPage from './components/DownloadPage.vue'") && downloadScript.includes("import './styles.css'") && downloadScript.includes(".mount('#app')"))
const mainScript = read('src/main.js')
const analyticsRoute = read('src/lib/analytics-route.js')
ok('both entries provide the current page route to Vercel Analytics', mainScript.includes('provideAnalyticsRoute(app)') && downloadScript.includes('provideAnalyticsRoute(app)') && analyticsRoute.includes('routeLocationKey') && analyticsRoute.includes('window.location.pathname'))

// Every /assets/... reference in templates/CSS/pages must exist in public/.
const sourceFiles = ['index.html', 'download.html', 'src/styles.css', 'src/download.js', ...readdirSync(join(root, 'src/components')).filter((f) => f.endsWith('.vue')).map((f) => `src/components/${f}`)]
const assets = new Set()
for (const file of sourceFiles) {
  for (const match of read(file).matchAll(/["'(](\/assets\/[^"')\s]+)["')]/g)) assets.add(match[1])
}
for (const ref of [...assets].sort()) ok(`asset exists: ${ref}`, exists(join('public', ref.replace(/^\//, ''))))

const source = sourceFiles.map(read).join('\n')
for (const phrase of [
  'The page is the point.',
  'Everything stays with the draft.',
  'Your setup, your choice.',
  'Built in public. Kept on your machine.',
  'Get kahku running.',
  'Does kahku work offline?',
  'Get kahku.',
  'The latest Linux and Windows builds come straight from GitHub Releases.',
  'Latest releases',
  'GitHub steps',
]) ok(`content present: ${phrase}`, source.includes(phrase))

const header = read('src/components/SiteHeader.vue')
ok('header is a floating top bar, not a left rail', header.includes('class="site-header"') && header.includes('class="header-inner"') && !header.includes('site-rail'))
ok('mobile navigation state is reactive', header.includes('menuOpen') && header.includes('aria-expanded'))
ok('header wordmark uses the inverse kahku lockup on the dark bar', header.includes('/assets/brand/kahku-horizontal-inverse.svg') && !header.includes('quill-logo') && !header.includes('quill-hero-bg'))
ok('header renders primary anchor nav', header.includes('header-nav') && header.includes('links'))
ok('header tracks the active section', header.includes('IntersectionObserver') && header.includes('aria-current'))
ok('header links the real GitHub repository', header.includes('https://github.com/mars-shal/Quill'))
ok('header keeps a compact right action group', header.includes('header-side') && header.includes('header-actions') && header.includes('pill pill-ghost') && header.includes('pill pill-solid') && header.includes('Build from source') && header.includes('Get kahku'))
ok('header Get kahku and source links route to the download page', header.includes("isHome ? '/download' : '#downloads'" ) && header.includes("isHome ? '/download#source' : '#source'"))
ok('header links stay page-aware on the download page', header.includes("page: { type: String, default: 'home' }") && header.includes("isHome.value ? '#inside' : '/#inside'"))
ok('header has a scroll state', header.includes('is-scrolled') && header.includes('window.scrollY'))
ok('header links the download page from the main nav', header.includes("id: 'download', label: 'Download', href: isHome.value ? '/download' : '#downloads', page: true") && header.includes("if (link.page) return !isHome.value"))

const siteIcon = read('src/components/SiteIcon.vue')
const iconsLib = read('src/lib/icons.js')
ok('icons render inline SVG at a controllable size', siteIcon.includes('v-html="svg"') && siteIcon.includes('--icon-size') && siteIcon.includes('aria-hidden="true"'))
ok('icons are vendored and loaded without the network', iconsLib.includes("import.meta.glob('../icons/*.svg'") && iconsLib.includes("query: '?raw'"))
const iconAdd = pkg.scripts?.['icon:add']
ok('icon:add script fetches from the allsvgicons registry', iconAdd === 'node scripts/fetch-icons.mjs')
for (const iconFile of readdirSync(join(root, 'src/icons')).filter((f) => f.endsWith('.svg'))) {
  const markup = read(`src/icons/${iconFile}`)
  ok(`vendored icon is valid SVG: ${iconFile}`, markup.includes('<svg') && markup.includes('viewBox="0 0 24 24"') && !/<script/i.test(markup))
}
ok('download page uses icons on releases, install, and hero chips', read('src/components/DownloadPage.vue').includes('mingcute-linux-line') && read('src/components/DownloadPage.vue').includes('mingcute-windows-line') && read('src/components/DownloadPage.vue').includes('mingcute-download-line') && read('src/components/DownloadPage.vue').includes('simple-icons-debian') && read('src/components/DownloadPage.vue').includes('simple-icons-fedora') && read('src/components/DownloadPage.vue').includes('mingcute-shield-line'))
ok('command box uses terminal and copy icons', read('src/components/CommandBox.vue').includes('mingcute-terminal-line') && read('src/components/CommandBox.vue').includes('mingcute-copy-line') && read('src/components/CommandBox.vue').includes('mingcute-check-line'))
ok('home hero and setup CTAs use download icons', read('src/components/HeroSection.vue').includes('mingcute-download-line') && read('src/components/SetupSection.vue').includes('mingcute-download-line'))
ok('mobile menu overlay has a scroll lock', header.includes('mobile-menu') && header.includes('menu-open'))
ok('mobile menu closes on Escape and desktop resize', header.includes("event.key === 'Escape'") && header.includes('matchMedia'))

const agent = read('src/components/AgentStrip.vue')
const detectedTools = ['Ollama', 'LM Studio', 'Claude Code', 'Codex CLI', 'Gemini CLI', 'Aider', 'LLM', 'OpenCode']
const toolPositions = detectedTools.map((name) => agent.indexOf(`label: '${name}'`))
ok('agent strip names the real detected tools in cli_tools.rs order', toolPositions.every((pos, index) => pos >= 0 && (index === 0 || pos > toolPositions[index - 1])))
ok('agent strip heading matches the reference line', agent.includes('Works with the agents you already use'))
ok('agent strip is a duplicated loop with the copy hidden from AT', agent.includes('v-for="set in 2"') && agent.includes(':aria-hidden="set === 2 ? \'true\' : undefined"'))
ok('agent strip has an explicit pause control and reduced-motion path', agent.includes('agent-toggle') && agent.includes('Pause integration strip animation') && agent.includes('Play integration strip animation') && agent.includes("matchMedia('(prefers-reduced-motion: reduce)')"))

const hero = read('src/components/HeroSection.vue')
ok('hero mounts the interactive product and nothing beside it', hero.includes("import HeroProduct from './HeroProduct.vue'") && hero.includes('<HeroProduct') && !hero.includes('hero-spec') && !hero.includes('At a glance'))
ok('hero keeps the announcement strip', hero.includes('announce-tag'))
ok('hero Get kahku opens the download page', hero.includes('href="/download"') && hero.includes('Get kahku') && !hero.includes('openGetDialog'))

const film = read('src/components/HeroProduct.vue')
ok('hero product is a real video element, not a fake UI', film.includes('<video') && film.includes('product-film.webm') && film.includes('product-film.mp4'))
ok('hero product uses the real editor still as its poster', film.includes('poster="/assets/images/app-editor.webp"'))
ok('hero video declares its real 16:9 size', film.includes('width="1600"') && film.includes('height="900"'))
ok('product film is muted, looping, inline, and metadata-preloaded', /<video\b[^>]*\bmuted\b/s.test(film) && /<video\b[^>]*\bloop\b/s.test(film) && /<video\b[^>]*\bplaysinline\b/s.test(film) && film.includes('preload="metadata"'))
ok('product film has no attribute autoplay; playback is gated in script', !/<video\b[^>]*\bautoplay\b/s.test(film) && film.includes('IntersectionObserver') && film.includes('visibilitychange'))
ok('product film respects reduced motion and Save-Data', film.includes("matchMedia('(prefers-reduced-motion: reduce)')") && film.includes('saveData') && film.includes('autoPlayAllowed'))
ok('product film stops offscreen and offers an accessible toggle', film.includes('threshold: 0.35') && film.includes('film-toggle') && film.includes("'Pause product film' : 'Play product film'") && film.includes("'Pause film' : 'Play film'"))
ok('film frame and button toggle without double-firing', film.includes('class="film-frame" @click="toggleFilm"') && film.includes('@click.stop="toggleFilm"'))
ok('product film shows progress and honest caption', film.includes('film-progress') && film.includes('Actual app capture') && film.includes('development sample drafts'))

const inside = read('src/components/InsideSection.vue')
ok('inside section uses a feature grid', inside.includes('feature-grid') && inside.includes('features'))
ok('inside section mounts the product stills', inside.includes("import ProductMedia from './ProductMedia.vue'") && inside.includes('<ProductMedia'))

const media = read('src/components/ProductMedia.vue')
ok('media gallery uses three real stills', ['app-library.webp', 'app-menu.webp', 'app-export.webp'].every((name) => media.includes(`/assets/images/${name}`)) && media.includes('media-gallery') && media.includes('loading="lazy"'))
ok('media copy names the real export formats', ['Web page', 'PDF', 'Word', 'EPUB', 'Markdown'].every((word) => media.includes(word)))
ok('the film is not duplicated inside the page', !media.includes('<video') && !media.includes('product-film'))
ok('old quill media is gone from source and disk', !sourceFiles.map(read).join('\n').includes('quill-editor') && !exists('public/assets/images/quill-editor.webp') && !exists('public/assets/images/quill-library.webp') && !exists('public/assets/images/quill-menu.webp') && !exists('public/assets/images/quill-export.webp') && !exists('public/assets/video/quill-product-film.mp4'))
for (const asset of ['public/assets/images/app-editor.webp', 'public/assets/images/app-library.webp', 'public/assets/images/app-menu.webp', 'public/assets/images/app-export.webp', 'public/assets/video/product-film.mp4', 'public/assets/video/product-film.webm']) {
  ok(`media file exists: ${asset.split('/').pop()}`, exists(asset))
}

const setup = read('src/components/SetupSection.vue')
ok('setup section uses numbered steps', setup.includes('step-list') && setup.includes('step-row') && setup.includes('step-num'))
ok('setup actions are real links or dialog triggers', setup.includes('openGetDialog') && setup.includes('https://github.com/mars-shal/Quill#getting-started'))
ok('setup offline Get kahku opens the download page without a new tab', setup.includes("href: '/download'") && setup.includes('external: false'))

const oss = read('src/components/OpenSourceSection.vue')
ok('open source section has stat row and local card', oss.includes('stat-row') && oss.includes('local-card'))
ok('open source facts stay truthful', oss.includes("value: '5'") && oss.includes("value: '11'") && oss.includes("value: '0'") && oss.includes("value: 'MIT'"))
ok('open source build link goes to the download page source steps', oss.includes('href="/download#source"'))

const dialog = read('src/components/GetKahkuDialog.vue')
ok('build dialog mentions prebuilt downloads and links the download page', dialog.includes('Prebuilt Linux and Windows packages are on the download page') && dialog.includes('href="/download"') && dialog.includes('Get kahku running.') && dialog.includes('opens the kahku desktop window.'))

const faq = read('src/components/FaqSection.vue')
ok('faq uses native details accordion', faq.includes('<details') && faq.includes('<summary'))

const footer = read('src/components/SiteFooter.vue')
ok('footer uses the real GitHub repository', footer.includes('https://github.com/mars-shal/Quill'))
ok('footer links the download page and GitHub releases', footer.includes('/download') && footer.includes('https://github.com/mars-shal/Quill/releases'))
ok('footer anchors stay page-aware on the download page', footer.includes("page: { type: String, default: 'home' }") && footer.includes('sectionHref'))
ok('footer uses the inverse kahku lockup and lowercase brand', footer.includes('/assets/brand/kahku-horizontal-inverse.svg') && footer.includes('alt="kahku"') && footer.includes('© 2026 kahku contributors'))

const downloadPage = read('src/components/DownloadPage.vue')
const releaseLib = read('src/lib/releases.js')
const commandBox = read('src/components/CommandBox.vue')
const downloadHtml = read('download.html')
ok('download page metadata is page-specific', downloadHtml.includes('<title>Download kahku — Linux and Windows builds</title>') && downloadHtml.includes('content="Download the latest kahku Linux and Windows builds from GitHub Releases') && downloadHtml.includes('src="/src/download.js"') && downloadHtml.includes('/assets/brand/kahku-app-icon.svg'))
ok('download page reuses the site header and footer in download mode', downloadPage.includes('<SiteHeader page="download"') && downloadPage.includes('<SiteFooter page="download"'))
ok('download page mounts Vercel Analytics', downloadPage.includes("import { Analytics } from '@vercel/analytics/vue'") && downloadPage.includes('<Analytics />'))
ok('download page renders release cards with direct GitHub asset links', downloadPage.includes('release-grid') && downloadPage.includes('v-for="release in releaseList"') && downloadPage.includes('v-for="asset in release.assets"') && downloadPage.includes(':href="asset.url"') && downloadPage.includes(':download="asset.name"') && downloadPage.includes('{{ releaseTitle(release) }}'))
ok('download page refreshes from GitHub Releases and keeps a fallback', downloadPage.includes('fetchLatestReleases') && downloadPage.includes("releaseStatus.value = 'live'") && downloadPage.includes("releaseStatus.value = 'fallback'") && releaseLib.includes('api.github.com/repos/mars-shal/Quill/releases'))
ok('release snapshot uses the kahku display name and real Linux asset names', releaseLib.includes("releaseName: 'Linux Build #107'") && !releaseLib.includes("releaseName: 'Quill") && releaseLib.includes("replace(/^(?:Quill|kahku)\\s+/i, '')") && releaseLib.includes("tag: 'linux-build-107'") && releaseLib.includes("version: '0.107.0'") && ['Quill_0.107.0_amd64.AppImage', 'Quill_0.107.0_amd64.deb', 'Quill-0.107.0-1.x86_64.rpm'].every((name) => releaseLib.includes(name)))
ok('release snapshot uses the kahku display name and real Windows asset names', releaseLib.includes("releaseName: 'Windows Build #106'") && releaseLib.includes("tag: 'windows-build-106'") && releaseLib.includes("version: '0.106.0'") && ['Quill_0.106.0_x64-setup.exe', 'Quill_0.106.0_x64_en-US.msi'].every((name) => releaseLib.includes(name)))
ok('release snapshot points at the actual GitHub tag and asset URLs', releaseLib.includes('/tag/linux-build-107') && releaseLib.includes('/download/windows-build-106/Quill_0.106.0_x64-setup.exe') && releaseLib.includes('/download/linux-build-107/Quill_0.107.0_amd64.AppImage'))
ok('download page shows Linux install steps for every release format', downloadPage.includes('chmod +x') && downloadPage.includes('sudo apt install') && downloadPage.includes('sudo dnf install') && downloadPage.includes("findAsset(releases.value.linux, 'AppImage')"))
ok('download page shows Windows install steps from the release assets', downloadPage.includes('install-files') && downloadPage.includes('file-action') && downloadPage.includes('Run the installer') && downloadPage.includes('Open kahku and write') && downloadPage.includes('windowsExe') && downloadPage.includes('windowsMsi'))
ok('release cards use icons instead of text-heavy chrome', downloadPage.includes('release-mark') && downloadPage.includes('class="release-badge" role="img" aria-label="Latest release"') && downloadPage.includes('mingcute-sparkles-line') && downloadPage.includes('mingcute-tag-line') && downloadPage.includes('mingcute-calendar-line') && downloadPage.includes('mingcute-github-line') && downloadPage.includes('class="release-github"'))
ok('release asset rows use format icons and compact sizes', downloadPage.includes('formatIcon(asset)') && downloadPage.includes('asset-icon') && downloadPage.includes('asset-size') && !downloadPage.includes('asset-format') && !downloadPage.includes('asset-hint') && !/>Latest release<\/span>/.test(downloadPage))
ok('download page carries the GitHub build steps from the README', downloadPage.includes("'git clone https://github.com/mars-shal/Quill.git'") && downloadPage.includes("'uv sync'") && downloadPage.includes("'npm install'") && downloadPage.includes("'npm run tauri:dev'") && downloadPage.includes('Node.js 20+') && downloadPage.includes('Rust 1.88+') && downloadPage.includes('libwebkit2gtk-4.1-dev') && downloadPage.includes('https://github.com/mars-shal/Quill#getting-started'))
ok('install cards use icon marks and direct asset download actions', downloadPage.includes('install-head') && downloadPage.includes('card-mark') && downloadPage.includes('simple-icons-appimage') && downloadPage.includes('icon-action') && downloadPage.includes('simple-icons-debian') && downloadPage.includes('simple-icons-fedora') && !downloadPage.includes('install-copy'))
ok('source cards use icon headings and build flow chips', downloadPage.includes('card-head') && downloadPage.includes('source-flow') && ['simple-icons-git', 'simple-icons-nodedotjs', 'simple-icons-rust', 'simple-icons-astral', 'simple-icons-linux', 'simple-icons-tauri', 'simple-icons-github', 'mingcute-book-line'].every((icon) => downloadPage.includes(icon)) && !downloadPage.includes('source-step-list'))
ok('command boxes are copyable, keyboard reachable, and announce copy state', commandBox.includes('copy-btn') && commandBox.includes('aria-live="polite"') && commandBox.includes('tabindex="0"') && commandBox.includes('navigator.clipboard'))

const styles = read('src/styles.css')
ok('download page styles cover hero, releases, install, and source', ['download-hero', 'release-grid', 'release-card', 'install-grid', 'source-grid', 'version-chip'].every((name) => styles.includes(`.${name}`)))
ok('icon wrapper styles are defined', styles.includes('.site-icon') && styles.includes('.site-icon > svg'))
ok('download inline code styles never leak into command boxes', !styles.includes('.install-card code') && !styles.includes('.source-commands code') && styles.includes('.install-steps code,') && styles.includes('.req-list code,') && styles.includes('.source-note code {'))
ok('dark background token matches OpenCode dark', styles.includes('--bg: #0c0c0e'))
ok('header height token', styles.includes('--header-h: 64px'))
ok('content width token', styles.includes('--container: 1110px'))
ok('mono display font token', styles.includes('--font-mono: "DM Mono"'))
ok('hero title uses the display face after Dokki', /\.hero-copy h1\s*\{[^}]*font-family:\s*var\(--font-display\)/s.test(styles) && /\.hero-copy\s*\{[^}]*text-align:\s*center/s.test(styles))
ok('hero product breaks wider than the text column', /\.hero-product\s*\{[^}]*width:\s*min\(1320px,\s*calc\(100vw - 48px\)\)/s.test(styles) && styles.includes('transform: translateX(-50%)'))
ok('fixed header bar on desktop', /\.site-header\s*\{[^}]*position:\s*fixed/s.test(styles))
ok('hero backdrop carries the blue-lavender image full-bleed behind the header', app.includes('class="hero-backdrop"') && /\.hero-backdrop\s*\{[^}]*url\("\/assets\/brand\/hero-backdrop\.webp"\)[^}]*cover/s.test(styles))
ok('header is a rounded floating dark bar', /\.site-header\s*\{[^}]*inset:\s*14px 0 auto/s.test(styles) && /\.header-inner\s*\{[^}]*border-radius:\s*16px/s.test(styles) && /\.header-inner\s*\{[^}]*background:\s*rgba\(12, 12, 14, 0\.78\)/s.test(styles))
ok('header nav sits centered between wordmark and actions', /\.header-inner\s*\{[^}]*grid-template-columns:\s*auto minmax\(0, 1fr\) auto/s.test(styles) && /\.header-nav\s*\{[^}]*justify-self:\s*center/s.test(styles))
ok('index preloads the hero backdrop', index.includes('rel="preload" as="image" href="/assets/brand/hero-backdrop.webp"'))
ok('index preloads the hero editor capture', index.includes('rel="preload" as="image" href="/assets/images/app-editor.webp"'))
ok('content clears the fixed header', styles.includes('padding-top: calc(var(--header-h) + 22px)') && styles.includes('scroll-padding-top: calc(var(--header-h) + 20px)'))
ok('Dokki-style pill radius and press feedback', /\.pill\s*\{[^}]*border-radius:\s*10px/s.test(styles) && /\.pill:active\s*\{[^}]*scale\(0\.97\)/s.test(styles))
ok('scroll state deepens the floating bar', styles.includes('.site-header.is-scrolled .header-inner'))
ok('header collapses to a compact mobile bar', styles.includes('@media (max-width: 900px)') && styles.includes('.header-mobile') && /\.site-header\s*\{[^}]*inset:\s*10px 0 auto/s.test(styles))
ok('left rail styles removed', !styles.includes('.site-rail') && !styles.includes('.rail-nav'))
ok('agent strip marquee uses transform-only motion', styles.includes('.agent-strip') && styles.includes('@keyframes agent-scroll') && /@keyframes agent-scroll\s*\{[\s\S]*?translateX\(0\)[\s\S]*?translateX\(-50%\)/s.test(styles) && /\.agent-track\s*\{[^}]*animation:\s*agent-scroll/s.test(styles))
ok('agent strip pauses on control and fine-pointer hover', styles.includes('.agent-strip.is-paused .agent-track') && /@media \(hover: hover\) and \(pointer: fine\)\s*\{[\s\S]*?\.agent-marquee:hover \.agent-track/s.test(styles))
ok('agent strip lays out statically for reduced motion', /@media \(prefers-reduced-motion: reduce\)[\s\S]*\.agent-track\s*\{[^}]*animation:\s*none/s.test(styles) && styles.includes('.agent-set[aria-hidden="true"]'))
ok('mobile menu overlay styled', styles.includes('.mobile-menu') && styles.includes('.mobile-nav'))
ok('feature grid exists', styles.includes('.feature-grid'))
ok('product film frame and control styled', styles.includes('.hero-product') && styles.includes('.film-frame') && styles.includes('.film-toggle'))
ok('hero product stands alone without the old spec sidebar', !styles.includes('.hero-spec') && !styles.includes('.hero-showcase') && !styles.includes('.hero-shot'))
ok('film controls remain clickable', styles.includes('.film-controls') && !styles.includes('.film-progress-row'))
ok('hero film focus ring stays light on the dark frame', /\.hero-product :where\(button\):focus-visible\s*\{[^}]*outline-color:\s*var\(--text\)/s.test(styles))
ok('film toggle floats over the product so it is visible on arrival', /\.film-toggle\s*\{[^}]*position:\s*absolute/s.test(styles) && /\.film-toggle\s*\{[^}]*top:\s*22px/s.test(styles) && /\.film-frame\s*\{[^}]*position:\s*relative/s.test(styles))
ok('product film control has responsive press feedback', /\.film-toggle:active\s*\{[^}]*scale\(0\.97\)/s.test(styles) && /\.film-toggle\s*\{[^}]*transition:\s*transform\s+140ms\s+var\(--ease\)/s.test(styles))
ok('product film hover only runs on fine pointers', /@media \(hover: hover\) and \(pointer: fine\)\s*\{\s*\.film-toggle:hover/s.test(styles))
ok('media gallery has a stacked fallback', styles.includes('.media-gallery') && styles.includes('grid-template-columns: 1fr'))
ok('film frame holds a 16:9 viewport', /\.film-viewport\s*\{[^}]*aspect-ratio:\s*16 \/ 9/s.test(styles))
ok('step rows exist', styles.includes('.step-row'))
ok('stat row exists', styles.includes('.stat-row'))
// kahku brand kit presence and visible-copy hygiene
const brandFiles = ['public/assets/brand/kahku-horizontal.svg', 'public/assets/brand/kahku-horizontal-inverse.svg', 'public/assets/brand/kahku-stacked.svg', 'public/assets/brand/kahku-icon.svg', 'public/assets/brand/kahku-icon-inverse.svg', 'public/assets/brand/kahku-app-icon.svg', 'public/assets/brand/kahku-app-icon.png', 'public/assets/brand/kahku-app-icon-192.png', 'public/assets/brand/kahku-stacked.png', 'public/assets/brand/kahku-horizontal.png', 'public/assets/brand/kahku-horizontal-inverse.png', 'public/assets/brand/hero-backdrop.webp']
for (const file of brandFiles) ok(`kahku brand kit file: ${file.split('/').pop()}`, exists(file))
for (const svgFile of ['kahku-horizontal.svg', 'kahku-horizontal-inverse.svg', 'kahku-stacked.svg', 'kahku-icon.svg', 'kahku-icon-inverse.svg', 'kahku-app-icon.svg']) {
  const svg = read(`public/assets/brand/${svgFile}`)
  ok(`kahku SVG is valid: ${svgFile}`, svg.includes('<svg') && svg.includes('kahku') && !/<script/i.test(svg))
}
ok('old quill brand files are gone from public/', ['quill-color.svg', 'quill-inverse.svg', 'quill-icon.png', 'quill-logo.png', 'quill-logo-inverse.png', 'quill-hero-bg.webp'].every((f) => !exists(`public/assets/brand/${f}`)))
ok('header and footer reference the inverse kahku lockup', header.includes('/assets/brand/kahku-horizontal-inverse.svg') && footer.includes('/assets/brand/kahku-horizontal-inverse.svg'))
ok('kahku brand name replaces old visible Quill copy', !source.includes('Get Quill') && !source.includes('>Quill<') && !source.includes('Is Quill') && !source.includes('Inside Quill') && !source.includes('Quill is a desktop editor') && !source.includes('Quill on GitHub'))
ok('real GitHub repository URLs and release assets stay intact', source.includes('https://github.com/mars-shal/Quill') && source.includes("'git clone https://github.com/mars-shal/Quill.git'") && source.includes("'cd Quill'") && releaseLib.includes('Quill_0.107.0_amd64.AppImage'))
ok('brand header comment and palette stay on the previous dark look', styles.includes('--bg: #0c0c0e') && styles.includes('--header-solid-bg: #fafafa') && styles.includes('hero-backdrop.webp') && !/gradient\(/i.test(styles))
ok('no gradients in stylesheet', !/gradient\(/i.test(styles))
ok('no remote font imports', !/fonts\.googleapis|fonts\.gstatic/i.test(styles))
ok('focus-visible states present', styles.includes(':focus-visible'))
ok('reduced motion fallback present', styles.includes('prefers-reduced-motion: reduce'))

if (exists('dist/index.html')) {
  const distHtml = read('dist/index.html')
  ok('dist index mounts app', distHtml.includes('id="app"'))
  const files = readdirSync(join(root, 'dist/assets'))
  const js = files.find((f) => /^main-.*\.js$/.test(f))
  const css = files.find((f) => /^styles-.*\.css$/.test(f))
  const sharedJs = files.find((f) => /^styles-.*\.js$/.test(f))
  const downloadJs = files.find((f) => /^download-.*\.js$/.test(f))
  ok('dist JS bundle built', Boolean(js), String(js))
  ok('dist CSS bundle built', Boolean(css), String(css))
  ok('dist shared JS bundle built', Boolean(sharedJs), String(sharedJs))
  ok('dist download JS bundle built', Boolean(downloadJs), String(downloadJs))
  if (sharedJs) {
    const shared = read(`dist/assets/${sharedJs}`)
    ok('built shared bundle includes Vercel Analytics', shared.includes('@vercel/analytics') && shared.includes('insights/script.js'))
  }
  ok('dist download page built', exists('dist/download.html'))
  ok('dist download page mounts app and loads its bundle', read('dist/download.html').includes('id="app"') && read('dist/download.html').includes('.js"'))
  if (js) {
    const bundle = read(`dist/assets/${js}`)
    for (const phrase of ['The page is the point.', 'Everything stays with the draft.', 'Your setup, your choice.', 'Built in public. Kept on your machine.']) {
      ok(`bundle contains: ${phrase}`, bundle.includes(phrase))
    }
  }
  if (downloadJs) {
    const bundle = read(`dist/assets/${downloadJs}`)
    for (const phrase of ['Latest releases', 'GitHub steps', 'Linux Build #107', 'Windows Build #106', 'linux-build-107', 'uv sync', 'Get kahku.']) {
      ok(`download bundle contains: ${phrase}`, bundle.includes(phrase))
    }
  }
  if (css) {
    const builtCss = read(`dist/assets/${css}`)
    ok('built CSS keeps DM Mono face', builtCss.includes('/assets/fonts/DMMono-400.woff2'))
    ok('built CSS keeps Funnel Display face', builtCss.includes('/assets/fonts/FunnelDisplay.woff2'))
    ok('built CSS keeps Inter face', builtCss.includes('/assets/fonts/Inter-400.woff2'))
  }
  ok('kahku brand assets copied', exists('dist/assets/brand/kahku-horizontal.svg') && exists('dist/assets/brand/kahku-horizontal-inverse.svg') && exists('dist/assets/brand/kahku-app-icon.svg') && exists('dist/assets/brand/kahku-app-icon-192.png'))
  ok('old quill brand assets are gone', !exists('dist/assets/brand/quill-logo-inverse.png') && !exists('dist/assets/brand/quill-hero-bg.webp') && !exists('dist/assets/brand/quill-logo.png') && !exists('public/assets/brand/quill-logo.png'))
  ok('hero backdrop copied', exists('dist/assets/brand/hero-backdrop.webp'))
  for (const asset of ['app-editor.webp', 'app-library.webp', 'app-menu.webp', 'app-export.webp']) {
    ok(`built image copied: ${asset}`, exists(`dist/assets/images/${asset}`))
  }
  ok('built film copied: mp4', exists('dist/assets/video/product-film.mp4'))
  ok('built film copied: webm', exists('dist/assets/video/product-film.webm'))
} else {
  console.log('! dist/index.html not found — run `npm run build` for bundle verification')
}

if (failures.length) {
  for (const failure of failures) console.log(`FAIL  ${failure}`)
  console.log(`\nFAILURES: ${total - failures.length}/${total}`)
  process.exit(1)
}
console.log(`ALL PASS: ${total}/${total} checks`)
