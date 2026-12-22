// Prints how the web editor's own TipTap schema parses HTML, as ProseMirror
// JSON, so the native HTML seeder can be compared with it exactly.
//   bun native/qa/tiptap-parse.mjs '<h2>x</h2><p><br></p>'
import { JSDOM } from '../../gui/node_modules/jsdom/lib/api.js'

const dom = new JSDOM('<!doctype html><html><body></body></html>')
for (const key of ['window', 'document', 'Node', 'HTMLElement', 'DOMParser', 'navigator', 'getComputedStyle']) {
  globalThis[key] = key === 'window' ? dom.window : dom.window[key]
}
const { generateJSON } = await import('../../gui/node_modules/@tiptap/core/dist/index.js')
const { default: StarterKit } = await import('../../gui/node_modules/@tiptap/starter-kit/dist/index.js')

const extensions = [StarterKit.configure({ undoRedo: false, heading: { levels: [1, 2, 3] } })]
for (const html of process.argv.slice(2)) {
  console.log(JSON.stringify(generateJSON(html, extensions)))
}
