<template>
  <figure class="hero-product" aria-label="Interactive Quill product film">
    <div class="film-frame" @click="toggleFilm">
      <div class="film-viewport">
        <video
          ref="video"
          class="film-video"
          muted
          loop
          playsinline
          preload="metadata"
          poster="/assets/images/quill-editor.webp"
          width="1600"
          height="900"
          tabindex="-1"
          aria-label="Product film: opening a draft from the Quill library, jumping to a section in the editor, and opening the export dialog."
          @play="onPlay"
          @pause="onPause"
          @timeupdate="syncTime"
          @loadedmetadata="syncTime"
        >
          <source src="/assets/video/quill-product-film.webm" type="video/webm">
          <source src="/assets/video/quill-product-film.mp4" type="video/mp4">
        </video>
      </div>

      <button
        class="film-toggle"
        type="button"
        :aria-label="playing ? 'Pause product film' : 'Play product film'"
        @click.stop="toggleFilm"
      >
        <svg v-if="playing" viewBox="0 0 12 12" aria-hidden="true">
          <rect x="1.5" y="1" width="3.2" height="10" rx="0.8" />
          <rect x="7.3" y="1" width="3.2" height="10" rx="0.8" />
        </svg>
        <svg v-else viewBox="0 0 12 12" aria-hidden="true">
          <path d="M2.2 1.35 10.8 6l-8.6 4.65V1.35Z" />
        </svg>
        <span>{{ playing ? 'Pause film' : 'Play film' }}</span>
      </button>

      <div class="film-controls">
        <div class="film-track" aria-hidden="true">
          <span class="film-progress" :style="{ transform: `scaleX(${progress})` }"></span>
        </div>
        <span class="film-time" aria-hidden="true">{{ timeLabel }} / {{ durationLabel }}</span>
      </div>
    </div>

    <figcaption class="film-caption">
      <span>Library, editor, File menu, and export, recorded in the desktop app with development sample drafts.</span>
      <span class="film-caption-meta">Actual app capture · Silent loop, {{ durationLabel }}</span>
    </figcaption>
  </figure>
</template>

<script setup>
import { computed, onBeforeUnmount, onMounted, ref } from 'vue'

const video = ref(null)
const playing = ref(false)
const progress = ref(0)
const currentTime = ref(0)
const duration = ref(17)
const inView = ref(false)
const userPaused = ref(false)
const autoPlayAllowed = ref(true)

let observer = null
let motionQuery = null

function formatTime(seconds) {
  const safe = Number.isFinite(seconds) ? Math.max(0, seconds) : 0
  const minutes = Math.floor(safe / 60)
  const rest = Math.floor(safe % 60)
  return `${minutes}:${String(rest).padStart(2, '0')}`
}

const durationLabel = computed(() => formatTime(Math.round(duration.value)))
const timeLabel = computed(() => formatTime(Math.min(Math.floor(currentTime.value), Math.round(duration.value))))

function syncTime() {
  const el = video.value
  if (!el) return
  currentTime.value = el.currentTime || 0
  if (Number.isFinite(el.duration) && el.duration > 0) {
    duration.value = el.duration
    progress.value = Math.min(1, el.currentTime / el.duration)
  } else {
    progress.value = 0
  }
}

function onPlay() {
  playing.value = true
}

function onPause() {
  playing.value = false
}

function attemptPlay() {
  const el = video.value
  if (!el) return
  const attempt = el.play()
  if (attempt?.catch) attempt.catch(() => { playing.value = false })
}

// Autoplay only while the film is on screen, the tab is visible, and the
// visitor has not asked for reduced motion or Save-Data. An explicit Play
// always works; scrolling away still stops the film.
function syncPlayback() {
  const el = video.value
  if (!el) return
  const shouldPlay = inView.value && autoPlayAllowed.value && !userPaused.value && !document.hidden
  if (shouldPlay) {
    if (el.paused) attemptPlay()
  } else if (!el.paused) {
    el.pause()
  }
}

function toggleFilm() {
  const el = video.value
  if (!el) return
  if (el.paused) {
    userPaused.value = false
    attemptPlay()
  } else {
    userPaused.value = true
    el.pause()
  }
}

function readMotionPreference() {
  const reduce = motionQuery?.matches ?? false
  const connection = navigator.connection || navigator.mozConnection || navigator.webkitConnection
  autoPlayAllowed.value = !reduce && !connection?.saveData
  syncPlayback()
}

function onVisibilityChange() {
  syncPlayback()
}

onMounted(() => {
  motionQuery = window.matchMedia('(prefers-reduced-motion: reduce)')
  motionQuery.addEventListener?.('change', readMotionPreference)
  readMotionPreference()
  document.addEventListener('visibilitychange', onVisibilityChange)

  if ('IntersectionObserver' in window) {
    observer = new IntersectionObserver(
      (entries) => {
        inView.value = entries.some((entry) => entry.isIntersecting)
        syncPlayback()
      },
      { threshold: 0.35 },
    )
    observer.observe(video.value)
  } else {
    inView.value = true
    syncPlayback()
  }
})

onBeforeUnmount(() => {
  observer?.disconnect()
  motionQuery?.removeEventListener?.('change', readMotionPreference)
  document.removeEventListener('visibilitychange', onVisibilityChange)
})
</script>
