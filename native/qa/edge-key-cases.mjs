// Writes native/src/doc/edge_key_cases.json: Backspace, Delete, Enter, Tab and the
// Quote button at the edges of quotes, lists, code blocks and headings (a quote
// holding a table among them), through TipTap's own keymap and commands on a live
// editor with the web's baseExtensions: what the web does to the document and where
// its caret goes.
//   node native/qa/edge-key-cases.mjs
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
const h2 = (text) => ({ type: 'heading', attrs: { level: 2 }, content: [{ type: 'text', text }] })
const code = (text) => ({ type: 'codeBlock', attrs: { language: null }, content: text ? [{ type: 'text', text }] : undefined })
const cell = (kind, text) => ({ type: kind, attrs: { colspan: 1, rowspan: 1, colwidth: null }, content: [p(text)] })
const table = { type: 'table', content: [{ type: 'tableRow', content: [cell('tableHeader', 'Site'), cell('tableHeader', 'Lux')] }, { type: 'tableRow', content: [cell('tableCell', 'North'), cell('tableCell', '41')] }] }
const quote = (...content) => ({ type: 'blockquote', content })
const li = (...content) => ({ type: 'listItem', content })
const ul = (...items) => ({ type: 'bulletList', content: items })
const ol = (...items) => ({ type: 'orderedList', attrs: { start: 1, type: null }, content: items })
const doc = (...content) => ({ type: 'doc', content })

// The position `offset` characters into the textblock at `path` (child indices from the body).
function position(editor, path, offset) {
  let node = editor.state.doc
  let pos = 0
  for (const k of path) {
    for (let i = 0; i < k; i += 1) pos += node.child(i).nodeSize
    pos += 1
    node = node.child(k)
  }
  return pos + offset
}

const cases = []
function run(name, body, path, offset, action) {
  const editor = new Editor({ extensions: baseExtensions(null), content: body })
  editor.commands.setTextSelection(position(editor, path, offset))
  const before = editor.getJSON()
  if (action === 'toggleBlockquote') editor.commands.toggleBlockquote()
  else editor.commands.keyboardShortcut(action)
  const $c = editor.state.selection.$from
  const caret = { path: Array.from({ length: $c.depth }, (_, d) => $c.index(d)), offset: $c.parentOffset }
  cases.push({ name, body: before, at: { path, offset }, action, after: editor.getJSON(), caret })
  editor.destroy()
}

const two = doc(p('Intro'), quote(p('One'), p('Two')), p('Outro'))
run('quote_backspace_at_the_first_line', two, [1, 0], 0, 'Backspace')
run('quote_backspace_at_the_second_line', two, [1, 1], 0, 'Backspace')
run('quote_enter_on_an_empty_last_line', doc(p('Intro'), quote(p('One'), p()), p('Outro')), [1, 1], 0, 'Enter')
run('quote_enter_on_an_empty_middle_line', doc(p('Intro'), quote(p('One'), p(), p('Two')), p('Outro')), [1, 1], 0, 'Enter')
run('quote_enter_mid_line', two, [1, 0], 1, 'Enter')
run('quote_delete_at_the_end', two, [1, 1], 3, 'Delete')
run('quote_delete_before_it', two, [0], 5, 'Delete')
run('quote_toggled_off', two, [1, 1], 1, 'toggleBlockquote')

const items = doc(p('Intro'), ul(li(p('One')), li(p('Two'))), p('Outro'))
run('list_backspace_at_the_first_item', items, [1, 0, 0], 0, 'Backspace')
run('list_backspace_at_the_second_item', items, [1, 1, 0], 0, 'Backspace')
run('list_enter_on_an_empty_last_item', doc(p('Intro'), ul(li(p('One')), li(p())), p('Outro')), [1, 1, 0], 0, 'Enter')
run('list_enter_on_an_empty_middle_item', doc(p('Intro'), ul(li(p('One')), li(p()), li(p('Two'))), p('Outro')), [1, 1, 0], 0, 'Enter')
run('list_enter_on_an_empty_nested_item', doc(ul(li(p('One'), ul(li(p())))), p('Outro')), [0, 0, 1, 0, 0], 0, 'Enter')
run('list_enter_on_an_empty_nested_item_before_an_outer_item', doc(ul(li(p('One'), ul(li(p('A')), li(p()))), li(p('Two'))), p('Outro')), [0, 0, 1, 1, 0], 0, 'Enter')
run('list_enter_on_an_empty_nested_item_ending_the_body', doc(ul(li(p('One'), ul(li(p('A')), li(p()))))), [0, 0, 1, 1, 0], 0, 'Enter')
run('list_enter_on_an_empty_deeper_item', doc(ul(li(p('One'), ul(li(p('A'), ul(li(p()))))), li(p('Two')))), [0, 0, 1, 0, 1, 0, 0], 0, 'Enter')
run('list_enter_on_an_empty_nested_item_in_the_middle', doc(ul(li(p('One'), ul(li(p()), li(p('B'))))), p('Outro')), [0, 0, 1, 0, 0], 0, 'Enter')
run('list_enter_on_an_empty_nested_item_between_items', doc(ol(li(p('One'), ol(li(p('A')), li(p()), li(p('C'))))), p('Outro')), [0, 0, 1, 1, 0], 0, 'Enter')
run('list_enter_mid_item', items, [1, 0, 0], 1, 'Enter')
run('list_delete_at_the_end', items, [1, 1, 0], 3, 'Delete')
run('list_delete_before_it', items, [0], 5, 'Delete')
run('list_backspace_at_a_nested_item', doc(ul(li(p('One'), ul(li(p('Two'))))), p('Outro')), [0, 0, 1, 0, 0], 0, 'Backspace')
run('list_tab_on_the_second_item', items, [1, 1, 0], 1, 'Tab')
run('list_shift_tab_on_a_nested_item', doc(ul(li(p('One'), ul(li(p('Two'))))), p('Outro')), [0, 0, 1, 0, 0], 1, 'Shift-Tab')
run('list_shift_tab_at_the_top_level', items, [1, 1, 0], 1, 'Shift-Tab')
run('list_tab_on_the_first_item', items, [1, 0, 0], 1, 'Tab')
run('list_tab_carries_the_items_children', doc(ul(li(p('One')), li(p('Two'), ul(li(p('Deep')))))), [0, 1, 0], 1, 'Tab')
run('ordered_enter_on_an_empty_last_item', doc(ol(li(p('One')), li(p())), p('Outro')), [0, 1, 0], 0, 'Enter')

