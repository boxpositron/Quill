<template>
  <section class="block" id="inside" aria-labelledby="inside-title">
    <div class="block-label">
      <h2 id="inside-title">Inside kahku</h2>
    </div>

    <div class="block-body">
      <p class="block-lead">
        Everything stays with the draft. The shelf, the page, the assistant, and your exports, each built for long work.
      </p>

      <div class="feature-grid">
        <article v-for="feature in features" :key="feature.title" class="feature">
          <h3>{{ feature.title }}</h3>
          <p>{{ feature.copy }}</p>
        </article>
      </div>
    </div>

    <ProductMedia />
  </section>
</template>

<script setup>
import ProductMedia from './ProductMedia.vue'

const features = [
  {
    title: 'A real library',
    copy: 'Documents live on a shelf with collections, status filters, grid and list views, word counts, and designed empty states.',
  },
  {
    title: 'A focused page',
    copy: 'Headings, lists, quotes, highlights, images, formulas, tables, and per-selection typography, built on Tiptap and ProseMirror.',
  },
  {
    title: 'An assistant that sees the draft',
    copy: 'Per-document conversations with streaming stages, attachments read as text, and optional write-back into the open page.',
  },
  {
    title: 'Research that shows its work',
    copy: 'Gathers a corpus, scores support for each section, audits claims, and builds references tied to the source list.',
  },
  {
    title: 'Long runs that hold their place',
    copy: 'Long turns pause at a safe checkpoint. If a model call fails after retries, press play to retry from that section.',
  },
  {
    title: 'Exports that leave with you',
    copy: 'Markdown, HTML, PDF, DOCX, and EPUB render from the open draft. Documents live in SQLite and Yjs on your machine.',
  },
]
</script>
