import { createApp } from 'vue'
import { getCurrentWindow } from '@tauri-apps/api/window'
import Hud from './Hud.vue'
import Settings from './Settings.vue'
import './style.css'
import { InitLang } from './i18n'

// A single bundle for both windows: the Tauri label picks the view
const Label = getCurrentWindow().label
document.documentElement.dataset.window = Label
InitLang().finally(() => createApp(Label === 'settings' ? Settings : Hud).mount('#app'))
