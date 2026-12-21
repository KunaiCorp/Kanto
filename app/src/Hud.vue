<script setup lang="ts">
// HUD capsule (D12) : état, niveau micro, texte partiel ; ne prend jamais le focus (géré côté Rust)
import { computed, onMounted, onUnmounted, ref } from 'vue'
import { invoke } from '@tauri-apps/api/core'
import { listen, type UnlistenFn } from '@tauri-apps/api/event'

type BaseState = 'loading' | 'idle' | 'listening' | 'speech' | 'busy' | 'error'
type Method = 'typed' | 'clipboard' | 'admin' | 'skipped'
type HudEvent =
  | { type: 'state'; state: BaseState; detail: string | null }
  | { type: 'level'; level: number }
  | { type: 'partial'; id: number; text: string }
  | { type: 'final'; id: number; text: string; method: Method; command: string | null; latencyMs: number; inferMs: number; target: string }
  | { type: 'error'; message: string }

interface Flash { Kind: 'done' | 'admin' | 'error' | 'command'; Text: string }

const Shortcut = 'Ctrl ×2'
const CommandLabels: Record<string, string> = {
  NewLine: '↵ À la ligne', Paragraph: '¶ Nouveau paragraphe', Undo: '⌫ Phrase annulée', Stop: 'Fin de dictée'
}

const Base = ref<BaseState>('loading')
const Detail = ref<string | null>(null)
const Level = ref(0)
const Partial = ref('')
const FlashMsg = ref<Flash | null>(null)
const Bars = ref<number[]>([4, 4, 4, 4, 4])
let FlashTimer = 0
let Unlisten: UnlistenFn | null = null
const Capsule = ref<HTMLElement | null>(null)
let Observer: ResizeObserver | null = null

// D16 : le glisser est géré côté Rust (hook souris) ; il a besoin du rectangle réel de la capsule
function ReportLayout() {
  const R = Capsule.value?.getBoundingClientRect()
  if (R) invoke('hud_layout', { x: R.left, y: R.top, width: R.width, height: R.height })
}

// État affiché : un flash (inséré, admin, erreur) l'emporte quelques instants sur l'état de fond
const View = computed(() => {
  if (FlashMsg.value) return FlashMsg.value.Kind
  return Base.value
})
const Label = computed(() => {
  if (FlashMsg.value) return FlashMsg.value.Text
  switch (Base.value) {
    case 'loading': return 'Chargement des modèles…'
    case 'idle': return 'Écoute coupée'
    case 'listening': return 'À l’écoute'
    case 'speech': return 'Parole détectée'
    case 'busy': return 'Transcription…'
    case 'error': return Detail.value ?? 'Erreur'
  }
  return ''
})
const ShowPartial = computed(() => !FlashMsg.value && (Base.value === 'speech' || Base.value === 'busy') && Partial.value !== '')

function SetFlash(F: Flash, Ms: number) {
  FlashMsg.value = F
  window.clearTimeout(FlashTimer)
  FlashTimer = window.setTimeout(() => { FlashMsg.value = null }, Ms)
}

function OnEvent(E: HudEvent) {
  switch (E.type) {
    case 'state':
      Base.value = E.state
      Detail.value = E.detail
      if (E.state === 'listening' || E.state === 'idle') Partial.value = ''
      break
    case 'level':
      Level.value = E.level
      Bars.value = Bars.value.map(() => 4 + Math.round(E.level * (6 + Math.random() * 10)))
      break
    case 'partial':
      Partial.value = E.text
      break
    case 'final':
      Partial.value = ''
      if (E.method === 'admin') SetFlash({ Kind: 'admin', Text: 'Fenêtre administrateur : Ctrl+V pour coller' }, 4000)
      else if (E.command && CommandLabels[E.command]) SetFlash({ Kind: 'command', Text: CommandLabels[E.command] }, 1200)
      else if (E.method === 'typed' || E.method === 'clipboard') SetFlash({ Kind: 'done', Text: 'Inséré' }, 900)
      break
    case 'error':
      SetFlash({ Kind: 'error', Text: E.message }, 5000)
      break
  }
}

