<script setup lang="ts">
// Capsule HUD (D12): state, mic level, partial text; never takes focus (handled on the Rust side)
import { computed, onMounted, onUnmounted, ref } from 'vue'
import { invoke } from '@tauri-apps/api/core'
import { listen, type UnlistenFn } from '@tauri-apps/api/event'
import { T } from './i18n'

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
const CommandLabel = (C: string) => (({
  NewLine: T('↵ À la ligne', '↵ New line'), Paragraph: T('¶ Nouveau paragraphe', '¶ New paragraph'),
  Undo: T('⌫ Phrase annulée', '⌫ Sentence deleted'), Stop: T('Fin de dictée', 'Dictation ended'),
  Enter: T('↵ Entrée', '↵ Enter'), Block: T('Bloc de texte inséré', 'Text block inserted')
}) as Record<string, string>)[C]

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

// D16: dragging is handled on the Rust side (mouse hook); it needs the capsule's actual rectangle
function ReportLayout() {
  const R = Capsule.value?.getBoundingClientRect()
  if (R) invoke('hud_layout', { x: R.left, y: R.top, width: R.width, height: R.height })
}

// Displayed state: a flash (inserted, admin, error) briefly overrides the background state
const View = computed(() => {
  if (FlashMsg.value) return FlashMsg.value.Kind
  return Base.value
})
const Label = computed(() => {
  if (FlashMsg.value) return FlashMsg.value.Text
  switch (Base.value) {
    case 'loading': return T('Chargement des modèles…', 'Loading models…')
    case 'idle': return T('Écoute coupée', 'Not listening')
    case 'listening': return T('À l’écoute', 'Listening')
    case 'speech': return T('Parole détectée', 'Speech detected')
    case 'busy': return T('Transcription…', 'Transcribing…')
    case 'error': return Detail.value ?? T('Erreur', 'Error')
  }
  return ''
})
const ShowPartial = computed(() => !FlashMsg.value && (Base.value === 'speech' || Base.value === 'busy') && Partial.value !== '')

function SetFlash(F: Flash, Ms: number) {
  FlashMsg.value = F
  window.clearTimeout(FlashTimer)
  FlashTimer = window.setTimeout(() => { FlashMsg.value = null; UpdatePresence(0) }, Ms)
}

// Presence: the capsule fades out just before Rust hides the window (1.2 s after stopping,
// or at the end of a flash when listening is off) and fades back in at the next state
const Present = ref(true)
let GoneTimer = 0
function UpdatePresence(DelayMs: number) {
  window.clearTimeout(GoneTimer)
  if (Base.value !== 'idle' || FlashMsg.value) { Present.value = true; return }
  GoneTimer = window.setTimeout(() => { Present.value = false }, DelayMs)
}

// Animated widths: the capsule has no width of its own, it hugs its content on every frame. The label
// and partial text animate their width (measured on a canvas): the orb stays stuck to the
// left edge and the shortcut to the right edge, everything moves together.
const Ctx = document.createElement('canvas').getContext('2d')
const Family = ref('sans-serif')
function TextWidth(Text: string, Weight: number): number {
  if (!Ctx) return 0
  Ctx.font = `${Weight} 13px ${Family.value}`
  return Math.ceil(Ctx.measureText(Text).width) + 1
}
const LabelW = computed(() => Math.min(TextWidth(Label.value, 600), 420))
const TxtW = computed(() => Math.min(TextWidth(Partial.value, 400), 360))

// bars and partial text: space opens and closes from their actual width
function GrowEnter(El: Element) {
  const E = El as HTMLElement
  const W = E.offsetWidth
  E.style.maxWidth = '0px'; E.style.marginLeft = '-12px'
  void E.offsetWidth
  E.style.maxWidth = W + 'px'; E.style.marginLeft = '0px'
}
function GrowAfterEnter(El: Element) { const E = El as HTMLElement; E.style.maxWidth = ''; E.style.marginLeft = '' }
function GrowLeave(El: Element) {
  const E = El as HTMLElement
  E.style.maxWidth = E.offsetWidth + 'px'
  void E.offsetWidth
  E.style.maxWidth = '0px'; E.style.marginLeft = '-12px'
}

// orb icon (cross-fade between two icons)
const Icon = computed(() => {
  const V = View.value
  if (V === 'busy' || V === 'loading') return 'spin'
  if (V === 'done' || V === 'admin') return V
  return V === 'idle' || V === 'error' ? 'micoff' : 'mic'
})

function OnEvent(E: HudEvent) {
  OnEventCore(E)
  if (E.type !== 'level' && E.type !== 'partial') UpdatePresence(900)
}

function OnEventCore(E: HudEvent) {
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
      if (E.method === 'admin') SetFlash({ Kind: 'admin', Text: T('Fenêtre administrateur : Ctrl+V pour coller', 'Administrator window: press Ctrl+V to paste') }, 4000)
      else if (E.command && CommandLabel(E.command)) SetFlash({ Kind: 'command', Text: CommandLabel(E.command)! }, 1200)
      else if (E.method === 'typed' || E.method === 'clipboard') SetFlash({ Kind: 'done', Text: T('Inséré', 'Inserted') }, 900)
      break
    case 'error':
      SetFlash({ Kind: 'error', Text: E.message }, 5000)
      break
  }
}

onMounted(async () => {
  Family.value = getComputedStyle(document.body).fontFamily
  Unlisten = await listen<HudEvent>('hud', (Ev) => OnEvent(Ev.payload))
  if (Capsule.value) { Observer = new ResizeObserver(ReportLayout); Observer.observe(Capsule.value) }
  ReportLayout()
})
onUnmounted(() => { Unlisten?.(); Observer?.disconnect() })
</script>

