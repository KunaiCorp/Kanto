<script setup lang="ts">
// Fenêtre de réglages (§ 8) : modèle, texte en cours, micro, pause de fin, raccourci, « à la ligne »,
// téléchargement des modèles avec progression, proxy des téléchargements (D27)
import { computed, onMounted, onUnmounted, ref } from 'vue'
import { invoke } from '@tauri-apps/api/core'
import { listen, type UnlistenFn } from '@tauri-apps/api/event'
import Logo from '../assets/kanto-logo.svg'

type Shortcut = 'doubleCtrl' | 'ctrlAltSpace'
interface SettingsData {
  model: string; partialText: boolean; micName: string | null; hangoverMs: number
  shortcut: Shortcut; newLineShift: boolean; modelsDir: string | null; acceleration: string
  proxy: ProxySettings; soundVolume: number; autoStopSec: number; launchAtLogin: boolean
  dictionary: DictionaryEntry[]; commands: CustomCommand[]; updateCheck: boolean
}
interface DictionaryEntry { from: string; to: string }
interface CustomCommand { phrase: string; action: 'text' | 'enter' | 'newLine' | 'paragraph' | 'undo' | 'stop'; text: string }
interface UpdateView { current: string; available: string | null }
type ProxyMode = 'system' | 'none' | 'manual'
// password : chiffré DPAPI côté app, jamais modifié ici (voir ProxyPassword)
interface ProxySettings { mode: ProxyMode; url: string; user: string; password: string }
interface ModelStatus { key: string; label: string; note: string; size: number; installed: boolean; selectable: boolean }
interface ModelsView { dir: string; models: ModelStatus[]; missing: string[]; downloading: string[] }
interface DownloadEvent { key: string; done: number; total: number; phase: 'progress' | 'done' | 'error' | 'cancelled'; message: string | null }
type EngineState = 'loading' | 'idle' | 'listening' | 'speech' | 'busy' | 'error'
interface GpuInfo { index: number; name: string; description: string; integrated: boolean }
interface BenchEntry { backend: string; label: string; ms: number | null; error: string | null }
interface BenchResult { model: string; audioMs: number; entries: BenchEntry[]; chosen: string }
interface AccelView { gpus: GpuInfo[]; bench: BenchResult | null; current: boolean; running: boolean; active: string }

const Saved = ref<SettingsData | null>(null)
const Draft = ref<SettingsData | null>(null)
const Models = ref<ModelsView | null>(null)
const Mics = ref<string[]>([])
const Engine = ref<EngineState>('loading')
const EngineDetail = ref<string | null>(null)
const Progress = ref<Record<string, { Done: number; Total: number }>>({})
const Errors = ref<Record<string, string>>({})
const Message = ref<{ Kind: 'ok' | 'err'; Text: string } | null>(null)
const Saving = ref(false)
const JustSaved = ref(false)
const Accel = ref<AccelView | null>(null)
const BenchLabel = ref<string | null>(null)
const HudReset = ref(false)
// mot de passe du proxy : null = inchangé, '' = effacé, sinon nouveau (envoyé en clair à l'app, qui le chiffre)
const ProxyPassword = ref<string | null>(null)
const ProxyTest = ref<{ Kind: 'ok' | 'err' | 'run'; Text: string } | null>(null)
const SystemProxy = ref('')
const HasSavedPassword = computed(() => !!Saved.value?.proxy.password && ProxyPassword.value === null)
const Listeners: UnlistenFn[] = []

const VadKey = 'silero-v5.1.2'
// modèle du texte en cours : Parakeet s'en charge lui-même, les modèles Whisper délèguent à Base
const PartialKeyFor = (Model: string) => Model.startsWith('parakeet') ? Model : 'base'

const Selectable = computed(() => Models.value?.models.filter(M => M.selectable) ?? [])
const Vad = computed(() => Models.value?.models.find(M => M.key === VadKey))
const ByKey = (K: string) => Models.value?.models.find(M => M.key === K)
const Dirty = computed(() => JSON.stringify(Draft.value) !== JSON.stringify(Saved.value) || ProxyPassword.value !== null)
// modèles requis par le brouillon et absents
const DraftMissing = computed(() => {
  if (!Draft.value) return []
  const Need = [VadKey, Draft.value.model]
  const Partial = PartialKeyFor(Draft.value.model)
  if (Draft.value.partialText && Partial !== Draft.value.model) Need.push(Partial)
  return Need.filter(K => !ByKey(K)?.installed)
})
const MissingSize = computed(() => DraftMissing.value.reduce((A, K) => A + (ByKey(K)?.size ?? 0), 0))

// vocabulaire : une ligne entièrement vide est ignorée, une ligne incomplète bloque l'enregistrement
const HasWord = (T: string) => /[\p{L}\p{N}]/u.test(T)
const EmptyEntry = (E: DictionaryEntry) => !E.from.trim() && !E.to.trim()
const EmptyCommand = (C: CustomCommand) => !C.phrase.trim() && !C.text.trim()
const BadEntry = (E: DictionaryEntry) => !EmptyEntry(E) && !HasWord(E.from)
const BadPhrase = (C: CustomCommand) => !EmptyCommand(C) && !HasWord(C.phrase)
const BadText = (C: CustomCommand) => !EmptyCommand(C) && C.action === 'text' && !C.text.trim()
const VocabError = computed(() => {
  if (Draft.value?.dictionary.some(BadEntry)) return 'Dictionnaire : indiquez le mot entendu.'
  if (Draft.value?.commands.some(BadPhrase)) return 'Commandes : indiquez la phrase à dire.'
  if (Draft.value?.commands.some(BadText)) return 'Commandes : indiquez le texte à insérer.'
  return ''
})
// identifiants des lignes pour les animations, hors du brouillon (comparé en JSON aux réglages enregistrés)
let NextId = 0
const DictIds = ref<number[]>([])
const CmdIds = ref<number[]>([])
function SyncIds() {
  for (const [Ids, N] of [[DictIds, Draft.value?.dictionary.length ?? 0], [CmdIds, Draft.value?.commands.length ?? 0]] as const) {
    Ids.value.length = Math.min(Ids.value.length, N)
    while (Ids.value.length < N) Ids.value.push(NextId++)
  }
}
function AddEntry() { DictIds.value.push(NextId++); Draft.value?.dictionary.push({ from: '', to: '' }) }
function RemoveEntry(I: number) { DictIds.value.splice(I, 1); Draft.value?.dictionary.splice(I, 1) }
function AddCommand() { CmdIds.value.push(NextId++); Draft.value?.commands.push({ phrase: '', action: 'text', text: '' }) }
function RemoveCommand(I: number) { CmdIds.value.splice(I, 1); Draft.value?.commands.splice(I, 1) }
function DropEmpty() {
  const D = Draft.value
  if (!D) return
  for (let I = D.dictionary.length - 1; I >= 0; I--) if (EmptyEntry(D.dictionary[I]!)) RemoveEntry(I)
  for (let I = D.commands.length - 1; I >= 0; I--) if (EmptyCommand(D.commands[I]!)) RemoveCommand(I)
}

