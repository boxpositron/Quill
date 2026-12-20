/**
 * Markdown rendering for assistant replies.
 *
 * The transcript is the one surface where model output is shown without an
 * editor schema to parse it, so this pins the two safety properties as well as
 * the formatting: source HTML is escaped, and a `javascript:` link is not made
 * clickable.
 */

import test from 'node:test'
import assert from 'node:assert/strict'

import { renderChatMarkdown } from '../src/library/chatMarkdown.js'

test('assistant markdown becomes real HTML', () => {
  const html = renderChatMarkdown([
    '## Findings',
    '',
    'A **bold** claim with `inline code`.',
    '',
    '- first',
    '- second',
    '',
    '```',
    'const x = 1',
    '```',
  ].join('\n'))

  assert.match(html, /<h2>Findings<\/h2>/)
  assert.match(html, /<strong>bold<\/strong>/)
  assert.match(html, /<code>inline code<\/code>/)
  assert.match(html, /<ul><li>first<\/li><li>second<\/li><\/ul>/)
  assert.match(html, /<pre><code class="hljs">.*const.*<span class="hljs-number">1<\/span><\/code><\/pre>/)
})

test('fenced code keeps its language and gets syntax highlighting', () => {
  const html = renderChatMarkdown('```js\nconst x = 1 // note\n```')
  assert.match(html, /<pre><code class="hljs language-js">/)
  assert.match(html, /<span class="hljs-keyword">const<\/span>/)
  assert.match(html, /<span class="hljs-number">1<\/span>/)
  assert.match(html, /<span class="hljs-comment">\/\/ note<\/span>/)
})

test('diff fences render per-line additions and deletions as escaped text', () => {
  const html = renderChatMarkdown([
    '```diff',
    '--- a/x.js',
    '+++ b/x.js',
    '@@ -1 +1 @@',
    '-const a = 1',
    '+const b = 2 < 3',
    '```',
  ].join('\n'))
  assert.match(html, /<pre><code class="hljs language-diff">/)
  assert.match(html, /<span class="diff-line diff-line-meta">--- a\/x\.js<\/span>/)
  assert.match(html, /<span class="diff-line diff-line-hunk">@@ -1 \+1 @@<\/span>/)
  assert.match(html, /<span class="diff-line diff-line-del">-const a = 1<\/span>/)
  assert.match(html, /<span class="diff-line diff-line-add">\+const b = 2 &lt; 3<\/span>/)
})

test('assistant tables and LaTeX render', () => {
  const html = renderChatMarkdown([
    '| Stage | Gain |',
    '| --- | --- |',
    '| First | 40 |',
    '',
    'The gain is $A_v = g_m R_C$.',
  ].join('\n'))

  assert.match(html, /<div class="message-table-wrap"><table><tbody><tr><th>Stage<\/th><th>Gain<\/th><\/tr>/)
  assert.match(html, /<tr><td>First<\/td><td>40<\/td><\/tr>/)
  assert.match(html, /class="katex"/)
})

test('literal br tags in cells become line breaks, not text', () => {
  const html = renderChatMarkdown('| Section | Key points |\n| --- | --- |\n| A | one<br>two<br>three |')
  assert.match(html, /one<br>two<br>three/)
  assert.doesNotMatch(html, /&lt;br/)
})

test('raw HTML is escaped and unsafe links stay text', () => {
  const html = renderChatMarkdown('<script>alert(1)</script>\n\n[click](javascript:alert(1))')
  assert.doesNotMatch(html, /<script>/)
  assert.match(html, /&lt;script&gt;/)
  assert.doesNotMatch(html, /href="javascript:/)
})
