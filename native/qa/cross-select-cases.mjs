// Writes native/src/doc/cross_select_cases.json: a text selection that starts in one
// block and ends in another with read-only or table blocks between, on a live TipTap
// editor with the web's baseExtensions. For each: what Backspace leaves (and where the
// caret lands), what typing a character over it leaves, and what copying it puts on
// the clipboard (the slice as ProseMirror JSON and the text the web's serializer
// writes). Select all is the same with TipTap's selectAll.
//   node native/qa/cross-select-cases.mjs
import { writeFileSync } from 'node:fs'
import { JSDOM } from '../../gui/node_modules/jsdom/lib/api.js'

const dom = new JSDOM('<!doctype html><html><body></body></html>', { pretendToBeVisual: true })
for (const key of ['window', 'document', 'Node', 'HTMLElement', 'DOMParser', 'getComputedStyle', 'Element', 'MutationObserver', 'requestAnimationFrame', 'cancelAnimationFrame', 'KeyboardEvent', 'XMLSerializer']) {
  globalThis[key] = key === 'window' ? dom.window : dom.window[key]
}
globalThis.localStorage = { getItem: () => null, setItem() {}, removeItem() {} }
const { Editor } = await import('../../gui/node_modules/@tiptap/core/dist/index.js')
const { baseExtensions } = await import('../../gui/src/editor/useCollaborativeDocument.js')

const t = (text, marks) => (marks ? { type: 'text', text, marks } : { type: 'text', text })
const p = (...content) => (content.length ? { type: 'paragraph', content: content.map((c) => (typeof c === 'string' ? t(c) : c)) } : { type: 'paragraph' })
const h = (level, text) => ({ type: 'heading', attrs: { level }, content: [t(text)] })
const cell = (kind, text) => ({ type: kind, attrs: { colspan: 1, rowspan: 1, colwidth: null }, content: [p(text)] })
const table = { type: 'table', content: [{ type: 'tableRow', content: [cell('tableHeader', 'Site'), cell('tableHeader', 'Lux')] }, { type: 'tableRow', content: [cell('tableCell', 'North'), cell('tableCell', '41')] }] }
const image = { type: 'image', attrs: { src: 'data:image/png;base64,iVBORw0KGgo=', alt: 'a' } }
const rule = { type: 'horizontalRule' }
const math = { type: 'blockMath', attrs: { latex: 'x^2' } }
const list = { type: 'bulletList', content: [{ type: 'listItem', content: [p('item one')] }] }
const list2 = { type: 'bulletList', content: [{ type: 'listItem', content: [p('item one')] }, { type: 'listItem', content: [p('item two')] }] }
const ordered2 = { type: 'orderedList', attrs: { start: 1 }, content: [{ type: 'listItem', content: [p('first')] }, { type: 'listItem', content: [p('second')] }] }
const quote = { type: 'blockquote', content: [p('quoted one'), p('quoted two')] }
const tquote = { type: 'blockquote', content: [p('quoted one'), table, p('quoted two')] }
// An end inside a quote's own child: `path` is the quote's index and the child's.
const inside = (quoteIndex, child, offset) => ({ path: [quoteIndex, child], offset })

// The document position `offset` characters into the textblock at top-level `index`,
// `depth` levels down its first children (1 for a paragraph, 3 for a list item's).
function posIn(doc, index, offset, depth = 1) {
  if (typeof index === 'object') {
    let pos = 0
    for (let k = 0; k < index.path[0]; k += 1) pos += doc.child(k).nodeSize
    const quoteNode = doc.child(index.path[0])
    pos += 1
    for (let k = 0; k < index.path[1]; k += 1) pos += quoteNode.child(k).nodeSize
    return pos + 1 + index.offset
  }
  let pos = 0
  for (let k = 0; k < index; k += 1) pos += doc.child(k).nodeSize
  return pos + depth + offset
}