// lignes du vocabulaire : hauteur animée depuis la hauteur réelle (une max-height fixe ferait sauter la mise en page)
const Fold = ['height', 'paddingTop', 'paddingBottom', 'marginTop'] as const
function OpenEnter(El: Element) {
  const E = El as HTMLElement
  const H = E.offsetHeight
  for (const P of Fold) E.style[P] = '0px'
  void E.offsetHeight
  for (const P of Fold) E.style[P] = ''
  E.style.height = H + 'px'
}
function OpenDone(El: Element) { (El as HTMLElement).style.height = '' }
function OpenLeave(El: Element) {
  const E = El as HTMLElement
  E.style.height = E.offsetHeight + 'px'
  void E.offsetHeight
  for (const P of Fold) E.style[P] = '0px'
}

// mises à jour (D38)
const Update = ref<UpdateView | null>(null)
const UpdateState = ref<'' | 'run' | 'ok' | 'err'>('')
const UpdateError = ref('')
const UpdateText = computed(() => {
  if (UpdateState.value === 'run') return 'Recherche en cours…'
  if (UpdateState.value === 'err') return UpdateError.value
  if (Update.value?.available) return `La version ${Update.value.available} est disponible.`
  return UpdateState.value === 'ok' ? 'Vous avez la dernière version.' : 'Version installée.'
})
async function CheckUpdate() {
  if (!Draft.value) return
  UpdateState.value = 'run'
  try { Update.value = await invoke<UpdateView>('check_update', { proxy: Draft.value.proxy, proxyPassword: ProxyPassword.value }); UpdateState.value = 'ok' }
  catch (E) { UpdateError.value = String(E); UpdateState.value = 'err' }
}

const CanSave = computed(() => Dirty.value && !VocabError.value && DraftMissing.value.length === 0 && !Saving.value)

const EngineLabel = computed(() => ({
  loading: 'Chargement des modèles…', idle: 'Prêt : double Ctrl pour dicter', listening: 'À l’écoute',
  speech: 'À l’écoute', busy: 'À l’écoute', error: EngineDetail.value ?? 'À configurer'
}[Engine.value]))
let MessageTimer = 0
const FooterText = computed(() => Message.value?.Text ?? (DraftMissing.value.length && Dirty.value ? 'Téléchargez d’abord les modèles requis.' : VocabError.value ? VocabError.value : Dirty.value ? 'Modifications non enregistrées' : 'Raccourci actuel : ' + ShortcutText.value))
const FooterKind = computed(() => Message.value?.Kind ?? (Dirty.value ? 'pending' : ''))
const ShortcutText = computed(() => Draft.value?.shortcut === 'ctrlAltSpace' ? 'Ctrl+Alt+Espace' : 'double Ctrl')

function Sec(Ms: number) { return (Ms / 1000).toFixed(2).replace('.', ',') + ' s' }
function BackendLabel(B: string) {
  if (B === 'cpu') return 'Processeur'
  const G = Accel.value?.gpus.find(G => 'gpu:' + G.index === B)
  return G ? G.description + (G.integrated ? ' (intégré)' : '') : B
}
const BestMs = computed(() => Math.min(...(Accel.value?.bench?.entries ?? []).map(E => E.ms ?? Infinity)))
// au-delà de 40 % de la durée parlée, l'attente après chaque phrase devient pénible (Parakeet : ~15 %)
const TooSlow = computed(() => !!Accel.value?.bench && BestMs.value > 0.4 * Accel.value.bench.audioMs)
async function RefreshAccel() { Accel.value = await invoke<AccelView>('get_acceleration') }
async function RunBench() { BenchLabel.value = '…'; await invoke('run_bench'); await RefreshAccel() }
async function TestProxy() {
  if (!Draft.value) return
  ProxyTest.value = { Kind: 'run', Text: 'Test en cours…' }
  try { ProxyTest.value = { Kind: 'ok', Text: await invoke<string>('test_proxy', { proxy: Draft.value.proxy, proxyPassword: ProxyPassword.value }) } }
  catch (E) { ProxyTest.value = { Kind: 'err', Text: String(E) } }
}
function PreviewSound() { if (Draft.value) invoke('preview_sound', { volume: Draft.value.soundVolume }) }
function ClearPassword() { ProxyPassword.value = '' }
function AutoStopLabel(S: number) { return S === 0 ? 'Jamais' : S < 60 ? S + ' s' : Math.floor(S / 60) + ' min' + (S % 60 ? ' ' + (S % 60) + ' s' : '') }
// sections repliables (état mémorisé)
const Closed = ref<Record<string, boolean>>(JSON.parse(localStorage.getItem('kanto.closed') ?? '{}'))
function ToggleSection(N: string) { Closed.value[N] = !Closed.value[N]; localStorage.setItem('kanto.closed', JSON.stringify(Closed.value)) }

// animation d'ouverture : rejouée à chaque réaffichage de la fenêtre (la croix la masque, elle n'est pas détruite)
const Entering = ref(true)
function Replay() { Entering.value = false; requestAnimationFrame(() => requestAnimationFrame(() => { Entering.value = true })) }
function OnVisible() { if (document.visibilityState === 'visible') Replay() }

// retour en direct pendant l'écoute : niveau du micro, texte partiel (mots en fondu), phrase insérée
const Listening = computed(() => Engine.value === 'listening' || Engine.value === 'speech' || Engine.value === 'busy')
const LiveLabel = computed(() => ({ speech: 'Parole détectée', busy: 'Transcription…' } as Record<string, string>)[Engine.value] ?? 'À l’écoute')
const Level = ref(0)
const Live = ref<{ Words: string[]; Out: boolean }>({ Words: [], Out: false })
let LiveTimer = 0
function SetLive(Text: string) { window.clearTimeout(LiveTimer); Live.value = { Words: Text.split(/\s+/).filter(Boolean), Out: false } }
function FadeLive() {
  window.clearTimeout(LiveTimer)
  LiveTimer = window.setTimeout(() => {
    Live.value.Out = true
    LiveTimer = window.setTimeout(() => { Live.value = { Words: [], Out: false } }, 600)
  }, 1800)
}
type LiveEvent = { type: 'level'; level: number } | { type: 'partial'; text: string } | { type: 'final'; text: string; command: string | null }
function OnLive(E: LiveEvent) {
  if (E.type === 'level') Level.value = E.level
  else if (E.type === 'partial') SetLive(E.text)
  else if (E.text) { SetLive(E.text); FadeLive() }
}
async function ResetHud() { await invoke('reset_hud_positions'); HudReset.value = true; window.setTimeout(() => { HudReset.value = false }, 2500) }

function Mo(Bytes: number) {
  return Bytes >= 1e9 ? (Bytes / 1e9).toFixed(1).replace('.', ',') + ' Go' : Math.round(Bytes / 1e6) + ' Mo'
}
function Pct(K: string) {
  const P = Progress.value[K]
  return P && P.Total ? Math.floor((P.Done / P.Total) * 100) : 0
}
const IsDownloading = (K: string) => K in Progress.value

