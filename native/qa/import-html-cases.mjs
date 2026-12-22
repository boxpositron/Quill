// Writes native/src/import_html_cases.json: synthetic files run through the web
// app's own fileToDocument with a real DOMParser (jsdom, the web app's own dev
// dependency), so the native port is checked against the browser path rather
// than importFile.js's regex fallback.
//   node native/qa/import-html-cases.mjs
import { writeFileSync } from 'node:fs'
import { createRequire } from 'node:module'

const require = createRequire(new URL('../../gui/package.json', import.meta.url))
const { JSDOM } = require('jsdom')
globalThis.DOMParser = new JSDOM('').window.DOMParser

const { fileToDocument } = await import('../../gui/src/library/importFile.js')

const files = [
  { name: 'page.html', format: 'html', content: '<html><head><title>T</title><style>p{color:red}</style><meta charset="utf-8"></head><body><h1>Field notes</h1><p onclick="steal()">Tide <b>bold</b> and <a href="javascript:alert(1)">bad link</a> and <a href="https://example.org/a?b=1&amp;c=2">good</a>.</p><script>alert(1)</script><iframe src="x"></iframe></body></html>' },
  { name: 'word.html', format: 'html', content: '<p><w:p><w:r>Leaked</w:r> Word text</w:p></p><p>Literal &lt;w:t&gt;tag&lt;/w:t&gt; in text</p><p>*- generated bullet</p>' },
  { name: 'math.html', format: 'html', content: '<p>Energy $E = mc^2$ costs $100 and $20.</p><pre><code>keep $x^2$ here</code></pre><p>Inline \\(a+b\\) too.</p><span data-type="inline-math" data-latex="y">$z^2$</span>' },
  { name: 'empty.html', format: 'html', content: '<p></p><p>   </p><p><img src="https://example.org/i.png" alt="pic"></p><p>assistant: New conversation started</p><p>Kept&nbsp;text &amp; more</p>' },
  { name: 'sections.html', format: 'html', content: '<h2>1. Scope</h2><p>First scope.</p><h2>2. Plan</h2><p>The plan.</p><h2>1. Scope</h2><p>Duplicate scope.</p><p>Second duplicate paragraph.</p><h3>2.1 Detail</h3><p>Unique detail.</p><h2>Introduction</h2><p>Repeated plain heading is fine.</p><h2>Introduction</h2>' },
  { name: 'table.html', format: 'html', content: '<table><thead><tr><th>Site</th><th>Lux</th></tr></thead><tbody><tr><td>North</td><td>41,200</td></tr></tbody></table><ul><li>one</li><li><p>two</p></li></ul><blockquote><p>quoted</p></blockquote>' },
  { name: 'notes.md', format: 'markdown', content: '# Title\n\nA paragraph with $x^2$ and **bold**.\n\n\n\n- one\n- two' },
  { name: 'scan.txt', format: 'text', content: 'A PDF line that wraps\nacross two lines.\n\n\nNext paragraph with $y_1$.' },
]

const cases = files.map((file) => ({ file, output: fileToDocument(file) }))
writeFileSync(new URL('../src/import_html_cases.json', import.meta.url), JSON.stringify(cases, null, 1) + '\n')
console.log(`wrote ${cases.length} cases`)
