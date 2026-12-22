<template>
  <header class="site-header" :class="{ 'is-scrolled': scrolled, 'is-open': menuOpen }">
    <div class="header-inner">
      <a class="header-logo" :href="isHome ? '#top' : '/'" aria-label="kahku, back to top">
        <img src="/assets/brand/kahku-horizontal-inverse.svg" alt="" width="657" height="239">
      </a>

      <nav class="header-nav" aria-label="Primary">
        <a
          v-for="link in links"
          :key="link.id"
          :href="link.href"
          :class="{ 'is-active': isLinkActive(link) }"
          :aria-current="ariaCurrent(link)"
        >{{ link.label }}</a>
      </nav>

      <div class="header-side">
        <a
          class="header-icon header-github"
          href="https://github.com/mars-shal/Quill"
          target="_blank"
          rel="noreferrer"
          aria-label="kahku on GitHub (opens in a new tab)"
        >
          <svg class="icon-github" viewBox="0 0 16 16" aria-hidden="true">
            <path d="M8 0C3.58 0 0 3.58 0 8c0 3.54 2.29 6.53 5.47 7.59.4.07.55-.17.55-.38 0-.19-.01-.82-.01-1.49-2.01.37-2.53-.49-2.69-.94-.09-.23-.48-.94-.82-1.13-.28-.15-.68-.52-.01-.53.63-.01 1.08.58 1.23.82.72 1.21 1.87.87 2.33.66.07-.52.28-.87.51-1.07-1.78-.2-3.64-.89-3.64-3.95 0-.87.31-1.59.82-2.15-.08-.2-.36-1.02.08-2.12 0 0 .67-.21 2.2.82.64-.18 1.32-.27 2-.27.68 0 1.36.09 2 .27 1.53-1.04 2.2-.82 2.2-.82.44 1.1.16 1.92.08 2.12.51.56.82 1.27.82 2.15 0 3.07-1.87 3.75-3.65 3.95.29.25.54.73.54 1.48 0 1.07-.01 1.93-.01 2.2 0 .21.15.46.55.38A7.995 7.995 0 0 0 16 8c0-4.42-3.58-8-8-8Z" />
          </svg>
        </a>

        <div class="header-actions">
          <a class="pill pill-ghost" :href="isHome ? '/download#source' : '#source'">Build from source</a>
          <a class="pill pill-solid" :href="isHome ? '/download' : '#downloads'">
            Get kahku
            <svg viewBox="0 0 16 16" aria-hidden="true"><path d="M3.5 8h9M8.5 4l4 4-4 4" /></svg>
          </a>
        </div>
      </div>

      <div class="header-mobile">
        <a
          class="header-icon"
          href="https://github.com/mars-shal/Quill"
          target="_blank"
          rel="noreferrer"
          aria-label="kahku on GitHub (opens in a new tab)"
        >
          <svg class="icon-github" viewBox="0 0 16 16" aria-hidden="true">
            <path d="M8 0C3.58 0 0 3.58 0 8c0 3.54 2.29 6.53 5.47 7.59.4.07.55-.17.55-.38 0-.19-.01-.82-.01-1.49-2.01.37-2.53-.49-2.69-.94-.09-.23-.48-.94-.82-1.13-.28-.15-.68-.52-.01-.53.63-.01 1.08.58 1.23.82.72 1.21 1.87.87 2.33.66.07-.52.28-.87.51-1.07-1.78-.2-3.64-.89-3.64-3.95 0-.87.31-1.59.82-2.15-.08-.2-.36-1.02.08-2.12 0 0 .67-.21 2.2.82.64-.18 1.32-.27 2-.27.68 0 1.36.09 2 .27 1.53-1.04 2.2-.82 2.2-.82.44 1.1.16 1.92.08 2.12.51.56.82 1.27.82 2.15 0 3.07-1.87 3.75-3.65 3.95.29.25.54.73.54 1.48 0 1.07-.01 1.93-.01 2.2 0 .21.15.46.55.38A7.995 7.995 0 0 0 16 8c0-4.42-3.58-8-8-8Z" />
          </svg>
        </a>
        <button
          ref="menuButton"
          class="header-icon menu-toggle"
          type="button"
          :aria-expanded="menuOpen"
          aria-controls="mobile-menu"
          :aria-label="menuOpen ? 'Close menu' : 'Open menu'"
          @click="menuOpen = !menuOpen"
        >
          <svg v-if="!menuOpen" class="icon-panel" viewBox="0 0 20 20" aria-hidden="true">
            <rect x="2.75" y="3.75" width="14.5" height="12.5" rx="3" />
            <path d="M7.75 3.75v12.5" />
          </svg>
          <svg v-else class="icon-close" viewBox="0 0 20 20" aria-hidden="true">
            <path d="M5 5l10 10M15 5L5 15" />
          </svg>
        </button>
      </div>
    </div>
  </header>

  <Transition name="drawer">
    <div v-show="menuOpen" id="mobile-menu" class="mobile-menu">
      <nav class="mobile-nav" aria-label="Mobile">
        <a
          v-for="link in links"
          :key="link.id"
          :href="link.href"
          :aria-current="link.page && !isHome ? 'page' : undefined"
          @click="closeMenu"
        >{{ link.label }}</a>
      </nav>
      <div class="mobile-menu-foot">
        <a class="mobile-menu-link" :href="isHome ? '/download' : '#downloads'" @click="closeMenu">
          Get kahku
          <svg viewBox="0 0 16 16" aria-hidden="true"><path d="M3.5 8h9M8.5 4l4 4-4 4" /></svg>
        </a>
        <a class="mobile-menu-link" :href="isHome ? '/download#source' : '#source'" @click="closeMenu">
          Build from source
          <svg viewBox="0 0 16 16" aria-hidden="true"><path d="M3.5 8h9M8.5 4l4 4-4 4" /></svg>
        </a>
        <a
          class="mobile-menu-link is-muted"
          href="https://github.com/mars-shal/Quill"
          target="_blank"
          rel="noreferrer"
          @click="closeMenu"
        >
          GitHub
          <svg viewBox="0 0 16 16" aria-hidden="true"><path d="M5 11l6-6M6 5h5v5" /></svg>
          <span class="sr-only">(opens in a new tab)</span>
        </a>
      </div>
      <p class="mobile-menu-meta">© 2026 kahku contributors · MIT licensed</p>
    </div>
  </Transition>
