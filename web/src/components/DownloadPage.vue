<template>
  <div class="site-root download-page" id="top">
    <a class="skip-link" href="#main">Skip to content</a>
    <SiteHeader page="download" />
    <div class="site-main">
      <main id="main" class="content download-main">
        <section class="download-hero" aria-labelledby="download-title">
          <p class="download-kicker">Download</p>
          <h1 id="download-title">Get kahku.</h1>
          <p class="download-lede">
            The latest Linux and Windows builds come straight from GitHub Releases. Pick the package for your machine below, or follow the GitHub steps to build kahku from source.
          </p>
          <div class="download-hero-actions">
            <a class="btn btn-light" href="#downloads">Choose your build <SiteIcon name="mingcute-arrow-down-line" :size="14" /></a>
            <a class="hero-link" href="#source">Build from source <SiteIcon name="mingcute-arrow-down-line" :size="14" /></a>
          </div>
          <div class="download-meta" aria-live="polite">
            <span class="version-chip"><SiteIcon name="mingcute-linux-line" :size="13" /> Linux <strong>{{ linuxVersion }}</strong></span>
            <span class="version-chip"><SiteIcon name="mingcute-windows-line" :size="13" /> Windows <strong>{{ windowsVersion }}</strong></span>
            <span class="version-chip"><SiteIcon name="mingcute-shield-line" :size="13" /> MIT licensed</span>
          </div>
        </section>

        <section class="block download-section" id="downloads" aria-labelledby="downloads-title">
          <div class="block-label">
            <h2 id="downloads-title">Latest releases</h2>
          </div>
          <div class="block-body download-body">
            <p class="block-lead">
              Direct from GitHub Releases.
            </p>
            <p class="release-status" role="status" aria-live="polite">{{ releaseStatusText }}</p>

            <div class="release-grid">
              <article v-for="release in releaseList" :key="release.platform" class="release-card">
                <header class="release-head">
                  <span class="release-mark" aria-hidden="true">
                    <SiteIcon :name="platformIcon(release)" :size="20" />
                  </span>
                  <div class="release-heading">
                    <h3>{{ releaseTitle(release) }}</h3>
                    <p class="release-meta">
                      <span class="meta-item"><SiteIcon name="mingcute-tag-line" :size="12" /> v{{ release.version }}</span>
                      <span class="meta-item"><SiteIcon name="mingcute-calendar-line" :size="12" /> <time :datetime="release.publishedAt">{{ formatDate(release.publishedAt) }}</time></span>
                    </p>
                  </div>
                  <span class="release-badge" role="img" aria-label="Latest release" title="Latest release">
                    <SiteIcon name="mingcute-sparkles-line" :size="14" />
                  </span>
                </header>
                <p v-if="release.notes" class="release-notes">{{ release.notes }}</p>
                <ul class="asset-list" :aria-label="`${release.platformLabel} downloads`">
                  <li v-for="asset in release.assets" :key="asset.name">
                    <a class="asset-link" :href="asset.url" :download="asset.name" :title="`${asset.format} · ${asset.hint} · ${formatBytes(asset.size)}`">
                      <span class="asset-icon" aria-hidden="true"><SiteIcon :name="formatIcon(asset)" :size="17" /></span>
                      <span class="asset-name">{{ asset.name }}</span>
                      <span class="asset-size">{{ formatBytes(asset.size) }}</span>
                      <span class="asset-arrow" aria-hidden="true"><SiteIcon name="mingcute-download-line" :size="15" /></span>
                    </a>
                  </li>
                </ul>
                <a
                  class="release-github"
                  :href="release.htmlUrl"
                  target="_blank"
                  rel="noreferrer"
                  :aria-label="`View ${release.tag} on GitHub`"
                  :title="`View ${release.tag} on GitHub`"
                >
                  <SiteIcon name="mingcute-github-line" :size="16" />
                </a>
              </article>
            </div>

            <div class="release-foot">
              <a class="text-link" :href="releasesUrl" target="_blank" rel="noreferrer">
                All GitHub releases <span aria-hidden="true">→</span>
              </a>
              <span class="release-source">Release assets are hosted by GitHub.</span>
            </div>
          </div>
        </section>

        <section class="block download-section" id="install" aria-labelledby="install-title">
          <div class="block-label">
            <h2 id="install-title">Install</h2>
          </div>
          <div class="block-body download-body">
            <p class="block-lead">
              Pick a package for your machine. No account or model needed.
            </p>
            <div class="install-grid">
              <article v-if="appImage" class="install-card">
                <header class="install-head">
                  <span class="card-mark" aria-hidden="true"><SiteIcon name="simple-icons-appimage" :size="17" /></span>
                  <h3>AppImage</h3>
                  <a class="icon-action" :href="appImage.url" :download="appImage.name" :title="`Download ${appImage.name} · ${formatBytes(appImage.size)}`" :aria-label="`Download ${appImage.name}`">
                    <SiteIcon name="mingcute-download-line" :size="16" />
                  </a>
                </header>
                <CommandBox label="Terminal" :lines="appImageCommands" aria-label="AppImage commands" />
              </article>
              <article v-if="debAsset" class="install-card">
                <header class="install-head">
                  <span class="card-mark" aria-hidden="true"><SiteIcon name="simple-icons-debian" :size="16" /></span>
                  <h3>Debian / Ubuntu</h3>
                  <a class="icon-action" :href="debAsset.url" :download="debAsset.name" :title="`Download ${debAsset.name} · ${formatBytes(debAsset.size)}`" :aria-label="`Download ${debAsset.name}`">
                    <SiteIcon name="mingcute-download-line" :size="16" />
                  </a>
                </header>
                <CommandBox label="Terminal" :lines="debCommands" aria-label="Debian package install command" />
              </article>
              <article v-if="rpmAsset" class="install-card">
                <header class="install-head">
                  <span class="card-mark" aria-hidden="true"><SiteIcon name="simple-icons-fedora" :size="16" /></span>
                  <h3>Fedora / RHEL</h3>
                  <a class="icon-action" :href="rpmAsset.url" :download="rpmAsset.name" :title="`Download ${rpmAsset.name} · ${formatBytes(rpmAsset.size)}`" :aria-label="`Download ${rpmAsset.name}`">
                    <SiteIcon name="mingcute-download-line" :size="16" />
                  </a>
                </header>
                <CommandBox label="Terminal" :lines="rpmCommands" aria-label="RPM package install command" />
              </article>
              <article v-if="windowsExe || windowsMsi" class="install-card">
                <header class="install-head">
                  <span class="card-mark" aria-hidden="true"><SiteIcon name="mingcute-windows-line" :size="17" /></span>
                  <h3>Windows</h3>
                  <div class="install-files">
                    <a v-if="windowsExe" class="file-action" :href="windowsExe.url" :download="windowsExe.name" :title="`Download ${windowsExe.name} · ${formatBytes(windowsExe.size)}`" :aria-label="`Download ${windowsExe.name}`">
                      <SiteIcon name="mingcute-windows-line" :size="12" />
                      .exe
                      <SiteIcon name="mingcute-download-line" :size="12" />
                    </a>
                    <a v-if="windowsMsi" class="file-action" :href="windowsMsi.url" :download="windowsMsi.name" :title="`Download ${windowsMsi.name} · ${formatBytes(windowsMsi.size)}`" :aria-label="`Download ${windowsMsi.name}`">
                      <SiteIcon name="mingcute-package-line" :size="12" />
                      .msi
                      <SiteIcon name="mingcute-download-line" :size="12" />
                    </a>
                  </div>
                </header>
                <ol class="install-steps">
                  <li><SiteIcon name="mingcute-cursor-line" :size="14" /> Run the installer</li>
                  <li><SiteIcon name="mingcute-edit-line" :size="14" /> Open kahku and write</li>
                </ol>
              </article>
            </div>
            <p class="install-note">Commands assume the downloaded file is in your current folder.</p>
          </div>
        </section>

        <section class="block download-section" id="source" aria-labelledby="source-title">
          <div class="block-label">
            <h2 id="source-title">GitHub steps</h2>
          </div>
          <div class="block-body download-body">
            <p class="block-lead">
              Build kahku from the public repository.
            </p>
            <div class="source-grid">
              <div class="source-requirements">
                <header class="card-head">
                  <span class="card-mark" aria-hidden="true"><SiteIcon name="mingcute-check-circle-line" :size="17" /></span>
                  <h3>Requirements</h3>
                </header>
                <ul class="req-list">
                  <li>
                    <span class="req-icon" aria-hidden="true"><SiteIcon name="simple-icons-nodedotjs" :size="14" /></span>
                    <span class="req-text">Node.js 20+ <span class="req-dim">npm</span></span>
                  </li>
                  <li>
                    <span class="req-icon" aria-hidden="true"><SiteIcon name="simple-icons-rust" :size="14" /></span>
                    <span class="req-text">Rust 1.88+ <a href="https://rustup.rs" target="_blank" rel="noreferrer">rustup</a></span>
                  </li>
                  <li>
                    <span class="req-icon" aria-hidden="true"><SiteIcon name="simple-icons-astral" :size="14" /></span>
                    <span class="req-text"><a href="https://docs.astral.sh/uv/" target="_blank" rel="noreferrer">uv</a> <span class="req-dim">Python sidecar</span></span>
                  </li>
                  <li>
                    <span class="req-icon" aria-hidden="true"><SiteIcon name="simple-icons-linux" :size="14" /></span>
                    <span class="req-text req-libs"><code>libwebkit2gtk-4.1-dev</code> <code>libayatana-appindicator3-dev</code> <code>librsvg2-dev</code></span>
                  </li>
                </ul>
                <p class="source-note">
                  <span class="note-item"><SiteIcon name="mingcute-terminal-line" :size="13" /> Installers: <code>npm run tauri:build</code></span>
                  <span class="note-item"><SiteIcon name="mingcute-play-circle-line" :size="13" /> Preview: <code>cd gui &amp;&amp; npm run dev</code></span>
                </p>
              </div>
              <div class="source-commands">
                <header class="card-head">
                  <span class="card-mark" aria-hidden="true"><SiteIcon name="simple-icons-git" :size="16" /></span>
                  <h3>Build from source</h3>
                </header>
                <ol class="source-flow" aria-label="Build stages">
                  <li><SiteIcon name="simple-icons-git" :size="13" /> clone</li>
                  <li class="source-flow-arrow" aria-hidden="true"><SiteIcon name="mingcute-arrow-right-line" :size="12" /></li>
                  <li><SiteIcon name="simple-icons-astral" :size="13" /> uv sync</li>
                  <li class="source-flow-arrow" aria-hidden="true"><SiteIcon name="mingcute-arrow-right-line" :size="12" /></li>
                  <li><SiteIcon name="simple-icons-nodedotjs" :size="13" /> npm install</li>
                  <li class="source-flow-arrow" aria-hidden="true"><SiteIcon name="mingcute-arrow-right-line" :size="12" /></li>
                  <li><SiteIcon name="simple-icons-tauri" :size="13" /> tauri:dev</li>
                </ol>
                <CommandBox label="Terminal" :lines="sourceCommands" aria-label="Build kahku from source commands" />
                <p class="source-note"><span class="note-item"><SiteIcon name="mingcute-play-circle-line" :size="13" /> Compiles Rust, starts Vite, opens kahku.</span></p>
              </div>
            </div>
            <div class="source-actions">
              <a class="btn btn-light" :href="repositoryUrl" target="_blank" rel="noreferrer">
                <SiteIcon name="simple-icons-github" :size="15" /> Open GitHub
              </a>
              <a class="btn btn-outline" href="https://github.com/mars-shal/Quill#getting-started" target="_blank" rel="noreferrer">
                <SiteIcon name="mingcute-book-line" :size="15" /> Read the README
              </a>
            </div>
          </div>
        </section>
      </main>
      <SiteFooter page="download" />
      <Analytics />
    </div>
  </div>
