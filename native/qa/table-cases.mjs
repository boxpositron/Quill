// Writes native/src/doc/table_cases.json: TipTap's own table commands (the
// prosemirror-tables addRow/addColumn/deleteRow/deleteColumn/deleteTable and
// TipTap's insertTable) run on a live editor with the web's baseExtensions, so
// native's table commands are checked against what the web does to a document.
//   node native/qa/table-cases.mjs
import { writeFileSync } from 'node:fs'
import { JSDOM } from '../../gui/node_modules/jsdom/lib/api.js'

const dom = new JSDOM('<!doctype html><html><body></body></html>', { pretendToBeVisual: true })
for (const key of ['window', 'document', 'Node', 'HTMLElement', 'DOMParser', 'getComputedStyle', 'Element', 'MutationObserver', 'requestAnimationFrame', 'cancelAnimationFrame']) {
  globalThis[key] = key === 'window' ? dom.window : dom.window[key]
}
globalThis.localStorage = { getItem: () => null, setItem() {}, removeItem() {} }
const { Editor } = await import('../../gui/node_modules/@tiptap/core/dist/index.js')
const { TableMap, findTable } = await import('../../gui/node_modules/@tiptap/pm/dist/tables/index.js')
const { baseExtensions } = await import('../../gui/src/editor/useCollaborativeDocument.js')
const { resizeTable } = await import('../../gui/src/editor/tableSize.js')

const t = (text) => ({ type: 'text', text })
const p = (text) => (text ? { type: 'paragraph', content: [t(text)] } : { type: 'paragraph' })
const cell = (kind, text) => ({ type: kind, attrs: { colspan: 1, rowspan: 1, colwidth: null }, content: [p(text)] })
const grid = (kinds) => ({ type: 'table', content: kinds.map((row, r) => ({ type: 'tableRow', content: row.map((k, c) => cell(k === 'h' ? 'tableHeader' : 'tableCell', `${r}${c}`)) })) })
const doc = (...content) => ({ type: 'doc', content })

const headerRow = doc(p('before'), grid([['h', 'h', 'h'], ['d', 'd', 'd'], ['d', 'd', 'd']]), p('after'))
const headerCol = doc(grid([['h', 'd'], ['h', 'd']]))
const headerOnly = doc(grid([['h', 'h']]))
const single = doc(grid([['d', 'd']]))

/** Caret into the paragraph of the cell at row r, column c of the first table. */
function caretInCell(editor, r, c) {
  let start = null
  editor.state.doc.descendants((node, pos) => {
    if (start === null && node.type.name === 'table') start = pos
    return start === null
  })
  const table = editor.state.doc.nodeAt(start)
  const map = TableMap.get(table)
  editor.commands.setTextSelection(start + 1 + map.positionAt(r, c, table) + 2)
}

const cases = []
function run(name, body, at, command, args) {
  const editor = new Editor({ extensions: baseExtensions(null), content: body })
  if (at.cell) caretInCell(editor, ...at.cell)
  else editor.commands.setTextSelection(at.pos)
  const ok = command === 'resizeTable' ? resizeTable(editor, args.rows, args.cols) : editor.commands[command](args)
  cases.push({ name, body, at, command, args: args ?? null, ok, after: editor.getJSON() })
  editor.destroy()
}

run('row_after_header', headerRow, { cell: [0, 1] }, 'addRowAfter')
run('row_after_last', headerRow, { cell: [2, 0] }, 'addRowAfter')
run('row_after_middle', headerRow, { cell: [1, 2] }, 'addRowAfter')
run('column_after_last', headerRow, { cell: [1, 2] }, 'addColumnAfter')
run('column_after_first', headerRow, { cell: [0, 0] }, 'addColumnAfter')
run('delete_row', headerRow, { cell: [1, 0] }, 'deleteRow')
run('delete_header_row', headerRow, { cell: [0, 2] }, 'deleteRow')
run('delete_column', headerRow, { cell: [2, 1] }, 'deleteColumn')
run('delete_table', headerRow, { cell: [1, 1] }, 'deleteTable')
run('header_column_add_column', headerCol, { cell: [0, 0] }, 'addColumnAfter')
run('header_column_add_row', headerCol, { cell: [1, 1] }, 'addRowAfter')
run('header_only_add_row', headerOnly, { cell: [0, 0] }, 'addRowAfter')
run('last_row_is_kept', single, { cell: [0, 0] }, 'deleteRow')
run('last_column_is_kept', doc(grid([['d'], ['d']])), { cell: [0, 0] }, 'deleteColumn')
const table = { rows: 3, cols: 3, withHeaderRow: true }
run('insert_in_empty_paragraph', doc(p('Intro'), p(), p('Outro')), { pos: 8 }, 'insertTable', table)
run('insert_at_end_of_paragraph', doc(p('Intro'), p('Outro')), { pos: 6 }, 'insertTable', table)
run('insert_at_start_of_paragraph', doc(p('Intro'), p('Outro')), { pos: 8 }, 'insertTable', table)
run('insert_mid_paragraph', doc(p('Introduction')), { pos: 6 }, 'insertTable', table)
run('insert_in_last_paragraph', doc(p('Intro')), { pos: 6 }, 'insertTable', table)
const q = (...content) => ({ type: 'blockquote', content })
run('insert_in_quote_mid', doc(p('Intro'), q(p('The flats are a mirror'))), { pos: 14 }, 'insertTable', table)
run('insert_in_quote_end', doc(p('Intro'), q(p('The flats are a mirror'))), { pos: 31 }, 'insertTable', table)
run('insert_in_quote_start', doc(p('Intro'), q(p('The flats are a mirror'))), { pos: 9 }, 'insertTable', table)
run('insert_in_quote_empty', doc(p('Intro'), q(p('Quoted'), p())), { pos: 17 }, 'insertTable', table)
run('insert_in_quote_before_paragraph', doc(q(p('Quoted')), p('After')), { pos: 5 }, 'insertTable', table)
const li = (...content) => ({ type: 'listItem', content })
const ul = (...items) => ({ type: 'bulletList', content: items })
run('insert_in_list_mid', doc(p('Intro'), ul(li(p('one')), li(p('two items')), li(p('three')))), { pos: 20 }, 'insertTable', table)
run('insert_in_list_end', doc(p('Intro'), ul(li(p('one')), li(p('two items')), li(p('three')))), { pos: 26 }, 'insertTable', table)
run('insert_in_list_start', doc(p('Intro'), ul(li(p('one')), li(p('two items')))), { pos: 17 }, 'insertTable', table)
run('insert_in_last_item_end', doc(ul(li(p('one')), li(p('two')))), { pos: 13 }, 'insertTable', table)

run('resize_grow', headerRow, { cell: [1, 1] }, 'resizeTable', { rows: 5, cols: 4 })
run('resize_shrink', headerRow, { cell: [0, 0] }, 'resizeTable', { rows: 2, cols: 2 })
run('resize_to_one', headerRow, { cell: [2, 2] }, 'resizeTable', { rows: 1, cols: 1 })
run('resize_header_only', headerOnly, { cell: [0, 1] }, 'resizeTable', { rows: 3, cols: 3 })
run('resize_header_column', headerCol, { cell: [0, 0] }, 'resizeTable', { rows: 3, cols: 3 })
run('resize_past_the_maximum', single, { cell: [0, 0] }, 'resizeTable', { rows: 20, cols: 1 })

writeFileSync(new URL('../src/doc/table_cases.json', import.meta.url), JSON.stringify(cases, null, 1) + '\n')
for (const c of cases) console.log(c.name.padEnd(30), c.ok, JSON.stringify(c.after).slice(0, 150))