</template>

<script setup>
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue'

const props = defineProps({
  page: { type: String, default: 'home' },
})

const isHome = computed(() => props.page === 'home')
const links = computed(() => [
  { id: 'inside', label: 'Inside', href: isHome.value ? '#inside' : '/#inside' },
  { id: 'setup', label: 'Setup', href: isHome.value ? '#setup' : '/#setup' },
  { id: 'local-first', label: 'Local-first', href: isHome.value ? '#local-first' : '/#local-first' },
  { id: 'faq', label: 'FAQ', href: isHome.value ? '#faq' : '/#faq' },
  { id: 'download', label: 'Download', href: isHome.value ? '/download' : '#downloads', page: true },
])

const menuOpen = ref(false)
const scrolled = ref(false)
const active = ref('')
const menuButton = ref(null)
let observer = null
let desktopQuery = null

function isLinkActive(link) {
  if (link.page) return !isHome.value
  return isHome.value && active.value === link.id
}

function ariaCurrent(link) {
  if (link.page) return isHome.value ? undefined : 'page'
  return active.value === link.id ? 'location' : undefined
}

function closeMenu() {
  menuOpen.value = false
}

function onScroll() {
  scrolled.value = window.scrollY > 12
}

function closeOnDesktop(event) {
  if (event.matches) menuOpen.value = false
}

function onKeydown(event) {
  if (event.key === 'Escape' && menuOpen.value) {
    menuOpen.value = false
    menuButton.value?.focus?.()
  }
}

watch(menuOpen, (open) => {
  document.body.classList.toggle('menu-open', open)
})

onMounted(() => {
  onScroll()
  window.addEventListener('scroll', onScroll, { passive: true })

  desktopQuery = window.matchMedia('(min-width: 901px)')
  desktopQuery.addEventListener?.('change', closeOnDesktop)
  window.addEventListener('keydown', onKeydown)

  if (isHome.value && 'IntersectionObserver' in window) {
    const sections = links.value
      .filter((link) => !link.page)
      .map((link) => document.getElementById(link.id))
      .filter(Boolean)
    observer = new IntersectionObserver(
      (entries) => {
        for (const entry of entries) {
          if (entry.isIntersecting) active.value = entry.target.id
        }
      },
      { rootMargin: '-28% 0px -62% 0px', threshold: 0 },
    )
    sections.forEach((section) => observer.observe(section))
  }
})

onBeforeUnmount(() => {
  window.removeEventListener('scroll', onScroll)
  desktopQuery?.removeEventListener?.('change', closeOnDesktop)
  window.removeEventListener('keydown', onKeydown)
  document.body.classList.remove('menu-open')
  observer?.disconnect()
})
</script>
