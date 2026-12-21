import { createApp } from 'vue'
import { getCurrentWindow } from '@tauri-apps/api/window'
import Hud from './Hud.vue'
import Settings from './Settings.vue'
import './style.css'

// Un seul bundle pour les deux fenêtres : le libellé Tauri choisit la vue
const Label = getCurrentWindow().label
document.documentElement.dataset.window = Label
createApp(Label === 'settings' ? Settings : Hud).mount('#app')