<template>
  <div ref="Capsule" class="capsule" :class="['v-' + View, { gone: !Present }]">
    <span class="orb" :class="{ pulse: View === 'listening' }">
      <Transition name="icon">
        <span :key="Icon" class="ico">
          <span v-if="Icon === 'spin'" class="spin" />
          <svg v-else-if="Icon === 'done'" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"><path class="tick" d="M3 8.5l3 3 7-7" /></svg>
          <svg v-else-if="Icon === 'admin'" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round"><path d="M8 2 1.5 13.5h13z" /><path d="M8 6.5v3.5M8 12v.01" /></svg>
          <svg v-else viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round"><rect x="5.5" y="1.5" width="5" height="8.5" rx="2.5" /><path d="M3 7.5a5 5 0 0 0 10 0M8 12.5v2" /><path v-if="Icon === 'micoff'" class="slash" d="M2 2l12 12" /></svg>
        </span>
      </Transition>
    </span>
    <span class="lblwrap" :style="{ width: LabelW + 'px' }"><Transition name="lbl"><span :key="Label" class="lbl">{{ Label }}</span></Transition></span>
    <Transition name="grow" @enter="GrowEnter" @after-enter="GrowAfterEnter" @leave="GrowLeave"><span v-if="View === 'speech'" class="bars"><b v-for="(H, I) in Bars" :key="I" :style="{ height: H + 'px' }" /></span></Transition>
    <Transition name="grow" @enter="GrowEnter" @after-enter="GrowAfterEnter" @leave="GrowLeave"><span v-if="ShowPartial" class="txt" :style="{ width: TxtW + 'px' }"><span>{{ Partial }}</span></span></Transition>
    <span class="end"><kbd>{{ Shortcut }}</kbd></span>
  </div>
</template>

<style scoped>
.capsule {
  --ease: cubic-bezier(.32,.72,0,1);
  display: flex; align-items: center; gap: 12px; height: 44px; max-width: 620px; box-sizing: border-box;
  margin-bottom: 8px; padding: 0 12px 0 7px; overflow: hidden;
  background: var(--surf); border: 1px solid var(--stroke); border-radius: 22px; box-shadow: var(--shadow);
  transition: opacity .25s ease, transform .3s var(--ease), border-color .3s;
}
.capsule.gone { opacity: 0; transform: translateY(6px) scale(.96); }
.orb { width: 30px; height: 30px; border-radius: 50%; display: grid; place-items: center; flex: none; transition: background-color .3s, color .3s; }
.ico { grid-area: 1 / 1; display: grid; place-items: center; }
.orb svg { width: 16px; height: 16px; }
.lblwrap { display: grid; grid-template-columns: max-content; flex: none; position: relative; overflow: hidden; transition: width .34s var(--ease); }
.lbl { grid-area: 1 / 1; font-weight: 600; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; max-width: 420px; transition: color .3s; }
/* partial text: the end stays visible (rtl direction on the container) */
.txt { color: var(--ink2); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; direction: rtl; text-align: left; max-width: 360px; min-width: 0; flex: none; transition: width .34s var(--ease); }
.txt span { direction: ltr; unicode-bidi: plaintext; }
.end { margin-left: auto; padding-left: 4px; }
kbd { font: 12px var(--font); color: var(--ink2); border: 1px solid var(--stroke2); border-bottom-width: 2px; border-radius: 4px; padding: 0 5px; white-space: nowrap; }
.bars { max-width: 40px; display: flex; align-items: center; gap: 2px; height: 18px; flex: none; }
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

/* transitions between states */
.icon-enter-active, .icon-leave-active { transition: opacity .22s ease, transform .3s var(--ease); }
.icon-enter-from { opacity: 0; transform: scale(.5) rotate(-25deg); }
.icon-leave-to { opacity: 0; transform: scale(.5) rotate(25deg); }
.lbl-enter-active { transition: opacity .24s ease .04s, transform .3s var(--ease); }
.lbl-leave-active { transition: opacity .16s ease, transform .24s var(--ease); position: absolute; left: 0; top: 0; bottom: 0; display: flex; align-items: center; }
.lbl-enter-from { opacity: 0; transform: translateY(8px); }
.lbl-leave-to { opacity: 0; transform: translateY(-8px); }
/* bars and text: width and gap animated by GrowEnter / GrowLeave, same curve as the label */
.grow-enter-active, .grow-leave-active { transition: opacity .22s ease, max-width .34s var(--ease), margin .34s var(--ease), width .34s var(--ease); overflow: hidden; }
.grow-enter-from, .grow-leave-to { opacity: 0; }
.tick { stroke-dasharray: 16; stroke-dashoffset: 16; animation: draw .35s .1s ease-out forwards; }
@keyframes draw { to { stroke-dashoffset: 0; } }
.slash { stroke-dasharray: 17; stroke-dashoffset: 0; animation: slash .3s ease-out; }
@keyframes slash { from { stroke-dashoffset: 17; } }

@media (prefers-reduced-motion: reduce) {
  .spin, .pulse, .tick, .slash { animation: none; stroke-dashoffset: 0; }
  .capsule, .orb, .lbl, .lblwrap, .txt, .icon-enter-active, .icon-leave-active, .lbl-enter-active, .lbl-leave-active, .grow-enter-active, .grow-leave-active { transition: none !important; }
}
</style>
