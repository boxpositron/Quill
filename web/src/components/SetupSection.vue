<template>
  <section class="block" id="setup" aria-labelledby="setup-title">
    <div class="block-label">
      <h2 id="setup-title">Setup</h2>
    </div>

    <div class="block-body">
      <p class="block-lead">
        Your setup, your choice. Use kahku on its own, connect a local model or CLI, or bring a hosted provider key. The page stays yours either way.
      </p>

      <ol class="step-list">
        <li v-for="(option, index) in options" :key="option.id" class="step-row">
          <span class="step-num" aria-hidden="true">{{ String(index + 1).padStart(2, '0') }}</span>
          <div class="step-copy">
            <h3>{{ option.title }}</h3>
            <p>{{ option.copy }}</p>
          </div>
          <button
            v-if="option.action === 'dialog'"
            class="btn btn-sm"
            :class="option.tone === 'light' ? 'btn-light' : 'btn-dim'"
            type="button"
            @click="openGetDialog"
          >
            {{ option.cta }}
          </button>
          <a
            v-else
            class="btn btn-sm"
            :class="option.tone === 'light' ? 'btn-light' : 'btn-dim'"
            :href="option.href"
            :target="option.external === false ? null : '_blank'"
            :rel="option.external === false ? null : 'noreferrer'"
          >
            {{ option.cta }}
            <SiteIcon v-if="option.icon" :name="option.icon" :size="14" />
            <span v-else aria-hidden="true">-&gt;</span>
          </a>
        </li>
      </ol>
    </div>
  </section>
</template>

<script setup>
import { openGetDialog } from '../lib/dialog.js'
import SiteIcon from './SiteIcon.vue'

const options = [
  {
    id: 'offline',
    title: 'Offline',
    copy: 'The shelf, editor, tables, and themes work with no model connected. Drafts live in SQLite and Yjs on your machine.',
    action: 'link',
    href: '/download',
    external: false,
    tone: 'light',
    cta: 'Get kahku',
    icon: 'mingcute-download-line',
  },
  {
    id: 'local',
    title: 'Local model or CLI',
    copy: 'Connect a model running on your own machine, or a CLI tool you already use. Neither one needs an API key.',
    action: 'link',
    href: 'https://github.com/mars-shal/Quill#getting-started',
    cta: 'Read the guide',
  },
  {
    id: 'hosted',
    title: 'Hosted provider',
    copy: 'Add a hosted provider in onboarding, or enter a key in Settings. Keys stay in the OS credential store and prompts go to the provider you choose.',
    action: 'dialog',
    tone: 'dim',
    cta: 'Build from source',
  },
]
</script>