async function Refresh() {
  Models.value = await invoke<ModelsView>('get_models')
  for (const K of Models.value.downloading) if (!(K in Progress.value)) Progress.value[K] = { Done: 0, Total: 0 }
}

async function Download(K: string) {
  delete Errors.value[K]
  Progress.value[K] = { Done: 0, Total: ByKey(K)?.size ?? 0 }
  try { await invoke('download_model', { key: K, proxy: Draft.value?.proxy, proxyPassword: ProxyPassword.value }) } catch (E) { Errors.value[K] = String(E); delete Progress.value[K] }
}
async function DownloadMissing() { for (const K of DraftMissing.value) if (!IsDownloading(K)) await Download(K) }
async function Cancel(K: string) { await invoke('cancel_download', { key: K }) }
async function Remove(K: string) {
  try { await invoke('delete_model', { key: K }); await Refresh() } catch (E) { Errors.value[K] = String(E) }
}

async function Save() {
  if (!Draft.value) return
  DropEmpty()
  Saving.value = true
  try {
    const Reloaded = await invoke<boolean>('save_settings', { settings: Draft.value, proxyPassword: ProxyPassword.value })
    // relecture : le mot de passe chiffré n'est connu que de l'app
    Saved.value = await invoke<SettingsData>('get_settings')
    Draft.value = JSON.parse(JSON.stringify(Saved.value))
    SyncIds()
    ProxyPassword.value = null
    await RefreshAccel()
    Message.value = { Kind: 'ok', Text: Reloaded ? 'Réglages enregistrés, modèles rechargés.' : 'Réglages enregistrés.' }
    JustSaved.value = true
    window.setTimeout(() => { JustSaved.value = false }, 1600)
  } catch (E) {
    Message.value = { Kind: 'err', Text: String(E) }
  } finally {
    Saving.value = false
    window.clearTimeout(MessageTimer)
    MessageTimer = window.setTimeout(() => { Message.value = null }, 3500)
  }
}
function Revert() { Draft.value = JSON.parse(JSON.stringify(Saved.value)); SyncIds(); ProxyPassword.value = null; ProxyTest.value = null }

onMounted(async () => {
  Saved.value = await invoke<SettingsData>('get_settings')
  Revert()
  Engine.value = await invoke<EngineState>('engine_state')
  Mics.value = await invoke<string[]>('list_mics')
  await Refresh()
  await RefreshAccel()
  SystemProxy.value = await invoke<string>('system_proxy')
  Update.value = await invoke<UpdateView>('update_status')
  Listeners.push(await listen<UpdateView>('update', (Ev) => { Update.value = Ev.payload }))
  if (Accel.value?.running) BenchLabel.value = '…'
  Listeners.push(await listen<{ phase: 'running' | 'done'; label: string | null }>('bench', async (Ev) => {
    if (Ev.payload.phase === 'running') { BenchLabel.value = Ev.payload.label; if (Accel.value) Accel.value.running = true; return }
    BenchLabel.value = null
    await RefreshAccel()
  }))
  Listeners.push(await listen<DownloadEvent>('download', async (Ev) => {
    const D = Ev.payload
    if (D.phase === 'progress') { Progress.value[D.key] = { Done: D.done, Total: D.total }; return }
    delete Progress.value[D.key]
    if (D.phase === 'error') Errors.value[D.key] = D.message ?? 'Échec du téléchargement'
    await Refresh()
  }))
  Listeners.push(await listen<LiveEvent>('live', (Ev) => OnLive(Ev.payload)))
  document.addEventListener('visibilitychange', OnVisible)
  Listeners.push(() => document.removeEventListener('visibilitychange', OnVisible))
  Listeners.push(await listen<{ type: string; state: EngineState; detail: string | null }>('engine', (Ev) => {
    Engine.value = Ev.payload.state
    if (!Listening.value) { Level.value = 0; if (Ev.payload.state === 'idle') Live.value = { Words: [], Out: false } }
    EngineDetail.value = Ev.payload.detail
  }))
})
onUnmounted(() => Listeners.forEach(U => U()))
</script>

