// Writes native/src/attachment_cases.json: synthetic Markdown run through the web
// app's own attachments.js (outline extraction, budgeting, the prompt quoting) and
// the desktop picker's shape for a converted file, so the native port is checked
// against the code the web panel runs.
//   node native/qa/attachment-cases.mjs
import { writeFileSync } from 'node:fs'

const { extractMarkdownOutline, attachmentPrompt } = await import('../../gui/src/library/attachments.js')

const MAX_ATTACHMENT_CHARS = 12000
const picked = (name, markdown) => ({
  name,
  size: markdown.length,
  text: markdown.slice(0, MAX_ATTACHMENT_CHARS),
  outline: extractMarkdownOutline(markdown),
  truncated: markdown.length > MAX_ATTACHMENT_CHARS,
})

const filler = (n, word) => Array.from({ length: n }, (_, i) => `${word} ${i}.`).join(' ')
const chapters = (n, body) => Array.from({ length: n }, (_, i) => `## Chapter ${i + 1} **bold** ![fig](a.png)\n\n${body}`).join('\n\n')

const markdown = {
  shapes: [
    '# Title ##',
    '   ### Indented three',
    '    #### Four spaces is code',
    '####### Seven is text',
    '##NoSpace',
    '## __Under__ and **star** ![alt](x.png) kept',
    '```',
    '# not a heading in a fence',
    '```',
    '~~~',
    '## nor this',
    '~~~',
    '#   ',
    '# #',
    '## Tabs\tand   spaces  ',
    '# 潮汐の記録',
  ].join('\r\n'),
  short: '# Notes\n\nA short file.',
  long: chapters(40, filler(60, 'Tide line')),
  huge_outline: chapters(900, 'x'),
  cjk: '# 第一章\n\n' + '潮汐'.repeat(9000),
}

const outlines = Object.fromEntries(Object.entries(markdown).map(([k, v]) => [k, extractMarkdownOutline(v)]))
// Each list names its files: `[name, sample]` is that sample picked, `[name, null, error]` a failure.
const lists = {
  one_short: [['notes.md', 'short']],
  error: [['Document', null, 'conversion failed (500 Internal Server Error): boom']],
  one_long: [['book.md', 'long']],
  two_long: [['book.md', 'long'], ['cjk.md', 'cjk']],
  five: [['a.md', 'long'], ['b.md', 'short'], ['c.md', 'huge_outline'], ['d.md', 'cjk'], ['e.pdf', null, 'conversion produced no text']],
  huge_outline: [['outline.md', 'huge_outline']],
}
const build = (list) => list.map(([name, sample, error]) => (sample ? picked(name, markdown[sample]) : { name, size: 0, error }))
const prompts = Object.fromEntries(Object.entries(lists).map(([k, v]) => [k, attachmentPrompt(build(v))]))
const sizes = Object.fromEntries(Object.entries(markdown).map(([k, v]) => {
  const p = picked(k, v)
  return [k, { size: p.size, text: p.text.length, truncated: p.truncated }]
}))

writeFileSync(new URL('../src/attachment_cases.json', import.meta.url), JSON.stringify({ markdown, outlines, lists, prompts, sizes }) + '\n')