run('code_backspace_at_the_start', doc(p('Intro'), code('a\nb'), p('Outro')), [1], 0, 'Backspace')
run('code_backspace_in_an_empty_block', doc(p('Intro'), code(''), p('Outro')), [1], 0, 'Backspace')
run('code_backspace_after_an_empty_paragraph', doc(p(), code('a\nb'), p('Outro')), [1], 0, 'Backspace')
run('code_backspace_after_a_heading', doc(h2('Title'), code('a'), p('Outro')), [1], 0, 'Backspace')
run('code_backspace_after_a_list', doc(ul(li(p('One'))), code('a'), p('Outro')), [1], 0, 'Backspace')
run('code_backspace_lines_after_a_heading', doc(h2('Title'), code('a\nb'), p('Outro')), [1], 0, 'Backspace')
run('code_backspace_lines_after_a_list', doc(ul(li(p('One'))), code('a\nb')), [1], 0, 'Backspace')
run('code_backspace_one_line', doc(p('Intro'), code('a'), p('Outro')), [1], 0, 'Backspace')
run('code_enter_twice_at_the_end', doc(p('Intro'), code('a\n\n'), p('Outro')), [1], 3, 'Enter')
run('code_enter_mid_line', doc(p('Intro'), code('ab'), p('Outro')), [1], 1, 'Enter')

run('heading_backspace_at_the_start', doc(p('Intro'), h2('Title')), [1], 0, 'Backspace')
run('heading_enter_at_the_end', doc(p('Intro'), h2('Title'), p('Outro')), [1], 5, 'Enter')
run('paragraph_backspace_after_a_quote', two, [2], 0, 'Backspace')
run('paragraph_backspace_after_a_list', items, [2], 0, 'Backspace')
run('paragraph_backspace_after_a_nested_list', doc(ul(li(p('One'), ul(li(p('Deep'))))), p('Outro')), [1], 0, 'Backspace')
run('paragraph_backspace_after_an_ordered_list', doc(ol(li(p('One')), li(p('Two'))), p('Outro')), [1], 0, 'Backspace')
run('empty_paragraph_backspace_after_a_list', doc(ul(li(p('One'))), p(), p('End')), [1], 0, 'Backspace')

const tabled = doc(p('Intro'), quote(p('Above'), table, p('Below')), p('Outro'))
run('tabled_backspace_at_the_first_line', tabled, [1, 0], 0, 'Backspace')
run('tabled_backspace_after_the_table', tabled, [1, 2], 0, 'Backspace')
run('tabled_delete_at_the_end', tabled, [1, 2], 5, 'Delete')
run('tabled_delete_before_it', tabled, [0], 5, 'Delete')
run('tabled_delete_before_the_table', tabled, [1, 0], 5, 'Delete')
run('tabled_quote_on_the_first_line', tabled, [1, 0], 2, 'toggleBlockquote')
run('tabled_enter_on_an_empty_last_line', doc(p('Intro'), quote(p('Above'), table, p('Below'), p()), p('Outro')), [1, 3], 0, 'Enter')
run('tabled_enter_on_an_empty_middle_line', doc(p('Intro'), quote(p('Above'), table, p(), p('Last')), p('Outro')), [1, 2], 0, 'Enter')

const itemTabled = doc(p('Intro'), ul(li(p('one')), li(p('two'), table, p('after')), li(p('three'))), p('Outro'))
run('item_tabled_enter_at_the_end_of_its_first_line', itemTabled, [1, 1, 0], 3, 'Enter')
run('item_tabled_backspace_at_its_first_line', itemTabled, [1, 1, 0], 0, 'Backspace')
run('item_tabled_backspace_after_the_table', itemTabled, [1, 1, 2], 0, 'Backspace')
run('item_tabled_delete_before_the_table', itemTabled, [1, 1, 0], 3, 'Delete')
run('item_tabled_enter_on_an_empty_last_line', doc(ul(li(p('one')), li(p('two'), table, p()))), [0, 1, 2], 0, 'Enter')
run('item_tabled_backspace_at_the_next_item', itemTabled, [1, 2, 0], 0, 'Backspace')

writeFileSync(new URL('../src/doc/edge_key_cases.json', import.meta.url), JSON.stringify(cases, null, 1) + '\n')
console.log(cases.length + ' cases')
