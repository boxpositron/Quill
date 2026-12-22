<template>
  <section class="block" id="local-first" aria-labelledby="source-title">
    <div class="block-label">
      <h2 id="source-title">Open source</h2>
    </div>

    <div class="block-body">
      <p class="block-lead">
        Built in public. Kept on your machine. kahku is open source under MIT. No account is required to write, and documents, settings, and credentials stay local.
      </p>

      <dl class="stat-row">
        <div v-for="stat in stats" :key="stat.label">
          <dt class="stat-value">{{ stat.value }}</dt>
          <dd class="stat-label">{{ stat.label }}</dd>
        </div>
      </dl>

      <div class="source-actions">
        <a class="btn btn-light" href="https://github.com/mars-shal/Quill" target="_blank" rel="noreferrer">
          Star on GitHub <span aria-hidden="true">-&gt;</span>
        </a>
        <a class="btn btn-dim" href="/download#source">Build from source</a>
      </div>

      <div class="local-card">
        <p class="card-kicker">Local-first</p>
        <h3>Your machine keeps the draft.</h3>
        <p class="local-card-copy">
          kahku is a Tauri 2 desktop app with a React 18 editor and a local Python sidecar. Documents live in SQLite and Yjs in your app-data directory; keys stay in the operating system credential store.
        </p>
        <ul class="local-facts">
          <li><span>Storage</span><strong>SQLite and Yjs</strong></li>
          <li><span>Keys</span><strong>OS credential store</strong></li>
          <li><span>Sidecar</span><strong>Local loopback</strong></li>
          <li><span>Exports</span><strong>MD, HTML, PDF, DOCX, EPUB</strong></li>
        </ul>
      </div>
    </div>
  </section>
</template>

<script setup>
const stats = [
  { value: '5', label: 'export formats' },
  { value: '11', label: 'themes built in' },
  { value: '0', label: 'accounts needed to write' },
  { value: 'MIT', label: 'open-source license' },
]
</script>
