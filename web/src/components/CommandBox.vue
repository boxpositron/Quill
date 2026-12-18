<template>
  <div class="command-box">
    <div class="command-head">
      <span class="command-label"><SiteIcon name="mingcute-terminal-line" :size="14" /> {{ label }}</span>
      <button class="copy-btn" type="button" @click="copyCommands">
        <SiteIcon :name="copied ? 'mingcute-check-line' : 'mingcute-copy-line'" :size="13" />
        {{ copied ? 'Copied' : 'Copy' }}
      </button>
    </div>
    <pre :aria-label="ariaLabel" tabindex="0"><code><span v-for="(line, index) in lines" :key="index" class="cmd-line">{{ line }}</span></code></pre>
    <p class="copy-status" role="status" aria-live="polite">{{ copyStatus }}</p>
  </div>
</template>

<script setup>
import { onBeforeUnmount, ref } from 'vue'
import SiteIcon from './SiteIcon.vue'

const props = defineProps({
  label: { type: String, default: 'Terminal' },
  lines: { type: Array, required: true },
  ariaLabel: { type: String, default: 'Terminal commands' },
})

const copied = ref(false)
const copyStatus = ref('')
let copyTimer = 0

function fallbackCopy(text) {
  const area = document.createElement('textarea')
  area.value = text
  area.setAttribute('readonly', '')
  area.style.position = 'fixed'
  area.style.top = '0'
  area.style.left = '-9999px'
  area.style.opacity = '0'
  document.body.appendChild(area)
  area.focus()
  area.select()
  let ok = false
  try { ok = document.execCommand('copy') } catch { ok = false }
  area.remove()
  return ok
}

async function copyCommands() {
  const text = props.lines.join('\n')
  let ok = false
  if (navigator.clipboard && window.isSecureContext) {
    try {
      await navigator.clipboard.writeText(text)
      ok = true
    } catch { ok = false }
  }
  if (!ok) ok = fallbackCopy(text)
  window.clearTimeout(copyTimer)
  if (ok) {
    copied.value = true
    copyStatus.value = 'Commands copied to the clipboard.'
    copyTimer = window.setTimeout(() => {
      copied.value = false
      copyStatus.value = ''
    }, 2600)
  } else {
    copyStatus.value = 'Clipboard access is unavailable here. Select the commands in the box and copy them manually.'
  }
}

onBeforeUnmount(() => window.clearTimeout(copyTimer))
</script>
