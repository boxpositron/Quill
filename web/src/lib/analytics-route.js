// @vercel/analytics/vue reads the current page through vue-router's useRoute().
// This is a static two-page Vite build with no client router, so provide a
// minimal reactive route for the current page. The Analytics component then
// sends one explicit pageview and turns off the script's auto-tracking.
import { reactive } from 'vue'
import { routeLocationKey } from 'vue-router'

export function provideAnalyticsRoute(app) {
  const path = window.location.pathname
  app.provide(routeLocationKey, reactive({
    path,
    fullPath: `${path}${window.location.search}${window.location.hash}`,
    params: {},
    query: {},
    hash: window.location.hash,
  }))
}
