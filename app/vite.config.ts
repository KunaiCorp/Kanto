import { defineConfig } from 'vite'
import vue from '@vitejs/plugin-vue'

// Port fixe attendu par tauri.conf.json (devUrl)
export default defineConfig({
  plugins: [vue()],
  clearScreen: false,
  server: { port: 1420, strictPort: true },
  build: { target: 'es2022', outDir: 'dist' }
})
