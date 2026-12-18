<template>
  <footer class="site-footer">
    <div class="content footer-inner">
      <div class="footer-top">
        <div class="footer-brand">
          <img class="footer-logo" src="/assets/brand/quill-logo-inverse.png" alt="Quill" width="432" height="199">
          <p>A desktop editor for long-form writing, with AI inside the draft.</p>
        </div>

        <nav class="footer-links" aria-label="Footer">
          <div>
            <h3>Product</h3>
            <a :href="page === 'home' ? '/download' : '#downloads'">Download</a>
            <a :href="sectionHref('inside')">Inside Quill</a>
            <a :href="sectionHref('setup')">Setup</a>
            <a :href="sectionHref('local-first')">Local-first</a>
            <a :href="sectionHref('faq')">FAQ</a>
          </div>
          <div>
            <h3>Source</h3>
            <a href="https://github.com/mars-shal/Quill" target="_blank" rel="noreferrer">GitHub</a>
            <a href="https://github.com/mars-shal/Quill#readme" target="_blank" rel="noreferrer">README</a>
            <a href="https://github.com/mars-shal/Quill/releases" target="_blank" rel="noreferrer">Releases</a>
            <a :href="page === 'home' ? '/download#source' : '#source'">Build from source</a>
          </div>
          <div>
            <h3>On this machine</h3>
            <p>Documents in SQLite and Yjs in your app-data directory. Keys in the OS credential store.</p>
            <p>Exports: Markdown, HTML, PDF, DOCX, EPUB.</p>
          </div>
        </nav>
      </div>

      <div class="footer-legal">
        <span>© 2026 Quill contributors. MIT licensed.</span>
        <span>Packaged builds bundle SearXNG under AGPL-3.0-or-later.</span>
        <a href="#top">Back to top</a>
      </div>
    </div>
  </footer>
</template>

<script setup>
const props = defineProps({
  page: { type: String, default: 'home' },
})

function sectionHref(id) {
  return props.page === 'home' ? `#${id}` : `/#${id}`
}
</script>