</template>

<script setup>
import { computed, onBeforeUnmount, onMounted, ref } from 'vue'
import { Analytics } from '@vercel/analytics/vue'
import SiteHeader from './SiteHeader.vue'
import SiteFooter from './SiteFooter.vue'
import SiteIcon from './SiteIcon.vue'
import CommandBox from './CommandBox.vue'
import {
  fetchLatestReleases,
  releasesUrl,
  repositoryUrl,
  snapshotReleases,
  snapshotSavedOn,
} from '../lib/releases.js'

const releases = ref({
  linux: snapshotReleases.linux,
  windows: snapshotReleases.windows,
})
const releaseStatus = ref('snapshot')
let controller = null
let disposed = false

const sourceCommands = [
  'git clone https://github.com/mars-shal/Quill.git',
  'cd Quill',
  'uv sync',
  'cd gui',
  'npm install',
  'npm run tauri:dev',
]

const releaseList = computed(() => [releases.value.linux, releases.value.windows].filter(Boolean))
const linuxVersion = computed(() => releases.value.linux?.version || snapshotReleases.linux.version)
const windowsVersion = computed(() => releases.value.windows?.version || snapshotReleases.windows.version)

const releaseStatusText = computed(() => {
  if (releaseStatus.value === 'live') return 'Updated from the latest public GitHub Releases.'
  if (releaseStatus.value === 'fallback') {
    return `Could not reach GitHub just now, so these are the latest release links saved on ${snapshotSavedOn}.`
  }
  return 'Checking GitHub Releases for the newest builds…'
})

