import assert from 'node:assert/strict'
import test from 'node:test'

import {
  OUTLINE_END,
  OUTLINE_START,
  attachmentPrompt,
  budgetAttachments,
  extractMarkdownOutline,
  MAX_TOTAL_ATTACHMENT_CHARS,
} from '../src/library/attachments.js'

test('a truncated document keeps its complete heading outline', () => {
  const markdown = [
    '# **CHAPTER ONE – INTRODUCTION**',
    '',
    'Some body text that is long enough to truncate.',
    '## **1.1 BACKGROUND OF REPORT**',
    '#### Bridging the Theory–Paper Gap',
    '# CHAPTER TWO – LITERATURE REVIEW',
    '### **2.1.1 Review Method**',
  ].join('\n')
  const outline = extractMarkdownOutline(markdown)
  assert.equal(
    outline,
    [
      '# CHAPTER ONE – INTRODUCTION',
      '## 1.1 BACKGROUND OF REPORT',
      '#### Bridging the Theory–Paper Gap',
      '# CHAPTER TWO – LITERATURE REVIEW',
      '### 2.1.1 Review Method',
    ].join('\n'),
  )
  const prompt = attachmentPrompt([{
    name: 'sample.docx',
    text: markdown.slice(0, 120),
    outline,
    truncated: true,
  }])
  assert.match(prompt, new RegExp(OUTLINE_START))
  assert.match(prompt, /# CHAPTER TWO – LITERATURE REVIEW/)
  assert.match(prompt, /### 2\.1\.1 Review Method/)
  assert.ok(prompt.indexOf(OUTLINE_START) < prompt.indexOf('Some body text'), 'outline comes before the excerpt')
  assert.match(prompt, /body truncated to fit the context budget; full heading outline included below/)
  assert.ok(prompt.trim().endsWith('--- end of sample.docx ---'))
})

test('image-only and fenced-code lines are not document headings', () => {
  const markdown = [
    '# REPORT',
    '### ![](data:image/jpeg;base64,AAAA)',
    '```bash',
    '# not a heading',
    '```',
    '## Methods',
  ].join('\n')
  assert.equal(
    extractMarkdownOutline(markdown),
    ['# REPORT', '## Methods'].join('\n'),
  )
})

test('an outline counts toward the context budget instead of doubling it', () => {
  const markdown = [
    '# CHAPTER ONE – INTRODUCTION',
    '## 1.1 BACKGROUND OF REPORT',
    '### Bridging the Theory–Paper Gap',
    '# CHAPTER TWO – LITERATURE REVIEW',
    '## 2.1 Review Method',
  ].join('\n')
  const body = 'x'.repeat(12000)
  const packed = budgetAttachments([{
    name: 'sample.docx',
    text: body,
    outline: markdown,
    truncated: true,
  }])
  assert.equal(packed.length, 1)
  assert.ok(
    packed[0].text.length + packed[0].outline.length <= MAX_TOTAL_ATTACHMENT_CHARS,
    `body ${packed[0].text.length} + outline ${packed[0].outline.length}`,
  )
  assert.equal(packed[0].outline, markdown, 'a normal outline survives in full')
  assert.ok(packed[0].text.length >= 1200, 'the excerpt still carries useful body text')
})

test('a long attachment with no headings still stays inside the context budget', () => {
  const attachments = Array.from({ length: 5 }, (_, index) => ({
    name: `large-${index}.md`,
    text: `${index}:`.padEnd(12000, 'x'),
    outline: '',
  }))
  const prompt = attachmentPrompt(attachments)
  assert.equal((prompt.match(/Attached file:/g) || []).length, 5)
  assert.ok(prompt.length < 16000, `prompt length ${prompt.length}`)
  assert.equal(prompt.includes(OUTLINE_START), false, 'no empty outline fence')
})

test('outlines stay bounded when several truncated attachments compete for one budget', () => {
  const outline = Array.from({ length: 40 }, (_, index) => `## Section ${index} ${'title'.repeat(8)}`).join('\n')
  const attachments = Array.from({ length: 5 }, (_, index) => ({
    name: `doc-${index}.docx`,
    text: `${index}:`.padEnd(12000, 'y'),
    outline,
    truncated: true,
  }))
  const prompt = attachmentPrompt(attachments)
  assert.equal((prompt.match(new RegExp(OUTLINE_START, 'g')) || []).length, 5)
  assert.ok(prompt.length < 20000, `prompt length ${prompt.length}`)
  assert.equal((prompt.match(new RegExp(OUTLINE_START, 'g')) || []).length, (prompt.match(new RegExp(OUTLINE_END, 'g')) || []).length)
})
