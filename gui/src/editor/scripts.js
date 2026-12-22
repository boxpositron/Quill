import { Mark, mergeAttributes } from '@tiptap/core'

/**
 * Superscript and subscript, as TipTap's own extensions define them (same mark names,
 * `<sup>` / `<sub>`, each excluding the other). The native editor writes these marks into
 * the shared Yjs document; without them in the schema, opening such a document here would
 * fail to build the text that carries them.
 */
export const Superscript = Mark.create({
  name: 'superscript',
  excludes: 'subscript',
  parseHTML() {
    return [{ tag: 'sup' }, { style: 'vertical-align', getAttrs: (value) => (value === 'super' ? null : false) }]
  },
  renderHTML({ HTMLAttributes }) {
    return ['sup', mergeAttributes(HTMLAttributes), 0]
  },
})

export const Subscript = Mark.create({
  name: 'subscript',
  excludes: 'superscript',
  parseHTML() {
    return [{ tag: 'sub' }, { style: 'vertical-align', getAttrs: (value) => (value === 'sub' ? null : false) }]
  },
  renderHTML({ HTMLAttributes }) {
    return ['sub', mergeAttributes(HTMLAttributes), 0]
  },
})
