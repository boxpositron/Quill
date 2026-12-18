<template>
  <section class="agent-strip" :class="{ 'is-paused': paused }" aria-labelledby="agent-strip-title">
    <div class="agent-heading">
      <p id="agent-strip-title">Works with the agents you already use</p>
      <button
        v-if="!reducedMotion"
        class="agent-toggle"
        type="button"
        :aria-label="paused ? 'Play integration strip animation' : 'Pause integration strip animation'"
        @click="paused = !paused"
      >
        <svg v-if="paused" viewBox="0 0 12 12" aria-hidden="true">
          <path d="M2.2 1.35 10.8 6l-8.6 4.65V1.35Z" />
        </svg>
        <svg v-else viewBox="0 0 12 12" aria-hidden="true">
          <rect x="1.5" y="1" width="3.2" height="10" rx="0.8" />
          <rect x="7.3" y="1" width="3.2" height="10" rx="0.8" />
        </svg>
      </button>
    </div>

    <div class="agent-marquee">
      <div class="agent-track">
        <ul
          v-for="set in 2"
          :key="set"
          class="agent-set"
          :aria-hidden="set === 2 ? 'true' : undefined"
        >
          <li v-for="tool in tools" :key="`${set}-${tool.id}`" class="agent-item">
            <svg viewBox="0 0 24 24" aria-hidden="true"><path :d="tool.icon" /></svg>
            <span>{{ tool.label }}</span>
          </li>
        </ul>
      </div>
    </div>
  </section>
</template>

<script setup>
import { onBeforeUnmount, onMounted, ref } from 'vue'

// These are the tools Quill actually detects and can adopt in Settings:
// gui/src-tauri/src/cli_tools.rs. Keep this list aligned with that source.
const tools = [
  { id: 'ollama', label: 'Ollama', icon: 'M7 8a5 5 0 0 1 10 0v5a5 5 0 0 1-10 0V8Z M9 3 7 6 M15 3l2 3 M9 11h.01 M15 11h.01' },
  { id: 'lmstudio', label: 'LM Studio', icon: 'M4 5h16v14H4z M8 9v6h4 M14 15V9l2 3 2-3v6' },
  { id: 'claude', label: 'Claude Code', icon: 'M12 3v18 M4.2 7.5l15.6 9 M4.2 16.5l15.6-9 M7 4l10 16 M17 4 7 20' },
  { id: 'codex', label: 'Codex CLI', icon: 'M12 3l8 4.5v9L12 21l-8-4.5v-9L12 3Z M9 9l-2 3 2 3 M15 9l2 3-2 3 M13 8l-2 8' },
  { id: 'gemini', label: 'Gemini CLI', icon: 'M12 2c1 6 4 9 10 10-6 1-9 4-10 10-1-6-4-9-10-10 6-1 9-4 10-10Z' },
  { id: 'aider', label: 'Aider', icon: 'M12 3 21 20H3L12 3Z M8 16l4-8 4 8' },
  { id: 'llm', label: 'LLM', icon: 'M4 5h16v14H4z M7 9l3 3-3 3 M12 15h5' },
  { id: 'opencode', label: 'OpenCode', icon: 'M5 5h14v14H5z M9 9h6v6H9z' },
]

const paused = ref(false)
const reducedMotion = ref(false)
let motionQuery = null

function readMotionPreference() {
  reducedMotion.value = motionQuery?.matches ?? false
}

onMounted(() => {
  motionQuery = window.matchMedia('(prefers-reduced-motion: reduce)')
  motionQuery.addEventListener?.('change', readMotionPreference)
  readMotionPreference()
})

onBeforeUnmount(() => {
  motionQuery?.removeEventListener?.('change', readMotionPreference)
})
</script>
