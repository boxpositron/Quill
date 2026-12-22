// Writes native/src/contrast_cases.json: the web's own theme resolution and contrast
// check (gui/src/library/themes.js and contrast.js) run on palettes a reader could
// make in the theme editor, so native's port (src/contrast.rs) is held to them.
//   node native/qa/contrast-cases.mjs
import { writeFileSync } from 'node:fs'
import { resolveTheme, missingTokens } from '../../gui/src/library/themes.js'
import { checkTokens, describeFailure, parseColor } from '../../gui/src/library/contrast.js'
import { extremeBackdrops, dimBackdrops, backgroundOverlays } from '../../gui/src/library/image-metrics.js'
import { resolveTextureWash, panelAlpha, clampPercent } from '../../gui/src/library/backgrounds.js'

const night = {
  '--main': '#1a1a1a', '--sidebar': '#0f0f0f', '--chat': '#181818', '--text-1': '#f9f9f9',
  '--text-2': '#d1d5db', '--text-3': '#9ca3af', '--accent': '#f9f9f9', '--highlight-bg': '#e5e7eb',
}
const drafts = {
  night,
  faint_text_too_dark: { ...night, '--text-3': '#444444' },
  accent_too_dark: { ...night, '--accent': '#333366' },
  light_page: { ...night, '--main': '#f0f0f0' },
  dark_highlight: { ...night, '--highlight-bg': '#222222' },
  grey_sidebar: { ...night, '--sidebar': '#555555' },
  warm: { ...night, '--main': '#282018', '--sidebar': '#1d1812', '--chat': '#241c15', '--text-1': '#f4e9d8', '--text-2': '#e0d0b8', '--text-3': '#bfa98a', '--accent': '#f0b060', '--highlight-bg': '#f0b060' },
}
const themes = Object.fromEntries(Object.entries(drafts).map(([name, tokens]) => {
  const resolved = resolveTheme('__draft__', [{ theme_id: '__draft__', name, mode: 'dark', tokens }]).tokens
  const failures = checkTokens(resolved).map((f) => ({ label: f.label, ratio: f.ratio === null ? null : Number(f.ratio.toFixed(6)), text: describeFailure(f) }))
  return [name, { knobs: tokens, failures, missing: missingTokens(resolved) }]
}))
const colours = ['#abc', '#abcd', '#a1b2c3', '#a1b2c3d4', 'rgb(1, 2, 3)', 'rgba(10, 20, 30, 0.5)', 'rgb(1 2 3 / 50%)', 'rgb(50%, 0%, 100%)', 'hsl(210, 50%, 40%)', 'hsla(0, 100%, 50%, 0.3)', 'color-mix(in srgb, #fff 50%, #000)', 'red', '#12', '']
const parsed = Object.fromEntries(colours.map((c) => [c, parseColor(c)]))
// image-metrics.js: the two ends of an image a reader picked, and the gate over it.
const ramp = (n, f) => Array.from({ length: n }, (_, i) => f(i)).flat()
const pixels = {
  grey_ramp: ramp(100, (i) => [Math.round(i * 2.55), Math.round(i * 2.55), Math.round(i * 2.55), 255]),
  two_tone: ramp(40, (i) => (i % 4 === 0 ? [242, 212, 155, 255] : [43, 88, 118, 255])),
  half_transparent: ramp(30, (i) => (i < 20 ? [255, 255, 255, 40] : [90, 30, 200, 255])),
  flat: ramp(9, () => [200, 120, 40, 255]),
  empty: ramp(4, () => [10, 10, 10, 0]),
}
const sampled = Object.fromEntries(Object.entries(pixels).map(([name, p]) => [name, { pixels: p, backdrops: extremeBackdrops(p) }]))
const image = 'data:image/png;base64,iVBORw0KGgo='
const scenes = {
  wallpaper_82_dim_20: { settings: { wallpaper: image, surfaceAlpha: 82, scrim: 20 }, wall: ['#f2d49b', '#2b5876'] },
  bright_wallpaper_at_floor: { settings: { wallpaper: image, surfaceAlpha: 40, scrim: 0 }, wall: ['#ffffff', '#d0d0d0'] },
  bright_wallpaper_dimmed: { settings: { wallpaper: image, surfaceAlpha: 60, scrim: 70 }, wall: ['#ffffff', '#d0d0d0'] },
  opaque_panels: { settings: { wallpaper: image, surfaceAlpha: 100, scrim: 0 }, wall: ['#ffffff'] },
  picked_texture_strong: { settings: { editorTextureData: image, textureWash: 0.4 }, texture: ['#ffffff', '#202020'] },
  picked_texture_default: { settings: { editorTextureData: image }, texture: ['#ffffff', '#202020'] },
  bundled_wins_over_picked: { settings: { editorTexture: 'grain', editorTextureData: image, textureWash: 0.4 }, texture: ['#ffffff'] },
  texture_and_wallpaper: { settings: { editorTextureData: image, textureWash: 0.3, wallpaper: image, surfaceAlpha: 70, scrim: 10 }, texture: ['#ffffff', '#000000'], wall: ['#fafafa', '#101010'] },
}
const overlays = Object.fromEntries(Object.entries(scenes).flatMap(([scene, s]) => ['night', 'warm'].map((name) => {
  const resolved = resolveTheme('__draft__', [{ theme_id: '__draft__', name, mode: 'dark', tokens: drafts[name] }]).tokens
  const layers = backgroundOverlays(s.settings, {
    wallpaperBackdrops: s.wall || null, textureBackdrops: s.texture || null,
    alpha: panelAlpha(s.settings.surfaceAlpha) / 100, wash: resolveTextureWash('dark', s.settings.textureWash),
    scrim: clampPercent(s.settings.scrim, 0) / 100,
  })
  const failures = checkTokens(resolved, undefined, layers).map((f) => ({ label: f.label, ratio: f.ratio === null ? null : Number(f.ratio.toFixed(6)), text: describeFailure(f), painted: f.painted || null }))
  return [scene + '/' + name, { theme: name, settings: s.settings, wall: s.wall || null, texture: s.texture || null, failures }]
})))
const dimmed = { half: dimBackdrops(['#ffffff', '#2b5876'], 0.5), none: dimBackdrops(['#ffffff'], 0) }
writeFileSync(new URL('../src/contrast_cases.json', import.meta.url), JSON.stringify({ themes, parsed, sampled, overlays, dimmed }, null, 1) + '\n')
console.log(Object.keys(themes).length + ' themes, ' + colours.length + ' colours, ' + Object.keys(sampled).length + ' images, ' + Object.keys(overlays).length + ' backgrounds')
