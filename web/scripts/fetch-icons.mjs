// Fetch SVG icons from the allsvgicons.com shadcn registry into src/icons/.
//
// Usage:
//   npm run icon:add -- mingcute:windows-line mingcute:linux-line
//
// The icon name is the `<set>:<name>` part of a registry URL such as
// https://i.allsvgicons.com/r/mingcute:windows-line.json — swap it for any
// icon listed on allsvgicons.com. The fetched SVG is vendored so builds never
// depend on the network.
import { mkdirSync, writeFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import { join } from 'node:path'

const registry = 'https://i.allsvgicons.com/r/'
const iconsDir = fileURLToPath(new URL('../src/icons/', import.meta.url))
const specs = process.argv.slice(2)

if (!specs.length) {
  console.error('Usage: npm run icon:add -- <set>:<icon-name> [more icons...]')
  console.error('Example: npm run icon:add -- mingcute:windows-line simple-icons:debian')
  process.exit(1)
}

const slug = (value) => value.toLowerCase().replace(/[^a-z0-9]+/g, '-').replace(/^-+|-+$/g, '')

mkdirSync(iconsDir, { recursive: true })
let failed = false

for (const spec of specs) {
  if (!/^[a-z0-9-]+:[a-z0-9-]+$/i.test(spec)) {
    console.error(`! ${spec}: expected the <set>:<name> format, e.g. mingcute:windows-line`)
    failed = true
    continue
  }

  try {
    const url = `${registry}${spec}.json`
    const response = await fetch(url, { headers: { Accept: 'application/json' } })
    if (!response.ok) throw new Error(`registry responded ${response.status}`)
    const entry = await response.json()
    const file = (entry.files || []).find((candidate) => typeof candidate.content === 'string' && candidate.content.includes('<svg'))
    if (!file) throw new Error('registry response has no SVG file content')

    const filename = `${slug(spec)}.svg`
    writeFileSync(join(iconsDir, filename), `${file.content.trim()}\n`)
    console.log(`saved src/icons/${filename}  (${entry.name || spec})`)
  } catch (error) {
    console.error(`! ${spec}: ${error.message}`)
    failed = true
  }
}

if (failed) process.exit(1)
