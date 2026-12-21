// Writes native/src/katex_cases.json: how the web's KaTeX (gui/node_modules/katex, the
// version Quill ships, with its own CSS and fonts) lays out a set of formulas in a real
// browser, as widths, heights and depths in KaTeX ems. `math::tests` holds RaTeX to them.
//   bun native/qa/katex-cases.mjs            write the cases
//   bun native/qa/katex-cases.mjs <svg-dir>  also compare ink with RaTeX's SVGs in <svg-dir>
//                                             (written by RATEX_SVG_DIR=<svg-dir> cargo test math::)
// Needs a Chromium: Bun.WebView looks on the PATH and in Playwright's cache, or set
// QUILL_QA_CHROME (and QUILL_QA_NO_SANDBOX=1 where Chromium's sandbox cannot start).
import { readFileSync, writeFileSync, existsSync } from 'node:fs'
import { join } from 'node:path'

const root = new URL('../..', import.meta.url).pathname
const katexDir = join(root, 'gui/node_modules/katex/dist')
// Font size of the box KaTeX sits in: KaTeX's em is 1.21 of it.
const SIZE = 100
const EM = SIZE * 1.21

export const FORMULAS = [
  ['L(\\theta) = \\frac{L_0 \\cos^2\\theta}{\\sqrt{1 + k^2}} + \\int_0^t \\lambda(s)\\,ds', true],
  ['L \\propto \\cos\\theta', false],
  ['x^2', false],
  ['a_i^{n+1}', false],
  ['\\frac{a}{b}', true],
  ['\\frac{a}{b}', false],
  ['\\sqrt[3]{x+y}', true],
  ['\\sum_{i=1}^{n} i^2 = \\frac{n(n+1)(2n+1)}{6}', true],
  ['\\int_{-\\infty}^{\\infty} e^{-x^2}\\,dx = \\sqrt{\\pi}', true],
  ['\\lim_{x \\to 0} \\frac{\\sin x}{x} = 1', true],
  ['\\begin{pmatrix} a & b \\\\ c & d \\end{pmatrix}', true],
  ['\\left( \\frac{1}{2} \\right)^{2}', true],
  ['\\hat{x} + \\bar{y} + \\vec{v} + \\tilde{n}', false],
  ['\\alpha\\beta\\gamma\\Delta\\Omega', false],
  ['\\binom{n}{k}', true],
  ['\\text{rate} = \\frac{\\Delta y}{\\Delta x}', true],
  ['\\begin{aligned} a &= b + c \\\\ d &= e \\end{aligned}', true],
  ['f(x) = \\begin{cases} 1 & x > 0 \\\\ 0 & \\text{otherwise} \\end{cases}', true],
]

const page = `<!doctype html><html><head><meta charset="utf-8">
<link rel="stylesheet" href="/katex/katex.min.css"><script src="/katex/katex.min.js"></script>
<style>body{margin:0;background:#fff;color:#000} .box{position:absolute;left:40px;top:40px;font-size:${SIZE}px;line-height:1}
.box .katex-display{margin:0} .mark{display:inline-block;width:0;height:0;vertical-align:baseline}
img{position:absolute}</style></head><body></body></html>`

const server = Bun.serve({
  port: 0,
  hostname: '127.0.0.1',
  fetch(req) {
    const path = new URL(req.url).pathname
    if (path === '/') return new Response(page, { headers: { 'content-type': 'text/html' } })
    if (path.startsWith('/katex/')) return new Response(Bun.file(join(katexDir, path.slice(7))))
    if (path.startsWith('/svg/')) return new Response(Bun.file(join(process.argv[2], path.slice(5))), { headers: { 'content-type': 'image/svg+xml' } })
    return new Response('not here', { status: 404 })
  },
})

// QUILL_QA_CHROME names a Chromium binary when none is on the PATH; QUILL_QA_NO_SANDBOX
// starts it without its sandbox, which container hosts without user namespaces need.
const chrome = process.env.QUILL_QA_CHROME
  ? { type: 'chrome', path: process.env.QUILL_QA_CHROME, argv: process.env.QUILL_QA_NO_SANDBOX ? ['--no-sandbox'] : [], stderr: 'inherit' }
  : 'chrome'
await using view = new Bun.WebView({ width: 2400, height: 900, backend: chrome })
await view.navigate(`http://127.0.0.1:${server.port}/`)
await view.evaluate('document.fonts.ready.then(() => true)')

// The formula's box in KaTeX ems: the union of its bases' left and right edges, and the
// tallest and deepest of their struts, measured against a zero-height mark on the baseline.
const measure = (latex, display) => `(async () => {
  document.body.innerHTML = '<div class="box"><span id="f"></span><span class="mark" id="m"></span></div>'
  katex.render(${JSON.stringify(latex)}, document.getElementById('f'), { displayMode: ${display}, throwOnError: true })
  await document.fonts.ready
  const bases = [...document.querySelectorAll('#f .katex-base')]
  const rects = bases.map((b) => b.getBoundingClientRect())
  const em = parseFloat(getComputedStyle(document.querySelector('#f .katex')).fontSize)
  const struts = bases.map((b) => b.querySelector('.katex-strut')).filter(Boolean).map((s) => ({ h: parseFloat(s.style.height), v: parseFloat(s.style.verticalAlign || '0') }))
  const left = Math.min(...rects.map((r) => r.left)), right = Math.max(...rects.map((r) => r.right))
  const height = Math.max(...struts.map((s) => s.h + s.v)), depth = Math.max(...struts.map((s) => -s.v), 0)
  const baseline = rects.length ? Math.max(...bases.map((b) => { const r = b.querySelector('.katex-strut').getBoundingClientRect(); return r.bottom })) : 0
  return { em, width: (right - left) / em, height, depth, left, baseline: baseline - depth * em }
})()`