<template>
  <div class="page" :class="{ enter: Entering }" v-if="Draft && Models">
    <header>
      <img class="logo" :src="Logo" alt="" />
      <div class="titles">
        <h1>Kanto</h1>
        <p class="state" :class="'e-' + Engine"><i />{{ EngineLabel }}</p>
      </div>
    </header>

    <Transition name="row"><section v-if="DraftMissing.length" class="banner">
      <div>
        <b>Modèles à télécharger</b>
        <span>{{ DraftMissing.map(K => ByKey(K)?.label ?? K).join(', ') }} · {{ Mo(MissingSize) }}. Tout reste sur ce PC : aucune donnée audio n’est envoyée.</span>
      </div>
      <button class="primary" type="button" :disabled="DraftMissing.every(IsDownloading)" @click="DownloadMissing">Télécharger</button>
    </section></Transition>

    <Transition name="row"><section v-if="Update?.available" class="banner">
      <div>
        <b>Kanto {{ Update.available }} est disponible</b>
        <span>Vous utilisez la version {{ Update.current }}. Installez la nouvelle version par-dessus : vos réglages et modèles sont conservés.</span>
      </div>
      <button class="primary" type="button" @click="invoke('open_release_page')">Voir la version</button>
    </section></Transition>

    <Transition name="live">
      <section v-if="Listening" class="card livecard" :class="'l-' + Engine" aria-live="polite">
        <div class="livehead">
          <span class="rec"><i /></span>
          <b>{{ LiveLabel }}</b>
          <span class="meter" aria-hidden="true"><span :style="{ transform: 'scaleX(' + Math.min(1, Level * 1.6) + ')' }" /></span>
        </div>
        <p class="livetext" :class="{ out: Live.Out, empty: !Live.Words.length }">
          <template v-if="Live.Words.length"><span v-for="(W, I) in Live.Words" :key="I + W" class="w">{{ W }}{{ ' ' }}</span></template>
          <span v-else class="hint">Parlez : le texte apparaît ici.</span>
        </p>
      </section>
    </Transition>

    <h2><button type="button" class="sech" :aria-expanded="!Closed['Reconnaissance']" @click="ToggleSection('Reconnaissance')">Reconnaissance<svg viewBox="0 0 16 16" aria-hidden="true"><path d="M4 6l4 4 4-4" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/></svg></button></h2>
    <div class="fold" :class="{ shut: Closed['Reconnaissance'] }"><section class="card">
      <div class="models" role="radiogroup" aria-label="Modèle principal">
        <label v-for="M in Selectable" :key="M.key" class="model" :class="{ sel: Draft.model === M.key }">
          <input type="radio" name="model" :value="M.key" v-model="Draft.model" />
          <span class="radio" />
          <span class="mtext">
            <span class="mname">{{ M.label }} <small>{{ Mo(M.size) }}</small><em v-if="M.key.startsWith('parakeet')">recommandé</em></span>
            <span class="mnote">{{ M.note }}</span>
            <Transition name="fade"><span v-if="Errors[M.key]" class="err">{{ Errors[M.key] }}</span></Transition>
          </span>
          <span class="mstate"><Transition name="swap" mode="out-in">
            <span v-if="IsDownloading(M.key)" key="dl" class="mstate">
              <span class="bar"><span :style="{ width: Pct(M.key) + '%' }" /></span>
              <span class="pct">{{ Pct(M.key) }} %</span>
              <button type="button" class="link" @click.prevent="Cancel(M.key)">Annuler</button>
            </span>
            <span v-else-if="M.installed" key="ok" class="mstate">
              <span class="chip ok">Installé</span>
              <button v-if="M.key !== Saved?.model && !(Saved?.partialText && M.key === PartialKeyFor(Saved.model))" type="button" class="link" @click.prevent="Remove(M.key)">Supprimer</button>
            </span>
            <button v-else key="get" type="button" class="secondary" @click.prevent="Download(M.key)">Télécharger</button>
          </Transition></span>
        </label>
      </div>
      <div class="row">
        <div class="rtext"><b>Texte en cours de dictée</b><span>Aperçu dans le HUD pendant que vous parlez ({{ Draft.model.startsWith('parakeet') ? 'Parakeet' : 'modèle Base' }}, priorité basse).</span></div>
        <label class="toggle"><input type="checkbox" v-model="Draft.partialText" /><span /></label>
      </div>
      <div class="row" v-if="Vad">
        <div class="rtext"><b>{{ Vad.label }}</b><span>Découpe la dictée à chaque pause et ignore le bruit. {{ Mo(Vad.size) }}.</span>
          <Transition name="fade"><span v-if="Errors[Vad.key]" class="err">{{ Errors[Vad.key] }}</span></Transition></div>
        <span class="mstate"><Transition name="swap" mode="out-in">
          <span v-if="IsDownloading(Vad.key)" key="dl" class="bar"><span :style="{ width: Pct(Vad.key) + '%' }" /></span>
          <span v-else-if="Vad.installed" key="ok" class="chip ok">Installé</span>
          <button v-else key="get" type="button" class="secondary" @click="Download(Vad.key)">Télécharger</button>
        </Transition></span>
      </div>
    </section></div>

    <h2><button type="button" class="sech" :aria-expanded="!Closed['Dictée']" @click="ToggleSection('Dictée')">Dictée<svg viewBox="0 0 16 16" aria-hidden="true"><path d="M4 6l4 4 4-4" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/></svg></button></h2>
    <div class="fold" :class="{ shut: Closed['Dictée'] }"><section class="card">
      <div class="row">
        <div class="rtext"><b>Lancer Kanto à l’ouverture de session</b><span>Kanto démarre discrètement dans la zone de notification, prêt à dicter.</span></div>
        <label class="toggle"><input type="checkbox" v-model="Draft.launchAtLogin" aria-label="Lancer Kanto à l’ouverture de session" /><span /></label>
      </div>
      <div class="row">
        <div class="rtext"><b>Micro</b><span>Entrée audio utilisée pendant l’écoute.</span></div>
        <select v-model="Draft.micName">
          <option :value="null">Micro par défaut de Windows</option>
          <option v-for="M in Mics" :key="M" :value="M">{{ M }}</option>
        </select>
      </div>
      <div class="row">
        <div class="rtext"><b>Raccourci</b><span>Active ou coupe l’écoute dans n’importe quelle fenêtre.</span></div>
        <div class="seg" role="radiogroup" aria-label="Raccourci">
          <button type="button" :class="{ on: Draft.shortcut === 'doubleCtrl' }" @click="Draft.shortcut = 'doubleCtrl'">Double Ctrl</button>
          <button type="button" :class="{ on: Draft.shortcut === 'ctrlAltSpace' }" @click="Draft.shortcut = 'ctrlAltSpace'">Ctrl+Alt+Espace</button>
        </div>
      </div>
      <div class="row col">
        <div class="rtext"><b>Pause de fin de phrase <output>{{ Draft.hangoverMs }} ms</output></b>
          <span>Silence après lequel la phrase est transcrite et insérée. Plus court : plus réactif, mais risque de couper une phrase hésitante.</span></div>
        <input type="range" min="300" max="2000" step="50" v-model.number="Draft.hangoverMs" aria-label="Pause de fin de phrase" />
      </div>
      <div class="row col">
        <div class="rtext"><b>Arrêt automatique de l’écoute <output>{{ AutoStopLabel(Draft.autoStopSec) }}</output></b>
          <span>Coupe l’écoute après ce délai sans parole. Tout à gauche : jamais.</span></div>
        <input type="range" min="0" max="600" step="5" v-model.number="Draft.autoStopSec" aria-label="Arrêt automatique de l’écoute" />
      </div>
      <div class="row col">
        <div class="rtext"><b>Volume du son <output>{{ Draft.soundVolume ? Draft.soundVolume + ' %' : 'Muet' }}</output></b>
          <span>Signal au début de l’écoute. Relâchez le curseur pour l’entendre.</span></div>
        <input type="range" min="0" max="100" step="5" v-model.number="Draft.soundVolume" @change="PreviewSound" aria-label="Volume du son" />
      </div>
      <div class="row">
        <div class="rtext"><b>« À la ligne » envoie Maj+Entrée</b><span>Pour les messageries (Teams, Slack…) où Entrée envoie le message.</span></div>
        <label class="toggle"><input type="checkbox" v-model="Draft.newLineShift" /><span /></label>
      </div>
    </section></div>

    <h2><button type="button" class="sech" :aria-expanded="!Closed['Vocabulaire']" @click="ToggleSection('Vocabulaire')">Vocabulaire<svg viewBox="0 0 16 16" aria-hidden="true"><path d="M4 6l4 4 4-4" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/></svg></button></h2>
    <div class="fold" :class="{ shut: Closed['Vocabulaire'] }"><section class="card">
      <div class="row col">
        <div class="rtext"><b>Dictionnaire</b>
          <span>Remplace les mots mal reconnus, sans tenir compte des majuscules ni des accents. Séparez les variantes par des virgules ; laissez le remplacement vide pour retirer un mot (« euh »).</span></div>
        <TransitionGroup name="open" tag="div" class="list" @enter="OpenEnter" @after-enter="OpenDone" @leave="OpenLeave">
          <div v-for="(E, I) in Draft.dictionary" :key="DictIds[I]" class="item">
            <input type="text" class="field" v-model="E.from" placeholder="Entendu : kionix, kyo nix" spellcheck="false" aria-label="Mot entendu" :aria-invalid="BadEntry(E)" />
            <span class="arrow" aria-hidden="true">→</span>
            <input type="text" class="field" v-model="E.to" placeholder="Retirer le mot" spellcheck="false" aria-label="Remplacement" />
            <button type="button" class="del" aria-label="Supprimer ce mot" @click="RemoveEntry(I)"><svg viewBox="0 0 16 16" aria-hidden="true"><path d="M4 4l8 8M12 4l-8 8" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/></svg></button>
          </div>
        </TransitionGroup>
        <div><button type="button" class="secondary" @click="AddEntry">Ajouter un mot</button></div>
      </div>
      <div class="row col">
        <div class="rtext"><b>Commandes vocales</b>
          <span>Dites la phrase seule ou à la fin d’une dictée. Une commande d’un seul mot doit être dite seule. Choisissez une phrase que vous n’employez pas autrement.</span></div>
        <TransitionGroup name="open" tag="div" class="list" @enter="OpenEnter" @after-enter="OpenDone" @leave="OpenLeave">
          <div v-for="(C, I) in Draft.commands" :key="CmdIds[I]" class="cmd">
            <div class="item">
              <input type="text" class="field" v-model="C.phrase" placeholder="Phrase : insère ma signature" spellcheck="false" aria-label="Phrase à dire" :aria-invalid="BadPhrase(C)" />
              <span class="arrow" aria-hidden="true">→</span>
              <select v-model="C.action" aria-label="Action">
                <option value="text">Insérer un texte</option>
                <option value="enter">Touche Entrée (envoyer)</option>
                <option value="newLine">À la ligne</option>
                <option value="paragraph">Nouveau paragraphe</option>
                <option value="undo">Annuler la phrase</option>
                <option value="stop">Fin de dictée</option>
              </select>
              <button type="button" class="del" aria-label="Supprimer cette commande" @click="RemoveCommand(I)"><svg viewBox="0 0 16 16" aria-hidden="true"><path d="M4 4l8 8M12 4l-8 8" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/></svg></button>
            </div>
            <Transition name="open" @enter="OpenEnter" @after-enter="OpenDone" @leave="OpenLeave"><textarea v-if="C.action === 'text'" class="field area" rows="3" v-model="C.text" placeholder="Texte à insérer, sur une ou plusieurs lignes" aria-label="Texte à insérer" :aria-invalid="BadText(C)" /></Transition>
          </div>
        </TransitionGroup>
        <div><button type="button" class="secondary" @click="AddCommand">Ajouter une commande</button></div>
      </div>
    </section></div>

    <h2><button type="button" class="sech" :aria-expanded="!Closed['Accélération']" @click="ToggleSection('Accélération')">Accélération<svg viewBox="0 0 16 16" aria-hidden="true"><path d="M4 6l4 4 4-4" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/></svg></button></h2>
    <div class="fold" :class="{ shut: Closed['Accélération'] }"><section class="card" v-if="Accel">
      <div class="row">
        <div class="rtext"><b>Périphérique de calcul</b><span>En automatique, une phrase de référence est transcrite par le processeur et chaque carte graphique : le plus rapide est retenu.</span></div>
        <select v-model="Draft.acceleration" aria-label="Périphérique de calcul">
          <option value="auto">Automatique (mesure)</option>
          <option value="cpu">Processeur</option>
          <option v-for="G in Accel.gpus" :key="G.index" :value="'gpu:' + G.index">{{ G.description }}{{ G.integrated ? ' (intégré)' : '' }}</option>
        </select>
      </div>
      <div class="row col">
        <div class="rtext">
          <b>Mesure <output v-if="!Accel.running">utilisé : {{ BackendLabel(Accel.active) }}</output></b>
          <span v-if="Accel.running">Mesure en cours{{ BenchLabel && BenchLabel !== '…' ? ' : ' + BenchLabel : '' }}… La dictée reste utilisable.</span>
          <span v-else-if="!Accel.bench">Pas encore mesuré (lancée automatiquement avec le modèle installé).</span>
          <span v-else-if="!Accel.current">Mesure faite pour un autre modèle ou un autre matériel : elle sera refaite.</span>
          <span v-else>Phrase de {{ Sec(Accel.bench.audioMs) }} avec {{ ByKey(Accel.bench.model)?.label ?? Accel.bench.model }} :</span>
        </div>
        <Transition name="row"><ul v-if="Accel.bench && Accel.current && !Accel.running" class="bench">
          <li v-for="E in Accel.bench.entries" :key="E.backend" :class="{ win: E.backend === Accel.bench.chosen }">
            <span>{{ E.label }}</span>
            <span class="ms">{{ E.ms !== null ? Sec(E.ms) : 'échec' }}</span>
            <span class="tag">{{ E.backend === Accel.bench.chosen ? 'retenu' : '' }}</span>
          </li>
        </ul></Transition>
        <p v-if="Accel.bench && Accel.current && !Accel.running && TooSlow" class="msg err">
          Ce modèle est lent sur ce PC : environ {{ Sec(BestMs) }} par phrase de {{ Sec(Accel.bench.audioMs) }}. Parakeet v3 est recommandé.
        </p>
        <div><button type="button" class="secondary" :disabled="Accel.running" @click="RunBench">{{ Accel.running ? 'Mesure en cours…' : 'Mesurer à nouveau' }}</button></div>
      </div>
    </section></div>

    <h2><button type="button" class="sech" :aria-expanded="!Closed['HUD']" @click="ToggleSection('HUD')">HUD<svg viewBox="0 0 16 16" aria-hidden="true"><path d="M4 6l4 4 4-4" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/></svg></button></h2>
    <div class="fold" :class="{ shut: Closed['HUD'] }"><section class="card">
      <div class="row">
        <div class="rtext"><b>Position</b><span>Glissez la capsule à la souris pour la déplacer ; la position est mémorisée pour chaque écran.</span></div>
        <button type="button" class="secondary" @click="ResetHud"><Transition name="swap" mode="out-in"><span :key="String(HudReset)" class="bl">{{ HudReset ? 'Position réinitialisée' : 'Réinitialiser' }}</span></Transition></button>
      </div>
    </section></div>

    <h2><button type="button" class="sech" :aria-expanded="!Closed['Réseau']" @click="ToggleSection('Réseau')">Réseau<svg viewBox="0 0 16 16" aria-hidden="true"><path d="M4 6l4 4 4-4" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/></svg></button></h2>
    <div class="fold" :class="{ shut: Closed['Réseau'] }"><section class="card">
      <div class="row">
        <div class="rtext"><b>Proxy</b>
          <span>Sert à télécharger les modèles et à chercher les nouvelles versions ; la dictée ne se connecte jamais à Internet.</span></div>
        <select v-model="Draft.proxy.mode" aria-label="Proxy" @change="ProxyTest = null">
          <option value="system">Paramètres de Windows</option>
          <option value="manual">Proxy manuel</option>
          <option value="none">Aucun (connexion directe)</option>
        </select>
      </div>
      <Transition name="row"><div class="row" v-if="Draft.proxy.mode === 'system'">
        <div class="rtext"><span>{{ SystemProxy }}. Script PAC et détection automatique pris en charge ; authentification avec votre session Windows (Kerberos, NTLM).</span></div>
      </div></Transition>
      <Transition name="row"><div class="row" v-if="Draft.proxy.mode === 'manual'">
        <div class="rtext"><b>Adresse</b><span>Proxy HTTP, port 8080 si absent.</span></div>
        <input type="text" class="field" v-model.trim="Draft.proxy.url" placeholder="http://proxy.entreprise.local:8080" spellcheck="false" aria-label="Adresse du proxy" />
      </div></Transition>
      <Transition name="row"><div class="row col" v-if="Draft.proxy.mode !== 'none'">
        <div class="rtext"><b>Identifiants du proxy <output>facultatif</output></b>
          <span>Vides : votre session Windows est utilisée. Le mot de passe est chiffré pour votre compte Windows (DPAPI).</span></div>
        <div class="creds">
          <input type="text" class="field" v-model.trim="Draft.proxy.user" placeholder="Identifiant (DOMAINE\nom ou nom)" spellcheck="false" autocomplete="off" aria-label="Identifiant du proxy" />
          <input type="password" class="field" :value="ProxyPassword ?? ''" @input="ProxyPassword = ($event.target as HTMLInputElement).value"
            :placeholder="HasSavedPassword ? '•••••••• (enregistré)' : 'Mot de passe'" autocomplete="new-password" aria-label="Mot de passe du proxy" />
          <Transition name="fade"><button v-if="HasSavedPassword" type="button" class="link" @click="ClearPassword">Effacer</button></Transition>
        </div>
      </div></Transition>
      <div class="row">
        <div class="rtext"><Transition name="swap" mode="out-in"><span :key="ProxyTest?.Text ?? ''" :class="{ err: ProxyTest?.Kind === 'err', ok: ProxyTest?.Kind === 'ok' }">{{ ProxyTest?.Text ?? 'Vérifie l’accès au serveur des modèles (Hugging Face) avec ces réglages, sans les enregistrer.' }}</span></Transition></div>
        <button type="button" class="secondary" :disabled="ProxyTest?.Kind === 'run'" @click="TestProxy">Tester la connexion</button>
      </div>
    </section></div>

    <h2><button type="button" class="sech" :aria-expanded="!Closed['Stockage']" @click="ToggleSection('Stockage')">Stockage<svg viewBox="0 0 16 16" aria-hidden="true"><path d="M4 6l4 4 4-4" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/></svg></button></h2>
    <div class="fold" :class="{ shut: Closed['Stockage'] }"><section class="card">
      <div class="row">
        <div class="rtext"><b>Dossier des modèles</b><span class="path">{{ Models.dir }}</span></div>
        <button type="button" class="secondary" @click="invoke('open_models_dir')">Ouvrir</button>
      </div>
    </section></div>

    <h2><button type="button" class="sech" :aria-expanded="!Closed['Mises à jour']" @click="ToggleSection('Mises à jour')">Mises à jour<svg viewBox="0 0 16 16" aria-hidden="true"><path d="M4 6l4 4 4-4" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/></svg></button></h2>
    <div class="fold" :class="{ shut: Closed['Mises à jour'] }"><section class="card">
      <div class="row">
        <div class="rtext"><b>Signaler les nouvelles versions</b><span>Une demande par jour à GitHub, sans aucune donnée de dictée. Rien n’est installé automatiquement.</span></div>
        <label class="toggle"><input type="checkbox" v-model="Draft.updateCheck" aria-label="Signaler les nouvelles versions" /><span /></label>
      </div>
      <div class="row">
        <div class="rtext"><b>Kanto {{ Update?.current }}</b><Transition name="swap" mode="out-in"><span :key="UpdateText" :class="{ err: UpdateState === 'err', ok: UpdateState === 'ok' && !Update?.available }">{{ UpdateText }}</span></Transition></div>
        <button type="button" class="secondary" :disabled="UpdateState === 'run'" @click="CheckUpdate">Vérifier maintenant</button>
      </div>
    </section></div>

    <footer :class="{ dirty: Dirty }">
      <span class="msgbox" aria-live="polite">
        <Transition name="msg" mode="out-in">
          <span :key="FooterText" class="msg" :class="FooterKind">
            <svg v-if="FooterKind === 'ok'" viewBox="0 0 16 16" aria-hidden="true"><path class="tick" d="M3.5 8.5l3 3 6-7" /></svg>
            <svg v-else-if="FooterKind === 'err'" viewBox="0 0 16 16" aria-hidden="true"><path d="M8 4.5v4M8 11v.5" /></svg>
            {{ FooterText }}
          </span>
        </Transition>
      </span>
      <button type="button" class="secondary" :disabled="!Dirty" @click="Revert">Annuler</button>
      <button type="button" class="primary save" :class="{ busy: Saving, done: JustSaved }" :disabled="!CanSave" @click="Save">
        <Transition name="swap" mode="out-in">
          <span v-if="Saving" key="s" class="bl"><i class="sp" />Enregistrement…</span>
          <span v-else-if="JustSaved" key="d" class="bl"><svg viewBox="0 0 16 16" aria-hidden="true"><path class="tick" d="M3.5 8.5l3 3 6-7" /></svg>Enregistré</span>
          <span v-else key="e" class="bl">Enregistrer</span>
        </Transition>
      </button>
    </footer>
  </div>
