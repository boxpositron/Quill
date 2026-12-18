import { fileURLToPath, URL } from 'node:url'
import { defineConfig } from 'vite'
import vue from '@vitejs/plugin-vue'

const entry = (path) => fileURLToPath(new URL(path, import.meta.url))

function cleanDownloadRoute() {
  const rewrite = (req, _res, next) => {
    if (req.url) {
      const [path, query] = req.url.split('?')
      if (path === '/download' || path === '/download/') {
        req.url = `/download.html${query ? `?${query}` : ''}`
      }
    }
    next()
  }

  return {
    name: 'quill-clean-download-route',
    configureServer(server) {
      server.middlewares.use(rewrite)
    },
    configurePreviewServer(server) {
      server.middlewares.use(rewrite)
    },
  }
}

export default defineConfig({
  plugins: [vue(), cleanDownloadRoute()],
  build: {
    rollupOptions: {
      input: {
        main: entry('./index.html'),
        download: entry('./download.html'),
      },
    },
  },
  server: {
    host: '0.0.0.0',
    port: 5173,
  },
  preview: {
    host: '0.0.0.0',
    port: 4173,
  },
})