const formatIcons = {
  AppImage: 'simple-icons-appimage',
  '.deb': 'simple-icons-debian',
  '.rpm': 'simple-icons-fedora',
  '.exe': 'mingcute-windows-line',
  '.msi': 'mingcute-package-line',
}

function releaseTitle(release) {
  return (release?.releaseName || '').replace(/^(?:Quill|kahku)\s+/i, '')
}

function platformIcon(release) {
  return release?.platform === 'linux' ? 'mingcute-linux-line' : 'mingcute-windows-line'
}

function formatIcon(asset) {
  return formatIcons[asset?.format] || 'mingcute-package-line'
}

function findAsset(release, format) {
  return release?.assets.find((asset) => asset.format === format) || null
}

const appImage = computed(() => findAsset(releases.value.linux, 'AppImage'))
const debAsset = computed(() => findAsset(releases.value.linux, '.deb'))
const rpmAsset = computed(() => findAsset(releases.value.linux, '.rpm'))
const windowsExe = computed(() => findAsset(releases.value.windows, '.exe'))
const windowsMsi = computed(() => findAsset(releases.value.windows, '.msi'))

const appImageCommands = computed(() => (
  appImage.value ? [`chmod +x ${appImage.value.name}`, `./${appImage.value.name}`] : []
))
const debCommands = computed(() => (debAsset.value ? [`sudo apt install ./${debAsset.value.name}`] : []))
const rpmCommands = computed(() => (rpmAsset.value ? [`sudo dnf install ./${rpmAsset.value.name}`] : []))

function formatDate(iso) {
  const date = new Date(iso)
  if (Number.isNaN(date.getTime())) return ''
  return new Intl.DateTimeFormat('en-US', {
    month: 'short',
    day: 'numeric',
    year: 'numeric',
    timeZone: 'UTC',
  }).format(date)
}

function formatBytes(bytes) {
  if (!Number.isFinite(bytes)) return ''
  if (bytes >= 1_000_000_000) return `${(bytes / 1_000_000_000).toFixed(1)} GB`
  return `${Math.round(bytes / 1_000_000)} MB`
}

onMounted(() => {
  controller = new AbortController()
  const timer = window.setTimeout(() => controller.abort(), 8000)
  fetchLatestReleases({ signal: controller.signal })
    .then((latest) => {
      if (disposed) return
      releases.value = {
        linux: latest.linux || releases.value.linux,
        windows: latest.windows || releases.value.windows,
      }
      releaseStatus.value = 'live'
    })
    .catch(() => {
      if (!disposed) releaseStatus.value = 'fallback'
    })
    .finally(() => window.clearTimeout(timer))
})

onBeforeUnmount(() => {
  disposed = true
  controller?.abort()
})
</script>
