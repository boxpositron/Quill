// Writes native/src/doc/mirror_cases.json: synthetic bodies rendered by TipTap's
// own generateHTML with the web editor's baseExtensions, the HTML the web keeps
// as a document's `content`, so the native mirror is checked against it exactly.
//   node native/qa/mirror-cases.mjs
import { readFileSync, writeFileSync } from 'node:fs'
import { JSDOM } from '../../gui/node_modules/jsdom/lib/api.js'

const dom = new JSDOM('<!doctype html><html><body></body></html>')
for (const key of ['window', 'document', 'Node', 'HTMLElement', 'DOMParser', 'getComputedStyle', 'Element', 'MutationObserver']) {
  globalThis[key] = key === 'window' ? dom.window : dom.window[key]
}
globalThis.localStorage = { getItem: () => null, setItem() {}, removeItem() {} }
const { generateHTML } = await import('../../gui/node_modules/@tiptap/core/dist/index.js')
const { baseExtensions } = await import('../../gui/src/editor/useCollaborativeDocument.js')

const t = (text, marks) => (marks ? { type: 'text', text, marks } : { type: 'text', text })
const p = (...content) => ({ type: 'paragraph', content })
const doc = (...content) => ({ type: 'doc', content })
const cell = (kind, attrs, ...content) => ({ type: kind, attrs, content: content.length ? content : [p(t('x'))] })

const bodies = {
  fixture: JSON.parse(readFileSync(new URL('../src/doc/fixtures/web-body.json', import.meta.url), 'utf8')),
  empty: doc(),
  empty_paragraph: doc({ type: 'paragraph' }),
  escaping: doc(p(t('a < b & c > d "quoted" \'single\' \u00a0nbsp'))),
  alignment: doc(
    { type: 'paragraph', attrs: { textAlign: 'left' }, content: [t('left')] },
    { type: 'paragraph', attrs: { textAlign: 'justify', lineHeight: '1.5' }, content: [t('justified')] },
    { type: 'heading', attrs: { level: 3, textAlign: 'right' }, content: [t('right')] },
    { type: 'heading', attrs: { level: 2 }, content: [t('plain heading')] },
  ),
  marks: doc(p(
    t('all', [{ type: 'bold' }, { type: 'italic' }, { type: 'underline' }, { type: 'strike' }]),
    t(' code', [{ type: 'code' }]),
    t(' hl', [{ type: 'highlight' }]),
    t(' styled', [{ type: 'textStyle', attrs: { fontFamily: 'Gelasio', fontSize: '14pt', letterSpacing: '0.02em' } }]),
    t(' sized', [{ type: 'textStyle', attrs: { fontSize: '18pt' } }]),
    t(' sug', [{ type: 'suggestion' }]),
    t(' linked', [{ type: 'link', attrs: { href: 'https://example.org/a?b=1&c=2', target: '_blank', rel: 'noopener noreferrer nofollow', class: null, title: 'T' } }, { type: 'bold' }]),
  )),
  adjacent_marks: doc(p(t('one', [{ type: 'bold' }]), t('two', [{ type: 'bold' }, { type: 'italic' }]), t('three', [{ type: 'italic' }]))),
  breaks: doc(p(t('line'), { type: 'hardBreak' }, t('next', [{ type: 'bold' }]), { type: 'hardBreak' })),
  lists: doc(
    { type: 'orderedList', attrs: { start: 1, type: null }, content: [{ type: 'listItem', content: [p(t('one'))] }] },
    { type: 'orderedList', attrs: { start: 4, type: 'a' }, content: [{ type: 'listItem', content: [p(t('four'))] }] },
    { type: 'bulletList', content: [{ type: 'listItem', content: [p(t('a')), { type: 'bulletList', content: [{ type: 'listItem', content: [p(t('b'))] }] }] }] },
  ),
  code: doc({ type: 'codeBlock', attrs: { language: null }, content: [t('plain <code> & more')] }, { type: 'codeBlock', attrs: { language: 'python' } }),
  quote: doc({ type: 'blockquote', content: [p(t('q1')), p(t('q2'))] }),
  table: doc({ type: 'table', content: [
    { type: 'tableRow', content: [cell('tableHeader', { colspan: 1, rowspan: 1, colwidth: [120] }), cell('tableHeader', { colspan: 2, rowspan: 1, colwidth: null })] },
    { type: 'tableRow', content: [cell('tableCell', { colspan: 1, rowspan: 2, colwidth: null, align: 'center' }), cell('tableCell', { colspan: 1, rowspan: 1, colwidth: [80] }), cell('tableCell', { colspan: 1, rowspan: 1, colwidth: null })] },
  ] }),
  images: doc({ type: 'image', attrs: { src: 'data:image/png;base64,AAAA', alt: 'A "figure"', title: 'Fig', width: 320, height: null } }, { type: 'image', attrs: { src: 'https://example.org/x.png' } }),
  math: doc({ type: 'blockMath', attrs: { latex: '\\int_0^1 x\\,dx' } }, p(t('see '), { type: 'inlineMath', attrs: { latex: 'a<b' } })),
  mentions: doc(p({ type: 'mention', attrs: { id: 'doc-2', label: 'Field Notes', kind: 'file' } }, t(' and '), { type: 'mention', attrs: { id: 's1', label: 'Intro', kind: 'section' } })),
  comment: doc(p(t('noted', [{ type: 'comment', attrs: { id: 'c1' } }, { type: 'bold' }]))),
  rule: doc({ type: 'horizontalRule' }, p(t('after'))),
}

const extensions = baseExtensions(null)
const cases = Object.fromEntries(Object.entries(bodies).map(([name, body]) => [name, { body, html: generateHTML(body, extensions) }]))
writeFileSync(new URL('../src/doc/mirror_cases.json', import.meta.url), JSON.stringify(cases, null, 1) + '\n')
for (const [name, c] of Object.entries(cases)) console.log(name.padEnd(16), c.html.slice(0, 400))
