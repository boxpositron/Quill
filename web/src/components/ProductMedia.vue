<template>
  <div class="inside-media">
    <div class="media-heading">
      <p class="card-kicker">App stills</p>
      <h3>The shelf, the menus, and the export dialog.</h3>
    </div>

    <div class="media-gallery">
      <figure v-for="(still, index) in stills" :key="still.src" class="media-still">
        <div class="still-shot">
          <img :src="still.src" :alt="still.alt" width="1600" height="900" loading="lazy" decoding="async">
        </div>
        <figcaption>
          <span class="still-num" aria-hidden="true">{{ String(index + 1).padStart(2, '0') }}</span>
          <h3>{{ still.title }}</h3>
          <p>{{ still.copy }}</p>
        </figcaption>
      </figure>
    </div>
  </div>
</template>

<script setup>
const stills = [
  {
    src: '/assets/images/quill-library.webp',
    title: 'The shelf',
    copy: 'Sample drafts in the library: collections, status filters, labels, search, and grid density in one view.',
    alt: 'Quill library in the dark Moon theme, showing eight development sample documents with status filters, collections, and labels in a sidebar.',
  },
  {
    src: '/assets/images/quill-menu.webp',
    title: 'Commands above the page',
    copy: 'File, Edit, Insert, Format, Tools, and Help sit over the draft, with export, sharing, and document details in the File menu.',
    alt: 'Quill editor with the File menu open above a draft, listing New document, Open file, Export, Document details, Share, Move to Trash, and Back to library.',
  },
  {
    src: '/assets/images/quill-export.webp',
    title: 'Exports that leave with you',
    copy: 'Web page, PDF, Word, EPUB, or Markdown, chosen from the open draft. PDF is selected here.',
    alt: 'Quill export dialog over the editor listing Web page, PDF, Word document, EPUB, and Markdown formats with PDF selected and a Choose location and export button.',
  },
]
</script>
