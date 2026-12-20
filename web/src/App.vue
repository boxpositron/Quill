<template>
  <div class="site-root" id="top">
    <div class="hero-backdrop" aria-hidden="true"></div>
    <a class="skip-link" href="#main">Skip to content</a>
    <SiteHeader />
    <div class="site-main">
      <main id="main" class="content">
        <HeroSection />
        <AgentStrip />
        <InsideSection />
        <SetupSection />
        <OpenSourceSection />
        <FaqSection />
      </main>
      <SiteFooter />
      <GetKahkuDialog />
      <Analytics />
    </div>
  </div>
</template>

<script setup>
import { Analytics } from '@vercel/analytics/vue'
import SiteHeader from './components/SiteHeader.vue'
import HeroSection from './components/HeroSection.vue'
import AgentStrip from './components/AgentStrip.vue'
import InsideSection from './components/InsideSection.vue'
import SetupSection from './components/SetupSection.vue'
import OpenSourceSection from './components/OpenSourceSection.vue'
import FaqSection from './components/FaqSection.vue'
import SiteFooter from './components/SiteFooter.vue'
import GetKahkuDialog from './components/GetKahkuDialog.vue'
</script>