</template>

<style scoped>
.page { max-width: 640px; margin: 0 auto; padding: 20px 24px 84px; }
header { display: flex; align-items: center; gap: 14px; margin-bottom: 18px; }
.logo { width: 40px; height: 40px; flex: none; }
h1 { font: 600 20px/1.2 "Segoe UI Variable Display", var(--font); margin: 0; }
.state { margin: 2px 0 0; color: var(--ink2); font-size: 13px; display: flex; align-items: center; gap: 6px; }
.state i { width: 8px; height: 8px; border-radius: 50%; background: var(--ink3); }
.e-idle i { background: var(--ok); } .e-listening i, .e-speech i, .e-busy i { background: var(--accent); } .e-error i { background: var(--warn); }
h2 { font-size: 14px; font-weight: 600; margin: 22px 0 8px; }
.card { background: var(--card); border: 1px solid var(--stroke); border-radius: 8px; overflow: hidden; }
.row { display: flex; align-items: center; gap: 16px; padding: 14px 16px; border-top: 1px solid var(--stroke); }
.card > .row:first-child { border-top: 0; }
.row.col { flex-direction: column; align-items: stretch; gap: 10px; }
.rtext { flex: 1; display: flex; flex-direction: column; gap: 2px; min-width: 0; }
.rtext span { color: var(--ink2); font-size: 12.5px; }
.rtext output { font-weight: 400; color: var(--ink2); margin-left: 6px; font-variant-numeric: tabular-nums; }
.path { font-family: "Cascadia Mono", Consolas, monospace; font-size: 12px !important; overflow-wrap: anywhere; user-select: text; }
.err { color: var(--err) !important; }
.rtext .ok { color: var(--ok); }
.field { font: inherit; font-size: 13px; padding: 5px 8px; border-radius: 4px; border: 1px solid var(--stroke2); background: var(--card); color: var(--ink); width: 260px; box-sizing: border-box; }
.field:focus-visible { outline: 2px solid var(--accent); outline-offset: 1px; }
.list { display: flex; flex-direction: column; }
.list:empty { display: none; }
.item { display: flex; align-items: center; gap: 8px; }
.list > * { padding: 4px 0; box-sizing: border-box; }
.list > .cmd { padding-bottom: 10px; }
.item .field, .item select { flex: 1; width: auto; min-width: 0; max-width: none; }
.field[aria-invalid="true"] { border-color: var(--err); }
.arrow { color: var(--ink3); flex: none; }
.area { display: block; width: 100%; box-sizing: border-box; margin-top: 8px; resize: vertical; line-height: 1.45; }
.del { border: 0; background: none; padding: 6px; display: grid; place-items: center; color: var(--ink2); flex: none; }
.del:hover:not(:disabled) { color: var(--err); background: var(--errSoft); }
.del svg { width: 14px; height: 14px; }
.creds { display: flex; gap: 8px; align-items: center; }
.creds .field { flex: 1; width: auto; min-width: 0; }