onMounted(async () => {
  Unlisten = await listen<HudEvent>('hud', (Ev) => OnEvent(Ev.payload))
  if (Capsule.value) { Observer = new ResizeObserver(ReportLayout); Observer.observe(Capsule.value) }
  ReportLayout()
})
onUnmounted(() => { Unlisten?.(); Observer?.disconnect() })
</script>

<template>
  <div ref="Capsule" class="capsule" :class="'v-' + View">
    <span class="orb" :class="{ pulse: View === 'listening' }">
      <span v-if="View === 'busy' || View === 'loading'" class="spin" />
      <svg v-else-if="View === 'done'" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"><path d="M3 8.5l3 3 7-7" /></svg>
      <svg v-else-if="View === 'admin'" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round"><path d="M8 2 1.5 13.5h13z" /><path d="M8 6.5v3.5M8 12v.01" /></svg>
      <svg v-else viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round"><rect x="5.5" y="1.5" width="5" height="8.5" rx="2.5" /><path d="M3 7.5a5 5 0 0 0 10 0M8 12.5v2" /><path v-if="View === 'idle' || View === 'error'" d="M2 2l12 12" /></svg>
    </span>
    <span class="lbl">{{ Label }}</span>
    <span v-if="View === 'speech'" class="bars"><b v-for="(H, I) in Bars" :key="I" :style="{ height: H + 'px' }" /></span>
    <span v-if="ShowPartial" class="txt"><span>{{ Partial }}</span></span>
    <span class="end"><kbd>{{ Shortcut }}</kbd></span>
  </div>
</template>

<style scoped>
.capsule {
  display: flex; align-items: center; gap: 12px; height: 44px; max-width: 620px; box-sizing: border-box;
  margin-bottom: 8px; padding: 0 12px 0 7px;
  background: var(--surf); border: 1px solid var(--stroke); border-radius: 22px; box-shadow: var(--shadow);
}
.orb { width: 30px; height: 30px; border-radius: 50%; display: grid; place-items: center; flex: none; }
.orb svg { width: 16px; height: 16px; }
.lbl { font-weight: 600; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
/* texte partiel : la fin reste visible (direction rtl sur le conteneur) */
.txt { color: var(--ink2); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; direction: rtl; text-align: left; max-width: 360px; min-width: 0; }
.txt span { direction: ltr; unicode-bidi: plaintext; }
.end { margin-left: auto; padding-left: 4px; }
kbd { font: 12px var(--font); color: var(--ink2); border: 1px solid var(--stroke2); border-bottom-width: 2px; border-radius: 4px; padding: 0 5px; white-space: nowrap; }
.bars { display: flex; align-items: center; gap: 2px; height: 18px; flex: none; }
.bars b { display: block; width: 3px; border-radius: 2px; background: var(--accent); transition: height .09s; }

.v-listening .orb, .v-speech .orb, .v-busy .orb, .v-loading .orb, .v-command .orb { background: var(--accentSoft); color: var(--accent); }
.v-listening .lbl, .v-speech .lbl, .v-busy .lbl, .v-command .lbl { color: var(--accent); }
.v-idle .orb { background: var(--stroke); color: var(--ink3); } .v-idle .lbl { color: var(--ink3); }
.v-done .orb { background: var(--okSoft); color: var(--ok); } .v-done .lbl { color: var(--ok); }
.v-admin .orb { background: var(--warnSoft); color: var(--warn); } .v-admin .lbl { color: var(--warn); }
.v-error .orb { background: var(--errSoft); color: var(--err); } .v-error .lbl { color: var(--err); }

.spin { width: 14px; height: 14px; border-radius: 50%; border: 2px solid var(--accentSoft); border-top-color: var(--accent); animation: sp .8s linear infinite; }
@keyframes sp { to { transform: rotate(360deg); } }
.pulse { animation: pl 1.6s ease-in-out infinite; }
@keyframes pl { 50% { opacity: .45; } }
@media (prefers-reduced-motion: reduce) { .spin, .pulse { animation: none; } }
</style>
