// Writes native/src/orb_cases.json: the thinking-orbs package's own geometry
// (resolvePreset and MODE_FRAMES, the 64px preset Quill's assistant draws) for
// every state at a few instants, so native's port (src/orb.rs) is held to it.
//   bun native/qa/orb-cases.mjs
import { writeFileSync } from 'node:fs'
import { resolvePreset, MODE_FRAMES, STATE_TO_MODE } from '../../gui/node_modules/thinking-orbs/dist/engine.es.js'

const TIMES = [0, 0.6, 3.7, 11.3, 40.2]
const dot = (d) => [d.x, d.y, d.z, d.r, d.white, d.a ?? 1]
const line = (l) => [l.x1, l.y1, l.x2, l.y2, l.white, l.a ?? 1, l.w]
const sums = (rows) => rows.reduce((acc, row) => acc.map((v, i) => v + row[i]), rows.length ? rows[0].map(() => 0) : [])
const states = Object.fromEntries(Object.keys(STATE_TO_MODE).map((state) => {
  const { mode, speed, opts } = resolvePreset(state, 64)
  const frames = TIMES.map((t) => {
    const f = MODE_FRAMES[mode](64, t, opts)
    const dots = f.dots.map(dot)
    const lines = f.lines.map(line)
    return { t, count: dots.length, lines: lines.length, first: dots.slice(0, 12), last: dots.slice(-4), sums: sums(dots), lineSums: sums(lines) }
  })
  return [state, { mode, speed, opts, frames }]
}))
writeFileSync(new URL('../src/orb_cases.json', import.meta.url), JSON.stringify(states) + '\n')
console.log(Object.keys(states).length + ' states, ' + TIMES.length + ' instants each')