.banner { display: flex; align-items: center; gap: 16px; padding: 14px 16px; border-radius: 8px; background: var(--accentSoft); border: 1px solid var(--stroke); }
.banner + .banner { margin-top: 8px; }
.banner div { flex: 1; display: flex; flex-direction: column; gap: 2px; }
.banner span { color: var(--ink2); font-size: 12.5px; }

.models { display: flex; flex-direction: column; }
.model { display: flex; align-items: center; gap: 12px; padding: 12px 16px; border-top: 1px solid var(--stroke); cursor: pointer; }
.model:first-child { border-top: 0; }
.model:hover { background: var(--accentSoft); }
.model input { position: absolute; opacity: 0; pointer-events: none; }
.radio { width: 18px; height: 18px; border-radius: 50%; border: 1px solid var(--ink3); flex: none; box-sizing: border-box; display: grid; place-items: center; }
.model.sel .radio { border: 5px solid var(--accent); }
.model input:focus-visible + .radio { outline: 2px solid var(--accent); outline-offset: 2px; }
.mtext { flex: 1; display: flex; flex-direction: column; gap: 2px; min-width: 0; }
.mname { font-weight: 600; }
.mname small { font-weight: 400; color: var(--ink2); margin-left: 6px; }
.mname em { font-style: normal; font-size: 11px; font-weight: 600; color: var(--accent); border: 1px solid var(--accent); border-radius: 10px; padding: 0 7px; margin-left: 8px; }
.mnote { color: var(--ink2); font-size: 12.5px; }
.mstate { display: flex; align-items: center; gap: 10px; flex: none; }
.chip { font-size: 12px; padding: 2px 8px; border-radius: 10px; }
.chip.ok { color: var(--ok); background: var(--okSoft); }
.bar { width: 90px; height: 4px; border-radius: 2px; background: var(--stroke2); overflow: hidden; }
.bar span { display: block; height: 100%; background: var(--accent); transition: width .2s; }
.pct { font-size: 12px; color: var(--ink2); font-variant-numeric: tabular-nums; width: 34px; text-align: right; }

