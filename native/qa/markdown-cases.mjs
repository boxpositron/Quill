// Writes native/src/doc/markdown_cases.json: what the web's `tiptap.getMarkdown()`
// (@tiptap/markdown with the web's baseExtensions) writes for documents covering every
// node and mark Quill has. The web exports Markdown and sends the assistant its draft
// this way, so `doc::markdown` is held to it byte for byte.
//   node native/qa/markdown-cases.mjs
import { writeFileSync } from 'node:fs'
import { JSDOM } from '../../gui/node_modules/jsdom/lib/api.js'

const dom = new JSDOM('<!doctype html><html><body></body></html>', { pretendToBeVisual: true })
for (const key of ['window', 'document', 'Node', 'HTMLElement', 'DOMParser', 'getComputedStyle', 'Element', 'MutationObserver', 'requestAnimationFrame', 'cancelAnimationFrame', 'KeyboardEvent', 'XMLSerializer']) {
  globalThis[key] = key === 'window' ? dom.window : dom.window[key]
}
globalThis.localStorage = { getItem: () => null, setItem() {}, removeItem() {} }
const { Editor } = await import('../../gui/node_modules/@tiptap/core/dist/index.js')
const { baseExtensions } = await import('../../gui/src/editor/useCollaborativeDocument.js')

const t = (text, ...marks) => (marks.length ? { type: 'text', text, marks: marks.map((m) => (typeof m === 'string' ? { type: m } : m)) } : { type: 'text', text })
const p = (...content) => (content.length ? { type: 'paragraph', content: content.map((c) => (typeof c === 'string' ? t(c) : c)) } : { type: 'paragraph' })
const h = (level, ...content) => ({ type: 'heading', attrs: { level }, content: content.map((c) => (typeof c === 'string' ? t(c) : c)) })
const li = (...content) => ({ type: 'listItem', content })
const link = (href) => ({ type: 'link', attrs: { href } })
const cell = (kind, ...content) => ({ type: kind, attrs: { colspan: 1, rowspan: 1, colwidth: null }, content })

