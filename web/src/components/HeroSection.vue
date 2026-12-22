<template>
  <section class="hero" id="product" aria-labelledby="hero-title">
    <aside class="announce" aria-label="Announcement">
      <span class="announce-tag">Open source</span>
      <span class="announce-text">
        MIT licensed. No account needed to write.
        <a class="announce-link" href="https://github.com/mars-shal/Quill#readme" target="_blank" rel="noreferrer">
          Read the README <span aria-hidden="true">-&gt;</span>
        </a>
      </span>
    </aside>

    <div class="hero-copy">
      <h1 id="hero-title">The page is the point.</h1>
      <p class="hero-lede">
        kahku is a desktop editor for long-form writing, with AI inside the draft instead of in a separate chat window. Local-first, open source under MIT.
      </p>
      <div class="hero-actions">
        <a class="btn btn-light" href="/download">Get kahku <SiteIcon name="mingcute-download-line" :size="15" /></a>
        <a class="hero-link" href="#inside">See what is inside <span aria-hidden="true">↓</span></a>
      </div>
      <p class="hero-note">Documents, settings, and keys stay on your machine.</p>
    </div>

    <HeroProduct />
  </section>
</template>

<script setup>
import HeroProduct from './HeroProduct.vue'
import SiteIcon from './SiteIcon.vue'
</script>