button { font: inherit; font-size: 13px; border-radius: 4px; padding: 5px 14px; cursor: pointer; border: 1px solid var(--stroke2); background: var(--card); color: var(--ink); }
button:hover:not(:disabled) { background: var(--accentSoft); }
button:disabled { opacity: .45; cursor: default; }
button:focus-visible, select:focus-visible, input[type=range]:focus-visible { outline: 2px solid var(--accent); outline-offset: 1px; }
.primary { background: var(--accent); color: var(--page); border-color: transparent; font-weight: 600; }
.primary:hover:not(:disabled) { background: var(--accent); filter: brightness(1.08); }
.link { border: 0; background: none; color: var(--accent); padding: 2px 4px; }
.link:hover:not(:disabled) { background: none; text-decoration: underline; }
select { font: inherit; font-size: 13px; padding: 5px 8px; border-radius: 4px; border: 1px solid var(--stroke2); background: var(--card); color: var(--ink); max-width: 260px; }
input[type=range] { width: 100%; accent-color: var(--accent); }

.seg { display: inline-flex; border: 1px solid var(--stroke2); border-radius: 4px; overflow: hidden; flex: none; }
.seg button { border: 0; border-radius: 0; border-left: 1px solid var(--stroke2); }
.seg button:first-child { border-left: 0; }
.seg button.on { background: var(--accent); color: var(--page); font-weight: 600; }

.toggle { position: relative; width: 40px; height: 20px; flex: none; cursor: pointer; }
.toggle input { position: absolute; opacity: 0; width: 100%; height: 100%; margin: 0; cursor: pointer; }
.toggle span { position: absolute; inset: 0; border-radius: 10px; border: 1px solid var(--ink2); transition: background .15s; pointer-events: none; }
.toggle span::after { content: ""; position: absolute; left: 4px; top: 4px; width: 10px; height: 10px; border-radius: 50%; background: var(--ink2); transition: transform .15s, background .15s; }
.toggle input:checked + span { background: var(--accent); border-color: var(--accent); }
.toggle input:checked + span::after { transform: translateX(20px); background: var(--page); }
.toggle input:focus-visible + span { outline: 2px solid var(--accent); outline-offset: 2px; }

footer { position: fixed; left: 0; right: 0; bottom: 0; display: flex; align-items: center; gap: 8px; padding: 12px 24px; background: var(--page); border-top: 1px solid var(--stroke); }
.msg { font-size: 12.5px; color: var(--ink2); }
.msg.ok { color: var(--ok); } .msg.err { color: var(--err); }
.bench { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; gap: 4px; }
.bench li { display: grid; grid-template-columns: 1fr auto 56px; gap: 12px; font-size: 13px; padding: 6px 10px; border-radius: 4px; background: var(--page); }
.bench li.win { background: var(--okSoft); }
.bench .ms { font-variant-numeric: tabular-nums; color: var(--ink2); }
.bench .tag { color: var(--ok); font-size: 12px; font-weight: 600; text-align: right; }
/* sections repliables */
h2 { margin: 22px 0 8px; }
.sech { display: flex; align-items: center; gap: 6px; border: 0; background: none; padding: 2px 4px 2px 0; font: inherit; font-weight: 600; color: var(--ink); border-radius: 4px; }
.sech:hover:not(:disabled) { background: none; color: var(--accent); }
.sech svg { width: 14px; height: 14px; }
.sech[aria-expanded="false"] svg { transform: rotate(-90deg); }
/* repli : la hauteur suit une courbe douce, le contenu s'efface d'abord et revient après l'ouverture */
.fold { --fold-ease: cubic-bezier(.32,.72,0,1); display: grid; grid-template-rows: 1fr; transition: grid-template-rows .42s var(--fold-ease); }
.fold > .card { min-height: 0; transform-origin: top center;
  transition: opacity .28s ease .08s, transform .42s var(--fold-ease), border-color .3s, visibility 0s; }
.fold.shut { grid-template-rows: 0fr; transition: grid-template-rows .36s var(--fold-ease) .04s; }
.fold.shut > .card { opacity: 0; transform: translateY(-8px) scale(.985); border-color: transparent; visibility: hidden;
  transition: opacity .16s ease, transform .36s var(--fold-ease), border-color .3s, visibility 0s .4s; }
.sech svg { transition: transform .35s cubic-bezier(.32,.72,0,1); }
.sech:active svg { transform: scale(.85); }
.sech[aria-expanded="false"]:active svg { transform: rotate(-90deg) scale(.85); }

