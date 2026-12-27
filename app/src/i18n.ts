// Interface language (D39): the effective language comes from the application (setting, else Windows)
import { ref } from 'vue'
import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'

export const Lang = ref<'fr' | 'en'>('fr')

/** Text in the current language; reactive in templates and computed values */
export const T = (Fr: string, En: string) => Lang.value === 'en' ? En : Fr

function Apply(Code: string) {
  Lang.value = Code === 'en' ? 'en' : 'fr'
  document.documentElement.lang = Lang.value
}

export async function RefreshLang() { Apply(await invoke<string>('ui_language')) }

export async function InitLang() {
  await listen<string>('lang', (Ev) => Apply(Ev.payload))
  await RefreshLang()
}
