// Writes native/src/doc/block_key_cases.json: Backspace at the start of the
// paragraph after a block node, and Delete at the end of the paragraph before one,
// pressed once and twice, through TipTap's own keymap (keyboardShortcut) on a live
// editor with the web's baseExtensions: what the web selects and deletes.
//   node native/qa/block-key-cases.mjs
import { writeFileSync } from 'node:fs'
import { JSDOM } from '../../gui/node_modules/jsdom/lib/api.js'

const dom = new JSDOM('<!doctype html><html><body></body></html>', { pretendToBeVisual: true })
for (const key of ['window', 'document', 'Node', 'HTMLElement', 'DOMParser', 'getComputedStyle', 'Element', 'MutationObserver', 'requestAnimationFrame', 'cancelAnimationFrame', 'KeyboardEvent']) {
  globalThis[key] = key === 'window' ? dom.window : dom.window[key]
}
globalThis.localStorage = { getItem: () => null, setItem() {}, removeItem() {} }
const { Editor } = await import('../../gui/node_modules/@tiptap/core/dist/index.js')
const { baseExtensions } = await import('../../gui/src/editor/useCollaborativeDocument.js')

const p = (text) => (text ? { type: 'paragraph', content: [{ type: 'text', text }] } : { type: 'paragraph' })
const cell = (kind) => ({ type: kind, attrs: { colspan: 1, rowspan: 1, colwidth: null }, content: [p('x')] })
const blocks = {
  image: { type: 'image', attrs: { src: 'data:image/png;base64,iVBORw0KGgo=', alt: 'a' } },
  horizontalRule: { type: 'horizontalRule' },
  blockMath: { type: 'blockMath', attrs: { latex: 'x^2' } },
  table: { type: 'table', content: [{ type: 'tableRow', content: [cell('tableHeader')] }, { type: 'tableRow', content: [cell('tableCell')] }] },
}

const cases = []
for (const [kind, block] of Object.entries(blocks)) {
  const body = { type: 'doc', content: [p('Before'), block, p('After')] }
  for (const key of ['Backspace', 'Delete']) {
    const editor = new Editor({ extensions: baseExtensions(null), content: body })
    // Backspace: start of "After"; Delete: end of "Before".
    const afterStart = editor.state.doc.content.size - 'After'.length - 1
    editor.commands.setTextSelection(key === 'Backspace' ? afterStart : 7)
    const presses = []
    for (let n = 0; n < 2; n += 1) {
      editor.commands.keyboardShortcut(key)
      const sel = editor.state.selection
      presses.push({ doc: editor.getJSON(), selection: { type: sel.constructor.name, from: sel.from, to: sel.to, node: sel.node?.type.name ?? null } })
    }
    cases.push({ name: `${key}_${kind}`, kind, key, body, presses })
    editor.destroy()
  }
}
writeFileSync(new URL('../src/doc/block_key_cases.json', import.meta.url), JSON.stringify(cases, null, 1) + '\n')
console.log(cases.length + ' cases')