const cases = [
  { name: 'across_a_table', body: [p('Before text'), table, p('After text')], from: [0, 3], to: [2, 5] },
  { name: 'across_a_picture', body: [p('Before text'), image, p('After text')], from: [0, 3], to: [2, 5] },
  { name: 'across_a_rule', body: [p('Before text'), rule, p('After text')], from: [0, 3], to: [2, 5] },
  { name: 'across_a_formula', body: [p('Before text'), math, p('After text')], from: [0, 3], to: [2, 5] },
  { name: 'from_a_heading', body: [h(2, 'Title here'), rule, p('After text')], from: [0, 5], to: [2, 5] },
  { name: 'into_a_heading', body: [p('Before text'), rule, h(2, 'Title here')], from: [0, 6], to: [2, 5] },
  { name: 'several_blocks', body: [p('One'), rule, p('Two'), table, p('Three')], from: [0, 1], to: [4, 3] },
  { name: 'from_the_start', body: [p('Before text'), table, p('After text')], from: [0, 0], to: [2, 5] },
  { name: 'to_the_end', body: [p('Before text'), table, p('After text')], from: [0, 3], to: [2, 10] },
  { name: 'marks_kept', body: [p('Before ', t('bold', [{ type: 'bold' }])), rule, p(t('it', [{ type: 'italic' }]), 'alic end')], from: [0, 9], to: [2, 1] },
  { name: 'from_a_list_item', body: [list, rule, p('After text')], from: [0, 4, 3], to: [2, 5] },
  { name: 'into_a_list_item', body: [p('Before text'), rule, list], from: [0, 3], to: [2, 4, 3] },
  { name: 'inline_atoms', body: [p('A ', { type: 'mention', attrs: { id: 'readings', label: 'Readings' } }, ' b', { type: 'hardBreak' }, 'c ', { type: 'inlineMath', attrs: { latex: 'x+1' } }, ' d'), rule, p('End')], from: [0, 0], to: [2, 3] },
  { name: 'into_a_quote', body: [p('Before text'), rule, quote], from: [0, 3], to: [2, 3, 2] },
  { name: 'into_the_second_item', body: [p('Before text'), rule, list2], from: [0, 3], to: [2, 4, 3] },
  { name: 'into_an_ordered_list', body: [p('Before text'), table, ordered2], from: [0, 3], to: [2, 2, 3] },
  { name: 'list_to_list', body: [list2, rule, ordered2], from: [0, 4, 3], to: [2, 3, 3] },
  { name: 'list_to_quote', body: [list2, rule, quote], from: [0, 4, 3], to: [2, 3, 2] },
  { name: 'quote_to_list', body: [quote, rule, list2], from: [0, 3, 2], to: [2, 4, 3] },
  { name: 'into_a_quote_past_its_table', body: [p('Before text'), tquote], from: [0, 3], to: [inside(1, 2, 3)] },
  { name: 'out_of_a_quote_past_its_table', body: [tquote, p('After text')], from: [inside(0, 0, 3)], to: [1, 5] },
  { name: 'within_a_quote_across_its_table', body: [tquote], from: [inside(0, 0, 3)], to: [inside(0, 2, 3)] },
  { name: 'select_all', body: [p('Before text'), table, p('After text')], all: true },
]

const out = []
for (const c of cases) {
  const body = { type: 'doc', content: c.body }
  const select = (editor) => {
    if (c.all) return editor.commands.selectAll()
    const doc = editor.state.doc
    editor.commands.setTextSelection({ from: posIn(doc, c.from[0], c.from[1], c.from[2]), to: posIn(doc, c.to[0], c.to[1], c.to[2]) })
  }
  const editor = new Editor({ extensions: baseExtensions(null), content: body })
  select(editor)
  // What the web holds once the reader has selected: TipTap's trailing-node plugin adds
  // an empty paragraph after a final heading on the first transaction, a selection's too.
  const loaded = editor.getJSON()
  const slice = editor.state.selection.content()
  const { text } = editor.view.serializeForClipboard(slice)
  editor.commands.keyboardShortcut('Backspace')
  const deleted = editor.getJSON()
  const caret = editor.state.selection
  // The caret as the native run sees it: the top-level node and characters into it.
  const $c = caret.$from
  const caretAt = { node: $c.index(0), offset: $c.parentOffset, path: Array.from({ length: $c.depth }, (_, d) => $c.index(d)) }
  editor.destroy()

  const typing = new Editor({ extensions: baseExtensions(null), content: body })
  select(typing)
  typing.view.dispatch(typing.state.tr.insertText('X'))
  const typed = typing.getJSON()
  typing.destroy()

  // Suggesting: the web's handleTextInput marks what is typed; the selection itself is
  // deleted as in Editing.
  const suggesting = new Editor({ extensions: baseExtensions(null), content: body })
  suggesting.storage.suggestionMode.enabled = true
  select(suggesting)
  const { from, to } = suggesting.state.selection
  suggesting.view.someProp('handleTextInput', (f) => f(suggesting.view, from, to, 'X'))
  const suggested = suggesting.getJSON()
  suggesting.destroy()
  out.push({ name: c.name, body: loaded, from: c.from ?? null, to: c.to ?? null, all: !!c.all, copied: { slice: slice.content.toJSON(), text }, deleted, caret: caretAt, typed, suggested })
}
writeFileSync(new URL('../src/doc/cross_select_cases.json', import.meta.url), JSON.stringify(out, null, 1) + '\n')
console.log(out.length + ' cases')
