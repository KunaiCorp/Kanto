import { defineConfig } from 'vite'
import vue from '@vitejs/plugin-vue'

// Fixed port expected by tauri.conf.json (devUrl)
export default defineConfig({
  plugins: [vue()],
  clearScreen: false,
  server: { port: 1420, strictPort: true },
  // no image inlined as data: URL: the app's CSP blocks them
  build: { target: 'es2022', outDir: 'dist', assetsInlineLimit: 0 }
})
