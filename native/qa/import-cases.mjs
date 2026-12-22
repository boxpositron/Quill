// Writes native/src/import_cases.json: the web app's own markdownToHtml,
// textToHtml and titleFromName (gui/src/library/importFile.js) run on each
// case's input, so native's ports in src/import.rs are checked against them.
// The inputs are the file's own; add a case there and rerun.
//   node native/qa/import-cases.mjs
import { readFileSync, writeFileSync } from 'node:fs'
import { markdownToHtml, textToHtml, titleFromName } from '../../gui/src/library/importFile.js'

const target = new URL('../src/import_cases.json', import.meta.url)
const run = { markdown: markdownToHtml, text: textToHtml, title: titleFromName }
const cases = JSON.parse(readFileSync(target, 'utf8')).map(({ kind, input }) => ({ kind, input, output: run[kind](input) }))
writeFileSync(target, JSON.stringify(cases, null, 1) + '\n')
console.log(cases.length + ' cases')
