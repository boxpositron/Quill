// Release metadata for the download page. The snapshot is the newest public
// Linux and Windows GitHub Releases at build time; DownloadPage.vue refreshes
// it live from the GitHub API and falls back to these links if the request
// fails. Display names drop the repository's original "Quill " / "kahku " prefix while
// asset names, tags, and URLs stay exactly as GitHub publishes them.

export const repositoryUrl = 'https://github.com/mars-shal/Quill'
export const releasesUrl = `${repositoryUrl}/releases`
export const releasesApi = 'https://api.github.com/repos/mars-shal/Quill/releases?per_page=30'
export const snapshotSavedOn = 'December 18, 2026'

export const snapshotReleases = {
  linux: {
    platform: 'linux',
    platformLabel: 'Linux',
    releaseName: 'Linux Build #107',
    tag: 'linux-build-107',
    version: '0.107.0',
    publishedAt: '2026-12-17T14:43:58Z',
    htmlUrl: `${releasesUrl}/tag/linux-build-107`,
    notes: '',
    assets: [
      {
        name: 'Quill_0.107.0_amd64.AppImage',
        size: 452717048,
        url: `${releasesUrl}/download/linux-build-107/Quill_0.107.0_amd64.AppImage`,
        format: 'AppImage',
        hint: 'Portable single file',
      },
      {
        name: 'Quill_0.107.0_amd64.deb',
        size: 375230810,
        url: `${releasesUrl}/download/linux-build-107/Quill_0.107.0_amd64.deb`,
        format: '.deb',
        hint: 'Debian, Ubuntu',
      },
      {
        name: 'Quill-0.107.0-1.x86_64.rpm',
        size: 375232825,
        url: `${releasesUrl}/download/linux-build-107/Quill-0.107.0-1.x86_64.rpm`,
        format: '.rpm',
        hint: 'Fedora, RHEL',
      },
    ],
  },
  windows: {
    platform: 'windows',
    platformLabel: 'Windows',
    releaseName: 'Windows Build #106',
    tag: 'windows-build-106',
    version: '0.106.0',
    publishedAt: '2026-12-17T13:29:56Z',
    htmlUrl: `${releasesUrl}/tag/windows-build-106`,
    notes: '',
    assets: [
      {
        name: 'Quill_0.106.0_x64-setup.exe',
        size: 326844276,
        url: `${releasesUrl}/download/windows-build-106/Quill_0.106.0_x64-setup.exe`,
        format: '.exe',
        hint: 'Windows installer',
      },
      {
        name: 'Quill_0.106.0_x64_en-US.msi',
        size: 328294400,
        url: `${releasesUrl}/download/windows-build-106/Quill_0.106.0_x64_en-US.msi`,
        format: '.msi',
        hint: 'Windows installer package',
      },
    ],
  },
}

const assetRules = [
  { test: /\.AppImage$/i, format: 'AppImage', hint: 'Portable single file', platform: 'linux', rank: 0 },
  { test: /\.deb$/i, format: '.deb', hint: 'Debian, Ubuntu', platform: 'linux', rank: 1 },
  { test: /\.rpm$/i, format: '.rpm', hint: 'Fedora, RHEL', platform: 'linux', rank: 2 },
  { test: /-setup\.exe$/i, format: '.exe', hint: 'Windows installer', platform: 'windows', rank: 3 },
  { test: /\.msi$/i, format: '.msi', hint: 'Windows installer package', platform: 'windows', rank: 4 },
]

export function normalizeRelease(raw) {
  if (!raw || raw.draft || raw.prerelease || !Array.isArray(raw.assets)) return null

  const assets = []
  const platforms = new Set()
  for (const asset of raw.assets) {
    const rule = assetRules.find((candidate) => candidate.test.test(asset.name))
    if (!rule) continue
    platforms.add(rule.platform)
    assets.push({
      name: asset.name,
      size: asset.size,
      url: asset.browser_download_url,
      format: rule.format,
      hint: rule.hint,
      rank: rule.rank,
    })
  }

  if (!assets.length || platforms.size !== 1) return null
  const platform = [...platforms][0]
  const version = assets
    .map((asset) => asset.name.match(/^(?:Quill|kahku)[-_](\d+\.\d+\.\d+)/i)?.[1])
    .find(Boolean) || ''

  return {
    platform,
    platformLabel: platform === 'linux' ? 'Linux' : 'Windows',
    releaseName: (raw.name || raw.tag_name || '').replace(/^(?:Quill|kahku)\s+/i, ''),
    tag: raw.tag_name,
    version,
    publishedAt: raw.published_at,
    htmlUrl: raw.html_url,
    notes: (raw.body || '').trim(),
    assets: assets
      .sort((a, b) => a.rank - b.rank)
      .map(({ rank, ...asset }) => asset),
  }
}

export function pickLatestReleases(rawReleases) {
  const normalized = (Array.isArray(rawReleases) ? rawReleases : [])
    .map(normalizeRelease)
    .filter(Boolean)
    .sort((a, b) => new Date(b.publishedAt) - new Date(a.publishedAt))

  return {
    linux: normalized.find((release) => release.platform === 'linux') || null,
    windows: normalized.find((release) => release.platform === 'windows') || null,
  }
}

export async function fetchLatestReleases({ signal } = {}) {
  const response = await fetch(releasesApi, {
    headers: { Accept: 'application/vnd.github+json' },
    signal,
  })
  if (!response.ok) throw new Error(`GitHub Releases responded ${response.status}`)
  const latest = pickLatestReleases(await response.json())
  if (!latest.linux && !latest.windows) throw new Error('No release assets found')
  return latest
}
