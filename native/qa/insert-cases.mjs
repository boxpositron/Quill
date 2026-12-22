// Writes native/src/doc/insert_cases.json: the web's Insert menu commands
// (setImage, setHorizontalRule, insertInlineMath) run by TipTap on a live editor
// with the web's baseExtensions, at each kind of caret position, so native's
// Insert actions are checked against where the web puts each node.
//   node native/qa/insert-cases.mjs
import { writeFileSync } from 'node:fs'
import { JSDOM } from '../../gui/node_modules/jsdom/lib/api.js'

const dom = new JSDOM('<!doctype html><html><body></body></html>', { pretendToBeVisual: true })
for (const key of ['window', 'document', 'Node', 'HTMLElement', 'DOMParser', 'getComputedStyle', 'Element', 'MutationObserver', 'requestAnimationFrame', 'cancelAnimationFrame']) {
  globalThis[key] = key === 'window' ? dom.window : dom.window[key]
}
globalThis.localStorage = { getItem: () => null, setItem() {}, removeItem() {} }
const { Editor } = await import('../../gui/node_modules/@tiptap/core/dist/index.js')
const { baseExtensions } = await import('../../gui/src/editor/useCollaborativeDocument.js')

const p = (text) => (text ? { type: 'paragraph', content: [{ type: 'text', text }] } : { type: 'paragraph' })
const doc = (...content) => ({ type: 'doc', content })
const image = { src: 'data:image/png;base64,iVBORw0KGgo=', alt: 'figure.png' }

const places = {
  empty_paragraph: [doc(p('Intro'), p(), p('Outro')), 8, 8],
  end_of_paragraph: [doc(p('Intro'), p('Outro')), 6, 6],
  start_of_paragraph: [doc(p('Intro'), p('Outro')), 8, 8],
  mid_paragraph: [doc(p('Introduction')), 6, 6],
  end_of_last_paragraph: [doc(p('Intro')), 6, 6],
  selection: [doc(p('Introduction')), 3, 6],
}
const commands = {
  setImage: image,
  setHorizontalRule: undefined,
  insertInlineMath: { latex: 'E = mc^2' },
}

const cases = []
for (const [command, args] of Object.entries(commands)) {
  for (const [place, [body, from, to]] of Object.entries(places)) {
    const editor = new Editor({ extensions: baseExtensions(null), content: body })
    editor.commands.setTextSelection({ from, to })
    const ok = editor.commands[command](args)
    const sel = editor.state.selection
    cases.push({ name: `${command}_${place}`, command, args: args ?? null, body, from, to, ok, after: editor.getJSON(), caret: { from: sel.from, to: sel.to } })
    editor.destroy()
  }
}
writeFileSync(new URL('../src/doc/insert_cases.json', import.meta.url), JSON.stringify(cases, null, 1) + '\n')
console.log(cases.length + ' cases')
