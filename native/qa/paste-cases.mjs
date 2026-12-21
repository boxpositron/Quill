// Writes native/src/doc/paste_cases.json: HTML pasted into a live TipTap editor
// with the web's baseExtensions (prosemirror-view's pasteHTML, the path a real
// paste takes), at a caret, so native's paste is checked against what the web
// puts in the document.
//   node native/qa/paste-cases.mjs
import { writeFileSync } from 'node:fs'
import { JSDOM } from '../../gui/node_modules/jsdom/lib/api.js'

const dom = new JSDOM('<!doctype html><html><body></body></html>', { pretendToBeVisual: true })
for (const key of ['window', 'document', 'Node', 'HTMLElement', 'DOMParser', 'getComputedStyle', 'Element', 'MutationObserver', 'requestAnimationFrame', 'cancelAnimationFrame', 'KeyboardEvent', 'ClipboardEvent', 'DataTransfer', 'navigator']) {
  try { globalThis[key] = key === 'window' ? dom.window : dom.window[key] } catch {}
}
globalThis.localStorage = { getItem: () => null, setItem() {}, removeItem() {} }
const { Editor } = await import('../../gui/node_modules/@tiptap/core/dist/index.js')
const { baseExtensions } = await import('../../gui/src/editor/useCollaborativeDocument.js')

const p = (text) => (text ? { type: 'paragraph', content: [{ type: 'text', text }] } : { type: 'paragraph' })
const doc = (...content) => ({ type: 'doc', content })
const table = '<table><tbody><tr><th><p>Site</p></th><th><p>Lux</p></th></tr><tr><td><p>North</p></td><td><p>41</p></td></tr></tbody></table>'

const cases = []
function run(name, body, at, html) {
  const editor = new Editor({ element: document.createElement('div'), extensions: baseExtensions(null), content: body })
  editor.commands.setTextSelection(at)
  editor.view.pasteHTML(html, new dom.window.Event('paste'))
  cases.push({ name, body, at, html, after: editor.getJSON() })
  editor.destroy()
}

run('table_in_empty_paragraph', doc(p('Intro'), p(), p('Outro')), 8, table)
run('table_at_end_of_paragraph', doc(p('Intro'), p('Outro')), 6, table)
run('table_mid_paragraph', doc(p('Introduction')), 6, table)
run('text_then_table', doc(p('Intro'), p()), 8, '<p>Before the table</p>' + table + '<p>After it</p>')
run('linked_image', doc(p('Intro'), p()), 8, '<img src="https://example.org/figure.png" alt="Figure">')
run('data_image', doc(p('Intro'), p()), 8, '<img src="data:image/png;base64,iVBORw0KGgo=" alt="Figure">')
run('rule', doc(p('Intro'), p()), 8, '<hr>')
const bold = (t) => '<p><b>' + t + '</b> and plain</p>'
run('mixed_mid', doc(p('Introduction')), 6, bold('Before') + table + '<p>After it</p>')
run('mixed_end_of_line', doc(p('Intro'), p('Outro')), 6, bold('Before') + table + '<p>After it</p>')
run('table_then_text_mid', doc(p('Introduction')), 6, table + '<p>After it</p>')
run('text_then_table_mid', doc(p('Introduction')), 6, bold('Before') + table)
run('mixed_start_of_line', doc(p('Intro'), p('Outro')), 8, bold('Before') + table + '<p>After it</p>')
run('bold_text', doc(p('Introduction')), 6, '<b>bold</b> words')
const broken = { type: 'paragraph', content: [{ type: 'text', text: 'One' }, { type: 'hardBreak' }, { type: 'text', text: 'Two' }] }
run('hard_break_mixed_after', doc(broken), 6, bold('Before') + table + '<p>After it</p>')
run('hard_break_mixed_before', doc(broken), 3, bold('Before') + table + '<p>After it</p>')

// Rich HTML of the kind other apps put on the clipboard, pasted mid-line.
run('word_paragraphs', doc(p('Introduction')), 6, "<p class=MsoNormal><b><span style='font-size:14.0pt'>Bold big</span></b> text<o:p></o:p></p><p class=MsoNormal><i>Second</i> line</p>")
run('heading_and_list', doc(p('Introduction')), 6, '<h2>Head</h2><ul><li><p>one</p></li><li><p>two</p></li></ul>')
run('inline_marks', doc(p('Introduction')), 6, '<mark>marked</mark> <span style="color: #aa3300">red</span> <u>under</u> <s>gone</s> <code>x</code>')
run('link', doc(p('Introduction')), 6, '<a href="https://example.org/a">a link</a> after')
run('styled_cells', doc(p('Intro'), p()), 8, '<table><tbody><tr><td style="background:#eee"><b>A</b></td><td>B</td></tr></tbody></table>')
run('google_docs', doc(p('Introduction')), 6, '<meta charset="utf-8"><b style="font-weight:normal;" id="docs-internal-guid-1"><p dir="ltr"><span style="font-weight:700">Bold</span><span> normal</span></p><p dir="ltr"><span style="font-style:italic">Second</span></p></b>')
run('quote_paste', doc(p('Introduction')), 6, '<blockquote><p>quoted</p></blockquote>')
run('code_paste', doc(p('Introduction')), 6, '<pre><code>let x = 1;</code></pre>')

run('heading_only', doc(p('Introduction')), 6, '<h2>Head</h2>')
run('list_first', doc(p('Introduction')), 6, '<ul><li><p>one</p></li><li><p>two</p></li></ul><p>after</p>')
run('quote_last', doc(p('Introduction')), 6, '<p>before</p><blockquote><p>quoted</p></blockquote>')
run('list_only', doc(p('Introduction')), 6, '<ol><li><p>one</p></li><li><p>two</p></li></ol>')

writeFileSync(new URL('../src/doc/paste_cases.json', import.meta.url), JSON.stringify(cases, null, 1) + '\n')
console.log(cases.length + ' cases')