const cases = []
for (const [latex, display] of FORMULAS) {
  const m = await view.evaluate(measure(latex, display))
  cases.push({ latex, display, width: +m.width.toFixed(4), height: +m.height.toFixed(4), depth: +m.depth.toFixed(4) })
}
const out = new URL('../src/katex_cases.json', import.meta.url)
const version = JSON.parse(readFileSync(join(root, 'gui/node_modules/katex/package.json'), 'utf8')).version
writeFileSync(out, JSON.stringify({ katex: version, cases }, null, 1) + '\n')
console.log(`${cases.length} formulas from KaTeX ${version}`)

// Ink: KaTeX drawn by the browser beside RaTeX's SVG drawn by the same browser, both at
// the same em and on the same baseline, compared pixel by pixel. "Agreement" is the share
// of either's ink that lies within one pixel of the other's.
const svgDir = process.argv[2]
if (svgDir) {
  const report = []
  for (const [i, [latex, display]] of FORMULAS.entries()) {
    const file = `${i}.svg`
    if (!existsSync(join(svgDir, file))) continue
    const m = await view.evaluate(measure(latex, display))
    const shot = async () => Buffer.from(await view.screenshot({ encoding: 'base64' }), 'base64')
    const katexPng = await shot()
    const meta = JSON.parse(readFileSync(join(svgDir, `${i}.json`), 'utf8'))
    await view.evaluate(`(async () => {
      document.body.innerHTML = ''
      const img = new Image(); img.src = '/svg/${file}?' + Math.random()
      await img.decode()
      img.style.left = '${m.left}px'; img.style.top = '${m.baseline - (meta.height - meta.depth)}px'
      img.style.width = '${meta.width}px'; img.style.height = '${meta.height}px'
      document.body.appendChild(img)
      return true
    })()`)
    const ratexPng = await shot()
    report.push({ i, latex, display, katexPng, ratexPng })
  }
  // Scored in the page: both screenshots drawn to canvases, ink where a pixel is darker
  // than mid-grey, each one's ink counted as matched where the other has ink within one
  // pixel; "in place" as laid out, "shifted" at the best offset after aligning the ink's
  // bounding boxes, which separates a glyph that differs from one that only sits elsewhere.
  for (const r of report) {
    const score = await view.evaluate(`(async () => {
      const load = async (b64) => { const img = new Image(); img.src = 'data:image/png;base64,' + b64; await img.decode(); const c = document.createElement('canvas'); c.width = img.width; c.height = img.height; const g = c.getContext('2d'); g.drawImage(img, 0, 0); const d = g.getImageData(0, 0, c.width, c.height).data; const w = c.width, h = c.height, m = new Uint8Array(w * h); let box = [w, h, 0, 0]; for (let i = 0; i < w * h; i++) if (d[i * 4] + d[i * 4 + 1] + d[i * 4 + 2] < 384) { m[i] = 1; const x = i % w, y = (i / w) | 0; box = [Math.min(box[0], x), Math.min(box[1], y), Math.max(box[2], x), Math.max(box[3], y)] } return { w, h, m, box } }
      const k = await load('${r.katexPng.toString('base64')}'), q = await load('${r.ratexPng.toString('base64')}')
      const near = (a, x, y) => { for (let dy = -1; dy <= 1; dy++) for (let dx = -1; dx <= 1; dx++) { const X = x + dx, Y = y + dy; if (X >= 0 && Y >= 0 && X < a.w && Y < a.h && a.m[Y * a.w + X]) return true } return false }
      const score = (sx, sy) => { let kn = 0, kc = 0, qn = 0, qc = 0
        const x0 = Math.max(0, Math.min(k.box[0], q.box[0]) - 60), x1 = Math.min(k.w - 1, Math.max(k.box[2], q.box[2]) + 60), y0 = Math.max(0, Math.min(k.box[1], q.box[1]) - 60), y1 = Math.min(k.h - 1, Math.max(k.box[3], q.box[3]) + 60)
        for (let y = y0; y <= y1; y++) for (let x = x0; x <= x1; x++) { if (k.m[y * k.w + x]) { kn++; if (near(q, x + sx, y + sy)) kc++ } if (q.m[y * q.w + x]) { qn++; if (near(k, x - sx, y - sy)) qc++ } }
        return Math.min(kc / kn, qc / qn) }
      const bx = q.box[0] - k.box[0], by = q.box[1] - k.box[1]; let best = 0, at = [0, 0]
      for (let dy = -2; dy <= 2; dy++) for (let dx = -2; dx <= 2; dx++) { const v = score(bx + dx, by + dy); if (v > best) { best = v; at = [bx + dx, by + dy] } }
      return { inPlace: +(score(0, 0) * 100).toFixed(1), shifted: +(best * 100).toFixed(1), shift: at }
    })()`)
    Object.assign(r, score)
    console.log(`${r.i} ${r.latex.slice(0, 40).padEnd(40)} in place ${r.inPlace}%  shifted ${r.shifted}% by ${r.shift}`)
  }
  writeFileSync(join(svgDir, 'ink.json'), JSON.stringify(report.map(({ i, latex, display, inPlace, shifted, shift }) => ({ i, latex, display, inPlace, shifted, shift })), null, 1))
  for (const r of report) {
    writeFileSync(join(svgDir, `${r.i}-katex.png`), r.katexPng)
    writeFileSync(join(svgDir, `${r.i}-ratex.png`), r.ratexPng)
  }
  console.log(`${report.length} ink pairs written to ${svgDir}`)
}
server.stop(true)
