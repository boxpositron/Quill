import { createApp } from 'vue'
import DownloadPage from './components/DownloadPage.vue'
import { provideAnalyticsRoute } from './lib/analytics-route.js'
import './styles.css'

const app = createApp(DownloadPage)
provideAnalyticsRoute(app)
app.mount('#app')
