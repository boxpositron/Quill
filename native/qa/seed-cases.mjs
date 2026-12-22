// Writes native/src/doc/seed_cases.json: HTML parsed by TipTap's own generateJSON
// with the web editor's baseExtensions, what the web seeds into Yjs when it opens a
// legacy or imported body, so the native seeder (doc::html) is checked against it.
//   node native/qa/seed-cases.mjs
import { writeFileSync } from 'node:fs'
import { JSDOM } from '../../gui/node_modules/jsdom/lib/api.js'

const dom = new JSDOM('<!doctype html><html><body></body></html>')
for (const key of ['window', 'document', 'Node', 'HTMLElement', 'DOMParser', 'getComputedStyle', 'Element', 'MutationObserver']) {
  globalThis[key] = key === 'window' ? dom.window : dom.window[key]
}
globalThis.localStorage = { getItem: () => null, setItem() {}, removeItem() {} }
const { generateJSON } = await import('../../gui/node_modules/@tiptap/core/dist/index.js')
const { baseExtensions } = await import('../../gui/src/editor/useCollaborativeDocument.js')

const html = {
  template: '<h1>Thesis title</h1><p><em>Author · Institution</em></p><h2>Abstract</h2><p>One &amp; two</p><ul><li>Point</li><li><p>Para</p></li></ul><p>Line<br>break</p>',
  whitespace: '<p>  lead and   inner  </p><p>a <b> b</b> c</p><p>x<br> y </p>',
  table_plain: '<table><tr><td>a</td><td>b</td></tr></table>',
  table_headers: '<table><tr><th>Beach</th><th>Terns</th></tr><tr><td>North</td><td><p>41</p></td></tr></table>',
  table_sections: '<p>before</p><table><thead><tr><th>H</th></tr></thead><tbody><tr><td>x <b>bold</b></td></tr></tbody></table><p>after</p>',
  table_spans: '<table><tr><td colspan="2">wide</td></tr><tr><td rowspan="2">tall</td><td>b</td></tr><tr><td>c</td></tr></table>',
  table_empty_cells: '<table><tr><td></td><td><p></p></td></tr></table>',
  table_indented: '<table>\n <tbody>\n  <tr>\n   <td> a </td>\n  </tr>\n </tbody>\n</table>',
  table_paragraphs: '<table><tr><td><p>one</p><p>two</p></td></tr></table>',
  image_linked: '<p>Intro</p><img src="https://example.org/figure.png" alt="Figure">',
  image_attrs: '<img src="https://example.org/a.png" alt="A" title="T" width="320" height="200">',
  image_data_dropped: '<p>Intro</p><img src="data:image/png;base64,iVBORw0KGgo=" alt="Figure">',
  image_no_src: '<p>Intro</p><img alt="Nothing">',
  table_marks: '<table><tr><td>see <a href="https://example.org">link</a> and <em>this</em><br>next</td></tr></table>',
  // What Quill's own getHTML() writes, as an older build saved it.
  aligned: '<p style="text-align: center;">c</p><h2 style="text-align: right">r</h2><p style="text-align: justify; line-height: 1.5;">j</p>',
  line_height: '<p style="line-height: 1.5;">tall</p>',
  highlight: '<p>a <mark>marked</mark> b</p>',
  text_style: '<p><span style="font-family: Georgia; font-size: 14pt;">serif</span> <span style="letter-spacing: 0.1em">wide</span></p>',
  spans_plain: '<p><span>plain</span> <span class="x">cls</span></p>',
  inline_math: '<p>so <span data-latex="x^2" data-type="inline-math"></span> grows</p>',
  block_math: '<p>before</p><div data-latex="\\frac{a}{b}" data-type="block-math"></div><p>after</p>',
  mention: '<p>see <span class="writer-mention is-section" data-mention="section" data-id="section-1" data-label="Readings">@Readings</span>.</p>',
  ordered_start: '<ol start="3"><li><p>three</p></li></ol>',
  code_language: '<pre><code class="language-rust">fn x() {}</code></pre>',
  link_defaults: '<p><a href="https://example.org" target="_blank" rel="noopener noreferrer nofollow">l</a></p>',
  div_wrapper: '<div><p>in a div</p></div>',
}

const extensions = baseExtensions(null)
const cases = Object.fromEntries(Object.entries(html).map(([name, h]) => [name, { html: h, json: generateJSON(h, extensions) }]))
writeFileSync(new URL('../src/doc/seed_cases.json', import.meta.url), JSON.stringify(cases, null, 1) + '\n')
console.log(Object.keys(cases).length + ' cases')
