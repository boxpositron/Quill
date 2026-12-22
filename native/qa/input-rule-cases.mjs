// Writes native/src/doc/input_rule_cases.json: what typing a Markdown-style shortcut
// into an empty paragraph makes on the web, one character at a time through TipTap's
// own text input handling (its input rules) with the web's baseExtensions, each
// character falling back to plain insertion where no rule takes it, as a keystroke does.
//   node native/qa/input-rule-cases.mjs
import { writeFileSync } from 'node:fs'
import { JSDOM } from '../../gui/node_modules/jsdom/lib/api.js'

const dom = new JSDOM('<!doctype html><html><body></body></html>', { pretendToBeVisual: true })
for (const key of ['window', 'document', 'Node', 'HTMLElement', 'DOMParser', 'getComputedStyle', 'Element', 'MutationObserver', 'requestAnimationFrame', 'cancelAnimationFrame', 'KeyboardEvent']) {
  globalThis[key] = key === 'window' ? dom.window : dom.window[key]
}
globalThis.localStorage = { getItem: () => null, setItem() {}, removeItem() {} }
const { Editor } = await import('../../gui/node_modules/@tiptap/core/dist/index.js')
const { baseExtensions } = await import('../../gui/src/editor/useCollaborativeDocument.js')

const typed = ['# Title', '## Section', '### Part', '- item', '* item', '1. first', '> quoted', '``` code', '---', 'a **bold** b', 'a *it* b', 'a ~~gone~~ b', 'a `code` b', 'a ==mark== b', '[ ] task', '1) first', '3. third', 'a __bold__ b', 'a _it_ b', 'a == no== b', '```js x']

const cases = []
for (const text of typed) {
  const editor = new Editor({ extensions: baseExtensions(null), content: { type: 'doc', content: [{ type: 'paragraph' }] } })
  editor.commands.setTextSelection(1)
  const view = editor.view
  for (const ch of text) {
    const { from, to } = view.state.selection
    const handled = view.someProp('handleTextInput', (f) => f(view, from, to, ch))
    if (!handled) view.dispatch(view.state.tr.insertText(ch, from, to))
  }
  cases.push({ typed: text, after: editor.getJSON() })
  editor.destroy()
}
writeFileSync(new URL('../src/doc/input_rule_cases.json', import.meta.url), JSON.stringify(cases, null, 1) + '\n')
console.log(cases.length + ' cases')