/* ouverture : apparition échelonnée */
.page.enter header, .page.enter h2, .page.enter .fold, .page.enter .banner, .page.enter .livecard { animation: rise .35s cubic-bezier(.2,.7,.2,1) both; }
.page.enter h2:nth-of-type(1), .page.enter .fold:nth-of-type(1) { animation-delay: .05s; }
.page.enter h2:nth-of-type(2), .page.enter .fold:nth-of-type(2) { animation-delay: .09s; }
.page.enter h2:nth-of-type(3), .page.enter .fold:nth-of-type(3) { animation-delay: .13s; }
.page.enter h2:nth-of-type(4), .page.enter .fold:nth-of-type(4) { animation-delay: .17s; }
.page.enter h2:nth-of-type(5), .page.enter .fold:nth-of-type(5) { animation-delay: .21s; }
.page.enter h2:nth-of-type(6), .page.enter .fold:nth-of-type(6) { animation-delay: .25s; }
.page.enter h2:nth-of-type(7), .page.enter .fold:nth-of-type(7) { animation-delay: .29s; }
.page.enter h2:nth-of-type(8), .page.enter .fold:nth-of-type(8) { animation-delay: .33s; }
@keyframes rise { from { opacity: 0; transform: translateY(8px); } to { opacity: 1; transform: none; } }

/* dictée en direct */
.livecard { padding: 14px 16px; margin-bottom: 6px; border-color: var(--accent); }
.livehead { display: flex; align-items: center; gap: 10px; color: var(--accent); }
.rec { width: 14px; height: 14px; display: grid; place-items: center; position: relative; }
.rec i { width: 8px; height: 8px; border-radius: 50%; background: var(--accent); }
.rec::after { content: ""; position: absolute; inset: 0; border-radius: 50%; border: 2px solid var(--accent); animation: ping 1.4s ease-out infinite; }
.l-speech .rec i { animation: beat .6s ease-in-out infinite alternate; }
@keyframes ping { from { transform: scale(.5); opacity: .9; } to { transform: scale(1.6); opacity: 0; } }
@keyframes beat { to { transform: scale(1.35); } }
.meter { flex: 1; height: 4px; border-radius: 2px; background: var(--stroke2); overflow: hidden; margin-left: 6px; }
.meter span { display: block; height: 100%; background: var(--accent); transform-origin: left; transform: scaleX(0); transition: transform .08s linear; }
.livetext { margin: 10px 0 0; min-height: 3em; line-height: 1.5; transition: opacity .6s ease; }
.livetext.out { opacity: 0; }
.livetext .w { animation: wordin .35s ease both; white-space: pre-wrap; }
.livetext .hint { color: var(--ink3); }
@keyframes wordin { from { opacity: 0; filter: blur(3px); } to { opacity: 1; filter: none; } }
.live-enter-active, .live-leave-active { transition: opacity .25s, transform .25s; }
.live-enter-from, .live-leave-to { opacity: 0; transform: translateY(-6px); }

@media (prefers-reduced-motion: reduce) {
  .page.enter header, .page.enter h2, .page.enter .fold, .page.enter .banner, .page.enter .livecard,
  .livetext .w, .rec::after, .l-speech .rec i { animation: none !important; }
  .fold, .fold > .card, .sech svg, .livetext, .meter span, .live-enter-active, .live-leave-active { transition: none !important; }
}
/* fluidité générale : états des contrôles en douceur */
button, select, .field, .model, .radio, .chip, .state i, .seg button, footer { transition: background-color .18s, color .18s, border-color .18s, border-width .18s, opacity .18s, filter .18s, box-shadow .25s; }
.primary:active:not(:disabled), .secondary:active:not(:disabled) { transform: scale(.97); }
button { transition-property: background-color, color, border-color, opacity, filter, transform; }
.bl { display: inline-flex; align-items: center; gap: 6px; }

/* pied de page */
footer.dirty { box-shadow: 0 -6px 18px -10px var(--accent); }
.msgbox { flex: 1; min-width: 0; display: flex; }
.msg { display: inline-flex; align-items: center; gap: 6px; }
.msg svg, .save svg { width: 14px; height: 14px; flex: none; fill: none; stroke: currentColor; stroke-width: 1.8; stroke-linecap: round; stroke-linejoin: round; }
.msg.pending { color: var(--ink); }
.msg.pending::before { content: ""; width: 6px; height: 6px; border-radius: 50%; background: var(--accent); }
.tick { stroke-dasharray: 16; stroke-dashoffset: 16; animation: draw .35s .08s ease-out forwards; }
@keyframes draw { to { stroke-dashoffset: 0; } }
.save { min-width: 132px; display: inline-grid; place-items: center; }
.save.done, .save.busy { opacity: 1; }
.save.done { background: var(--ok); color: var(--page); }
.sp { width: 11px; height: 11px; border-radius: 50%; border: 2px solid currentColor; border-right-color: transparent; animation: spin .7s linear infinite; }
@keyframes spin { to { transform: rotate(360deg); } }

/* transitions Vue */
.msg-enter-active { transition: opacity .28s ease, transform .28s cubic-bezier(.2,.7,.2,1); }
.msg-leave-active { transition: opacity .2s ease, transform .2s ease; }
.msg-enter-from { opacity: 0; transform: translateY(6px); }
.msg-leave-to { opacity: 0; transform: translateY(-6px); }
.swap-enter-active, .swap-leave-active { transition: opacity .16s ease, transform .16s ease; }
.swap-enter-from { opacity: 0; transform: scale(.96); }
.swap-leave-to { opacity: 0; transform: scale(.96); }
.fade-enter-active, .fade-leave-active { transition: opacity .25s ease; }
.fade-enter-from, .fade-leave-to { opacity: 0; }
.open-enter-active, .open-leave-active { transition: opacity .24s ease, height .3s cubic-bezier(.32,.72,0,1), padding .3s cubic-bezier(.32,.72,0,1), margin .3s cubic-bezier(.32,.72,0,1) !important; overflow: hidden; min-height: 0; }
.open-enter-from, .open-leave-to { opacity: 0; }
.row-enter-active, .row-leave-active { transition: opacity .22s ease, max-height .28s ease, padding .28s ease, margin .28s ease; overflow: hidden; }
.row-enter-from, .row-leave-to { opacity: 0; max-height: 0 !important; padding-top: 0 !important; padding-bottom: 0 !important; margin-top: 0 !important; margin-bottom: 0 !important; }
.row-enter-to, .row-leave-from { max-height: 260px; }

@media (prefers-reduced-motion: reduce) {
  .tick { animation: none; stroke-dashoffset: 0; }
  .open-enter-active, .open-leave-active { transition: none !important; }
  .msg-enter-active, .msg-leave-active, .swap-enter-active, .swap-leave-active, .fade-enter-active, .fade-leave-active, .row-enter-active, .row-leave-active { transition: opacity .12s !important; transform: none !important; }
  .primary:active, .secondary:active { transform: none !important; }
}
</style>
