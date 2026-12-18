<template>
  <section class="block" id="faq" aria-labelledby="faq-title">
    <div class="block-label">
      <h2 id="faq-title">FAQ</h2>
    </div>

    <div class="block-body">
      <div class="faq-list">
        <details v-for="item in faqs" :key="item.q" class="faq-item">
          <summary>
            <span class="faq-q">{{ item.q }}</span>
            <span class="faq-mark" aria-hidden="true"></span>
          </summary>
          <p class="faq-a">{{ item.a }}</p>
        </details>
      </div>
    </div>
  </section>
</template>

<script setup>
const faqs = [
  {
    q: 'Is Quill free?',
    a: 'Yes. Quill is open source under the MIT license. The editor, shelf, exports, and offline writing are yours to use. If you connect a hosted model, your provider bills that usage.',
  },
  {
    q: 'Does Quill work offline?',
    a: 'Yes. Documents, settings, and credentials stay on your machine, and Quill is still a good offline editor when no model is connected.',
  },
  {
    q: 'Where are my documents stored?',
    a: 'In SQLite and Yjs files in your app-data directory, with keys kept in the operating system credential store. The Python sidecar runs locally on a loopback port.',
  },
  {
    q: 'Do I need an API key?',
    a: 'Only for a hosted provider. A local model or CLI tool needs no key at all, and you can write with no model connected.',
  },
  {
    q: 'What can I export?',
    a: 'Markdown, HTML, PDF, DOCX, and EPUB, rendered from the draft you have open.',
  },
  {
    q: 'Does long generation pause and continue?',
    a: 'Yes. A long turn can pause at a safe checkpoint. If a model call fails after its retries, the turn holds with completed sections intact; press play to retry from that section instead of starting over.',
  },
]
</script>
