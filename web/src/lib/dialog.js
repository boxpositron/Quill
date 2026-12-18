import { ref } from 'vue'

export const getDialogOpen = ref(false)

export function openGetDialog() {
  getDialogOpen.value = true
}

export function closeGetDialog() {
  getDialogOpen.value = false
}