const cases = {
  headings: [h(1, 'Title'), h(2, 'Section'), h(3, 'Sub'), p('Body text.')],
  marks: [p('plain ', t('bold', 'bold'), ' ', t('italic', 'italic'), ' ', t('both', 'bold', 'italic'), ' ', t('code', 'code'), ' ', t('gone', 'strike'), ' ', t('under', 'underline'))],
  adjacent_marks: [p(t('bold', 'bold'), t('italic', 'italic'), t('end', 'bold'))],
  marks_with_spaces: [p('a', t(' spaced ', 'bold'), 'b')],
  links: [p('see ', t('the survey', link('https://example.org/s')), ' and ', t('bold link', 'bold', link('https://example.org/b')), '.')],
  escapes: [p('a*b_c `d` [e] #f <g> \\h 1. i | j ~ k')],
  line_start_escapes: [p('# not a heading'), p('- not a list'), p('1. not ordered'), p('> not a quote')],
  hard_break: [p('first', { type: 'hardBreak' }, 'second')],
  bullets: [{ type: 'bulletList', content: [li(p('one')), li(p('two'), { type: 'bulletList', content: [li(p('nested'))] }), li(p('three'))] }],
  ordered: [{ type: 'orderedList', attrs: { start: 1 }, content: [li(p('first')), li(p('second'))] }],
  ordered_start: [{ type: 'orderedList', attrs: { start: 3 }, content: [li(p('third')), li(p('fourth'))] }],
  list_two_paragraphs: [{ type: 'bulletList', content: [li(p('para one'), p('para two'))] }],
  quote: [{ type: 'blockquote', content: [p('quoted one'), p('quoted two')] }],
  quote_with_list: [{ type: 'blockquote', content: [p('intro'), { type: 'bulletList', content: [li(p('item'))] }] }],
  code: [{ type: 'codeBlock', attrs: { language: 'rust' }, content: [t('fn main() {\n    println!("hi");\n}')] }],
  code_plain: [{ type: 'codeBlock', attrs: { language: null }, content: [t('plain code')] }],
  rule: [p('above'), { type: 'horizontalRule' }, p('below')],
  image: [p('before'), { type: 'image', attrs: { src: 'https://example.org/a.png', alt: 'An image', title: 'Its title' } }, p('after')],
  table: [{ type: 'table', content: [
    { type: 'tableRow', content: [cell('tableHeader', p('Site')), cell('tableHeader', p('Lux'))] },
    { type: 'tableRow', content: [cell('tableCell', p('North ', t('spit', 'bold'))), cell('tableCell', p('41|200'))] },
  ] }],
  math: [p('Inline ', { type: 'inlineMath', attrs: { latex: 'L \\propto \\cos\\theta' } }, ' math.'), { type: 'blockMath', attrs: { latex: '\\frac{a}{b}' } }],
  mention: [p('Compare ', { type: 'mention', attrs: { id: 'readings', label: 'Readings', kind: 'section' } }, '.')],
  highlight_and_style: [p(t('marked', { type: 'highlight', attrs: { color: '#fde68a' } }), ' ', t('red', { type: 'textStyle', attrs: { color: '#aa3300' } }))],
  empty_paragraphs: [p('one'), p(), p('two')],
  entities: [p('fish & chips! <b>bold</b> 2 > 1 a&b')],
  table_between: [p('before'), { type: 'table', content: [
    { type: 'tableRow', content: [cell('tableHeader', p('A')), cell('tableHeader', p('Longer head'))] },
    { type: 'tableRow', content: [cell('tableCell', p()), cell('tableCell', p('x'))] },
  ] }, p('after')],
  ordered_nested: [{ type: 'orderedList', attrs: { start: 9 }, content: [li(p('nine'), { type: 'bulletList', content: [li(p('inner'))] }), li(p('ten'))] }],
  item_p_list_p: [{ type: 'bulletList', content: [li(p('top'), { type: 'bulletList', content: [li(p('inner'))] }, p('after inner'))] }],
  code_and_bold: [p(t('both', 'bold', 'code'), ' ', t('ital code', 'italic', 'code'))],
  link_title: [p(t('titled', { type: 'link', attrs: { href: 'https://example.org/t', title: 'A title' } }))],
  quote_in_list: [{ type: 'bulletList', content: [li(p('item'), { type: 'blockquote', content: [p('quoted')] })] }],
  heading_marks: [h(2, 'A ', t('bold', 'bold'), ' heading')],
  code_in_list: [{ type: 'bulletList', content: [li(p('item'), { type: 'codeBlock', attrs: { language: 'js' }, content: [t('x = 1')] })] }],
  only_spaces_marked: [p('a', t(' ', 'bold'), 'b')],
  bold_across_break: [p(t('one', 'bold'), { type: 'hardBreak', marks: [{ type: 'bold' }] }, t('two', 'bold'))],
  marked_atoms: [p(t('see ', 'bold'), { type: 'mention', attrs: { id: 'r', label: 'R', kind: 'section' } }, t(' now', 'bold'))],
  delimiter_text: [p('a++b ==c== $5 and 3+4=7')],
  overlap_marks: [p(t('ab', 'bold'), t('cd', 'bold', 'italic'), t('ef', 'italic'))],
  overlap_reverse: [p(t('ab', 'italic'), t('cd', 'bold', 'italic'), t('ef', 'bold'))],
  overlap_strike: [p(t('ab', 'bold'), t('cd', 'bold', 'strike'), t('ef', 'strike'))],
  aligned: [{ type: 'paragraph', attrs: { textAlign: 'center' }, content: [t('centred')] }],
}

const out = []
for (const [name, content] of Object.entries(cases)) {
  const editor = new Editor({ extensions: baseExtensions(null), content: { type: 'doc', content } })
  out.push({ name, body: editor.getJSON(), markdown: editor.getMarkdown() })
  editor.destroy()
}
writeFileSync(new URL('../src/doc/markdown_cases.json', import.meta.url), JSON.stringify(out, null, 1) + '\n')
console.log(out.length + ' cases')
