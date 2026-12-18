<template>
  <span
    v-if="svg"
    class="site-icon"
    :class="`site-icon--${name}`"
    :style="iconStyle"
    aria-hidden="true"
    v-html="svg"
  />
</template>

<script setup>
import { computed } from 'vue'
import { iconSvg } from '../lib/icons.js'

const props = defineProps({
  name: { type: String, required: true },
  size: { type: [Number, String], default: 16 },
})

const svg = computed(() => iconSvg(props.name))
const iconStyle = computed(() => ({
  '--icon-size': typeof props.size === 'number' ? `${props.size}px` : props.size,
}))
</script>
