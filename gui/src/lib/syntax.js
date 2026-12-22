/**
 * Syntax highlighting shared by the editor code blocks and assistant replies.
 *
 * `lowlight` is highlight.js as a syntax tree; it runs in the renderer with the
 * same common language set in both places (including `diff`). The tree is
 * serialised to spans here rather than trusting any HTML from a model reply.
 */
import { createLowlight, common } from 'lowlight'

export const lowlight = createLowlight(common)

const ENTITIES = {
  '&amp;': '&',
  '&lt;': '<',
  '&gt;': '>',
  '&quot;': '"',
  '&#39;': "'",
}

export function escapeHtml(value = '') {
  return String(value)
    .replaceAll('&', '&amp;')
    .replaceAll('<', '&lt;')
    .replaceAll('>', '&gt;')
    .replaceAll('"', '&quot;')
    .replaceAll("'", '&#39;')
}

export function decodeHtml(value = '') {
  return String(value).replace(/&(amp|lt|gt|quot|#39);/g, (match) => ENTITIES[match] ?? match)
}

function classNames(properties) {
  const value = properties?.className
  if (Array.isArray(value)) return value.join(' ')
  return typeof value === 'string' ? value : ''
}

function hastToHtml(node) {
  if (!node) return ''
  if (node.type === 'text') return escapeHtml(node.value || '')
  if (node.type === 'root') return (node.children || []).map(hastToHtml).join('')
  if (node.type === 'element') {
    const tag = ['span', 'em', 'strong'].includes(node.tagName) ? node.tagName : 'span'
    const cls = classNames(node.properties)
    const attrs = cls ? ` class="${escapeHtml(cls)}"` : ''
    return `<${tag}${attrs}>${(node.children || []).map(hastToHtml).join('')}</${tag}>`
  }
  if (Array.isArray(node.children)) return node.children.map(hastToHtml).join('')
  return ''
}

/** Normalises common model fence aliases to a grammar lowlight knows. */
export function normalizeLanguage(language = '') {
  return String(language || '').trim().toLowerCase().replace(/^language-/, '')
}

function diffLineClass(line) {
  if (line.startsWith('+++') || line.startsWith('---') || line.startsWith('diff ') || line.startsWith('index ') || line.startsWith('new file') || line.startsWith('deleted file')) return 'diff-line diff-line-meta'
  if (line.startsWith('@@')) return 'diff-line diff-line-hunk'
  if (line.startsWith('+')) return 'diff-line diff-line-add'
  if (line.startsWith('-')) return 'diff-line diff-line-del'
  return 'diff-line'
}

/**
 * Renders fenced code to span markup. Diff/patch fences get one full-width
 * line per row so additions and deletions read like a review, not a paragraph.
 * Every text node is escaped; no source HTML passes through.
 */
export function highlightCodeHtml(code, language = '') {
  const source = String(code ?? '')
  const lang = normalizeLanguage(language)
  if (lang === 'diff' || lang === 'patch') {
    return source.split('\n').map((line) => `<span class="${diffLineClass(line)}">${escapeHtml(line)}</span>`).join('')
  }
  try {
    if (lang && lowlight.registered(lang)) {
      return hastToHtml(lowlight.highlight(lang, source))
    }
    if (!lang) {
      return hastToHtml(lowlight.highlightAuto(source))
    }
  } catch {
    // A grammar failure should leave readable code, never an empty block.
  }
  return escapeHtml(source)
}
