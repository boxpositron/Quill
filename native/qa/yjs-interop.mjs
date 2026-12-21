// Cross-checks the native editor's Yjs encoding against the real JavaScript
// Yjs the web editor ships (gui/node_modules/yjs). Run with Bun from the repo:
//
//   bun native/qa/yjs-interop.mjs read <quill.db> [document-id]   # JS reads what native wrote
//   bun native/qa/yjs-interop.mjs write <fixture.json> <out.bin>  # JS writes a body for native
//
// `read` prints each document's body as ProseMirror JSON, decoded by Yjs the
// way y-prosemirror decodes it. `write` encodes ProseMirror JSON the way
// y-prosemirror's createTypeFromElementNode does and saves the update bytes.
import { Database } from 'bun:sqlite'
import { readFileSync, writeFileSync } from 'node:fs'
import * as Y from '../../gui/node_modules/yjs/dist/yjs.mjs'

const FRAGMENT = 'quill-body'
const hashed = /(.*)(--[a-zA-Z0-9+/=]{8})$/

function textNodes(ytext) {
  return ytext.toDelta().map((d) => {
    const node = { type: 'text', text: d.insert }
    const keys = Object.keys(d.attributes ?? {}).sort()
    if (keys.length) {
      node.marks = keys.map((k) => {
        const mark = { type: hashed.exec(k)?.[1] ?? k }
        const attrs = d.attributes[k]
        if (attrs && typeof attrs === 'object' && Object.keys(attrs).length) mark.attrs = attrs
        return mark
      })
    }
    return node
  })
}

function element(el) {
  const node = { type: el.nodeName }
  const attrs = el.getAttributes()
  const keys = Object.keys(attrs).sort()
  if (keys.length) node.attrs = Object.fromEntries(keys.map((k) => [k, attrs[k]]))
  const content = children(el)
  if (content.length) node.content = content
  return node
}

function children(parent) {
  return parent.toArray().flatMap((c) => (c instanceof Y.XmlText ? textNodes(c) : c instanceof Y.XmlElement ? [element(c)] : []))
}

function read(dbPath, only) {
  const db = new Database(dbPath, { readonly: true })
  const docs = db.query('select id, title, yjs_snapshot from documents' + (only ? ' where id = ?1' : '')).all(...(only ? [only] : []))
  const out = {}
  for (const d of docs) {
    const doc = new Y.Doc()
    if (d.yjs_snapshot) Y.applyUpdate(doc, d.yjs_snapshot)
    for (const u of db.query('select update_blob from ydoc_updates where document_id = ?1 order by rowid').all(d.id)) {
      Y.applyUpdate(doc, u.update_blob)
    }
    out[d.title] = { type: 'doc', content: children(doc.getXmlFragment(FRAGMENT)) }
  }
  console.log(JSON.stringify(out, null, 1))
}

function insertNodes(parent, nodes) {
  let run = []
  const items = []
  const flush = () => {
    if (!run.length) return
    const t = new Y.XmlText()
    t.applyDelta(run)
    items.push(t)
    run = []
  }
  for (const n of nodes) {
    if (n.type === 'text') {
      const attributes = {}
      for (const m of n.marks ?? []) attributes[m.type === 'comment' ? 'comment--AbCd1234' : m.type] = m.attrs ?? {}
      run.push({ insert: n.text, attributes })
      continue
    }
    flush()
    const el = new Y.XmlElement(n.type)
    for (const [k, v] of Object.entries(n.attrs ?? {})) if (v !== null) el.setAttribute(k, v)
    items.push([el, n.content ?? []])
  }
  flush()
  parent.insert(0, items.map((i) => (Array.isArray(i) ? i[0] : i)))
  for (const i of items) if (Array.isArray(i)) insertNodes(i[0], i[1])
}

function write(fixturePath, outPath) {
  const body = JSON.parse(readFileSync(fixturePath, 'utf8'))
  const doc = new Y.Doc()
  doc.transact(() => insertNodes(doc.getXmlFragment(FRAGMENT), body.content))
  writeFileSync(outPath, Y.encodeStateAsUpdate(doc))
  console.log(`wrote ${outPath}`)
}

const [mode, a, b] = process.argv.slice(2)
if (mode === 'read') read(a, b)
else if (mode === 'write') write(a, b)
else {
  console.error('usage: read <quill.db> [id] | write <fixture.json> <out.bin>')
  process.exit(2)
}
