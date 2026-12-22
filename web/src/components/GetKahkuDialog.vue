<template>
  <dialog
    ref="dialog"
    class="get-dialog"
    aria-labelledby="get-dialog-title"
    @close="handleClose"
    @click="handleBackdrop"
    @cancel="handleCancel"
  >
    <div class="dialog-panel">
      <div class="dialog-head">
        <div>
          <p class="dialog-kicker">Build &amp; run</p>
          <h2 id="get-dialog-title">Get kahku running.</h2>
        </div>
        <button class="icon-btn" type="button" aria-label="Close dialog" @click="closeGetDialog">
          <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M6 6l12 12M18 6L6 18" /></svg>
        </button>
      </div>

      <p class="dialog-lead">kahku is an open-source desktop app. Prebuilt Linux and Windows packages are on the download page — these are the real build steps from the project README.</p>

      <div class="dialog-grid">
        <div>
          <h3>What you need</h3>
          <ul class="requirement-list">
            <li>Node.js 20+ and npm</li>
            <li>Rust 1.88+ via rustup</li>
            <li>uv for the Python pipeline sidecar</li>
            <li>Linux only: <code>libwebkit2gtk-4.1-dev</code>, <code>libayatana-appindicator3-dev</code>, <code>librsvg2-dev</code></li>
          </ul>
          <p class="dialog-note">This starts Vite, compiles the Rust core, and opens the kahku desktop window.</p>
        </div>

        <div>
          <h3>Build from source</h3>
          <div class="command-box">
            <div class="command-head">
              <span>Terminal</span>
              <button class="copy-btn" type="button" @click="copyCommands">{{ copied ? 'Copied' : 'Copy commands' }}</button>
            </div>
            <pre tabindex="0" aria-label="Build commands"><code><span class="cmd-line">uv sync</span>
<span class="cmd-line">cd gui</span>
<span class="cmd-line">npm install</span>
<span class="cmd-line">npm run tauri:dev</span></code></pre>
          </div>
          <p class="copy-status" role="status" aria-live="polite">{{ copyStatus }}</p>
          <p class="dialog-note">Browser-only preview of the desktop UI: <code>cd gui &amp;&amp; npm run dev</code></p>
        </div>
      </div>

      <div class="dialog-foot">
        <button class="btn btn-light" type="button" @click="closeGetDialog">Back to the site</button>
        <div class="dialog-links">
          <a class="text-link" href="/download" @click="closeGetDialog">Download kahku <span aria-hidden="true">→</span></a>
          <a class="text-link" href="https://github.com/mars-shal/Quill" target="_blank" rel="noreferrer">Open GitHub <span aria-hidden="true">→</span></a>
          <a class="text-link" href="https://github.com/mars-shal/Quill#readme" target="_blank" rel="noreferrer">Read the README <span aria-hidden="true">→</span></a>
        </div>
      </div>
    </div>
  </dialog>
</template>

<script setup>
import { nextTick, ref, watch } from 'vue'
import { closeGetDialog, getDialogOpen } from '../lib/dialog.js'

const dialog = ref(null)
const copied = ref(false)
const copyStatus = ref('')
let copyTimer = 0
let lastTrigger = null

function resetCopy() {
  window.clearTimeout(copyTimer)
  copied.value = false
  copyStatus.value = ''
}

function handleClose() {
  document.body.classList.remove('dialog-open')
  resetCopy()
  closeGetDialog()
  const target = lastTrigger
  lastTrigger = null
  if (target && document.contains(target)) {
    window.requestAnimationFrame(() => target.focus?.({ preventScroll: true }))
  }
}

function handleCancel(event) {
  event.preventDefault()
  closeGetDialog()
}

function handleBackdrop(event) {
  const el = dialog.value
  if (!el || event.target !== el) return
  const rect = el.getBoundingClientRect()
  const inside = event.clientX >= rect.left && event.clientX <= rect.right && event.clientY >= rect.top && event.clientY <= rect.bottom
  if (!inside) closeGetDialog()
}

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
  const el = dialog.value
  if (!el) return
  const text = [...el.querySelectorAll('.cmd-line')].map((line) => line.textContent.trim()).join('\n')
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
    copyStatus.value = 'Build commands copied to the clipboard.'
    copyTimer = window.setTimeout(() => {
      copied.value = false
      copyStatus.value = ''
    }, 2600)
  } else {
    copyStatus.value = 'Clipboard access is unavailable here. Select the commands in the box and copy them manually.'
  }
}

watch(getDialogOpen, async (open) => {
  const el = dialog.value
  if (!el) return
  if (open) {
    lastTrigger = document.activeElement
    resetCopy()
    document.body.classList.add('dialog-open')
    if (typeof el.showModal === 'function') {
      if (!el.open) el.showModal()
    } else {
      el.setAttribute('open', '')
      el.setAttribute('role', 'dialog')
      el.setAttribute('aria-modal', 'true')
    }
    await nextTick()
    el.querySelector('.icon-btn')?.focus({ preventScroll: true })
  } else {
    if (typeof el.close === 'function' && el.open) {
      el.close()
    } else {
      el.removeAttribute('open')
      document.body.classList.remove('dialog-open')
      resetCopy()
    }
  }
})
</script>
