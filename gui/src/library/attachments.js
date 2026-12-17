/**
 * Attachment budgeting and structure preservation.
 *
 * The composer caps how much attachment text reaches a provider, but a
 * truncated document must still carry its complete heading outline. Without
 * this, "use this chapter format" only sees the opening pages and the planner
 * cannot reproduce the document's chapter structure.
 */

export const OUTLINE_START = '=== QUILL DOCUMENT OUTLINE START ==='
export const OUTLINE_END = '=== QUILL DOCUMENT OUTLINE END ==='
export const MAX_TOTAL_ATTACHMENT_CHARS = 12000
const MIN_BODY_CHARS = 1200
const MAX_OUTLINE_CHARS = 10000
const OUTLINE_MARKER_COST = OUTLINE_START.length + OUTLINE_END.length + 2

/** Full heading outline from markdown, with emphasis/image markup removed. */
export function extractMarkdownOutline(markdown, limit = MAX_OUTLINE_CHARS) {
  const lines = []
  let fenced = false
  for (const raw of String(markdown || '').split(/\r?\n/)) {
    if (/^\s{0,3}(?:```|~~~)/.test(raw)) {
      fenced = !fenced
      continue
    }
    if (fenced) continue
    const match = /^\s{0,3}(#{1,6})\s+(.+?)\s*#*\s*$/.exec(raw)
    if (!match) continue
    const text = match[2]
      .replace(/!\[[^\]]*\]\([^)]*\)/g, '')
      .replace(/\*\*|__/g, '')
      .replace(/\s+/g, ' ')
      .trim()
    if (!text) continue
    lines.push(`${match[1]} ${text}`)
  }
  const outline = lines.join('\n')
  if (!outline) return ''
  if (outline.length <= limit) return outline
  return clipOutline(outline, limit)
}

function clipOutline(outline, limit) {
  if (outline.length <= limit) return outline
  const suffix = '\n... (outline truncated)'
  const room = Math.max(0, limit - suffix.length)
  const clipped = outline.slice(0, room)
  const lastNewline = clipped.lastIndexOf('\n')
  return `${lastNewline > 0 ? clipped.slice(0, lastNewline) : clipped}${suffix}`
}

/**
 * Keeps each file inside its share of the combined turn budget. When an
 * attachment carries an outline, the outline's characters count toward that
 * share so the body shrinks rather than sending more than the budget allows.
 */
export function budgetAttachments(attachments = [], maxTotal = MAX_TOTAL_ATTACHMENT_CHARS) {
  const list = Array.isArray(attachments) ? attachments : [attachments]
  const usable = list.filter((attachment) => attachment?.text && !attachment.error)
  const share = Math.max(MIN_BODY_CHARS, Math.floor(maxTotal / Math.max(1, usable.length)))
  return list.map((attachment) => {
    if (!attachment?.text || attachment.error) return attachment
    const originalText = String(attachment.text)
    const availableOutline = String(attachment.outline || '')
    let truncated = Boolean(attachment.truncated)
    let outline = truncated ? availableOutline : ''
    let outlineCost = outline ? outline.length + OUTLINE_MARKER_COST : 0
    let bodyLimit = Math.max(MIN_BODY_CHARS, share - outlineCost)

    if (originalText.length > bodyLimit) {
      truncated = true
      if (!outline && availableOutline) {
        outline = availableOutline
        outlineCost = outline.length + OUTLINE_MARKER_COST
        bodyLimit = Math.max(MIN_BODY_CHARS, share - outlineCost)
      }
    }
    if (outline) {
      const maxOutline = Math.max(0, share - MIN_BODY_CHARS - OUTLINE_MARKER_COST)
      if (outline.length > maxOutline) {
        outline = maxOutline > 0 ? clipOutline(outline, maxOutline) : ''
        outlineCost = outline ? outline.length + OUTLINE_MARKER_COST : 0
        bodyLimit = Math.max(MIN_BODY_CHARS, share - outlineCost)
      }
    }
    const text = originalText.length > bodyLimit ? originalText.slice(0, bodyLimit) : originalText
    if (text === originalText && outline === (attachment.truncated ? availableOutline : '') && truncated === Boolean(attachment.truncated)) {
      return attachment
    }
    return { ...attachment, text, outline, truncated }
  })
}

/** How an attachment is quoted into the prompt the model reads. */
export function attachmentPrompt(attachments = []) {
  const list = budgetAttachments(attachments)
  return list.map((attachment) => {
    if (!attachment) return ''
    if (attachment.error) {
      return `Attached file: ${attachment.name} (could not be read: ${attachment.error})`
    }
    const hasOutline = Boolean(attachment.truncated && attachment.outline)
    const suffix = attachment.truncated
      ? hasOutline
        ? ' (body truncated to fit the context budget; full heading outline included below)'
        : ' (body truncated to fit the context budget)'
      : ''
    const outline = hasOutline
      ? [OUTLINE_START, attachment.outline, OUTLINE_END, '']
      : []
    return [
      `Attached file: ${attachment.name}${suffix}`,
      '',
      ...outline,
      attachment.text,
      '',
      `--- end of ${attachment.name} ---`,
    ].join('\n')
  }).filter(Boolean).join('\n\n')
}
