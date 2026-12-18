import { createApp } from 'vue'
import App from './App.vue'
import { provideAnalyticsRoute } from './lib/analytics-route.js'
import './styles.css'

const app = createApp(App)
provideAnalyticsRoute(app)
app.mount('#app')
