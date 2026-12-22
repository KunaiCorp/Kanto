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
  proxy: ProxySettings; soundVolume: number
}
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
const CanSave = computed(() => Dirty.value && DraftMissing.value.length === 0 && !Saving.value)

const EngineLabel = computed(() => ({
  loading: 'Chargement des modèles…', idle: 'Prêt : double Ctrl pour dicter', listening: 'À l’écoute',
  speech: 'À l’écoute', busy: 'À l’écoute', error: EngineDetail.value ?? 'À configurer'
}[Engine.value]))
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
  Saving.value = true
  try {
    const Reloaded = await invoke<boolean>('save_settings', { settings: Draft.value, proxyPassword: ProxyPassword.value })
    // relecture : le mot de passe chiffré n'est connu que de l'app
    Saved.value = await invoke<SettingsData>('get_settings')
    Draft.value = JSON.parse(JSON.stringify(Saved.value))
    ProxyPassword.value = null
    await RefreshAccel()
    Message.value = { Kind: 'ok', Text: Reloaded ? 'Réglages enregistrés, modèles rechargés.' : 'Réglages enregistrés.' }
  } catch (E) {
    Message.value = { Kind: 'err', Text: String(E) }
  } finally {
    Saving.value = false
    window.setTimeout(() => { Message.value = null }, 4000)
  }
}
function Revert() { Draft.value = JSON.parse(JSON.stringify(Saved.value)); ProxyPassword.value = null; ProxyTest.value = null }

onMounted(async () => {
  Saved.value = await invoke<SettingsData>('get_settings')
  Revert()
  Engine.value = await invoke<EngineState>('engine_state')
  Mics.value = await invoke<string[]>('list_mics')
  await Refresh()
  await RefreshAccel()
  SystemProxy.value = await invoke<string>('system_proxy')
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
  Listeners.push(await listen<{ type: string; state: EngineState; detail: string | null }>('engine', (Ev) => {
    Engine.value = Ev.payload.state
    EngineDetail.value = Ev.payload.detail
  }))
})
onUnmounted(() => Listeners.forEach(U => U()))
</script>

<template>
  <div class="page" v-if="Draft && Models">
    <header>
      <img class="logo" :src="Logo" alt="" />
      <div class="titles">
        <h1>Kanto</h1>
        <p class="state" :class="'e-' + Engine"><i />{{ EngineLabel }}</p>
      </div>
    </header>

    <section v-if="DraftMissing.length" class="banner">
      <div>
        <b>Modèles à télécharger</b>
        <span>{{ DraftMissing.map(K => ByKey(K)?.label ?? K).join(', ') }} · {{ Mo(MissingSize) }}. Tout reste sur ce PC : aucune donnée audio n’est envoyée.</span>
      </div>
      <button class="primary" type="button" :disabled="DraftMissing.every(IsDownloading)" @click="DownloadMissing">Télécharger</button>
    </section>

    <h2>Reconnaissance</h2>
    <section class="card">
      <div class="models" role="radiogroup" aria-label="Modèle principal">
        <label v-for="M in Selectable" :key="M.key" class="model" :class="{ sel: Draft.model === M.key }">
          <input type="radio" name="model" :value="M.key" v-model="Draft.model" />
          <span class="radio" />
          <span class="mtext">
            <span class="mname">{{ M.label }} <small>{{ Mo(M.size) }}</small><em v-if="M.key.startsWith('parakeet')">recommandé</em></span>
            <span class="mnote">{{ M.note }}</span>
            <span v-if="Errors[M.key]" class="err">{{ Errors[M.key] }}</span>
          </span>
          <span class="mstate">
            <template v-if="IsDownloading(M.key)">
              <span class="bar"><span :style="{ width: Pct(M.key) + '%' }" /></span>
              <span class="pct">{{ Pct(M.key) }} %</span>
              <button type="button" class="link" @click.prevent="Cancel(M.key)">Annuler</button>
            </template>
            <template v-else-if="M.installed">
              <span class="chip ok">Installé</span>
              <button v-if="M.key !== Saved?.model && !(Saved?.partialText && M.key === PartialKeyFor(Saved.model))" type="button" class="link" @click.prevent="Remove(M.key)">Supprimer</button>
            </template>
            <button v-else type="button" class="secondary" @click.prevent="Download(M.key)">Télécharger</button>
          </span>
        </label>
      </div>
      <div class="row">
        <div class="rtext"><b>Texte en cours de dictée</b><span>Aperçu dans le HUD pendant que vous parlez ({{ Draft.model.startsWith('parakeet') ? 'Parakeet' : 'modèle Base' }}, priorité basse).</span></div>
        <label class="toggle"><input type="checkbox" v-model="Draft.partialText" /><span /></label>
      </div>
      <div class="row" v-if="Vad">
        <div class="rtext"><b>{{ Vad.label }}</b><span>Découpe la dictée à chaque pause et ignore le bruit. {{ Mo(Vad.size) }}.</span>
          <span v-if="Errors[Vad.key]" class="err">{{ Errors[Vad.key] }}</span></div>
        <span class="mstate">
          <template v-if="IsDownloading(Vad.key)"><span class="bar"><span :style="{ width: Pct(Vad.key) + '%' }" /></span></template>
          <span v-else-if="Vad.installed" class="chip ok">Installé</span>
          <button v-else type="button" class="secondary" @click="Download(Vad.key)">Télécharger</button>
        </span>
      </div>
    </section>

    <h2>Dictée</h2>
    <section class="card">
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
        <div class="rtext"><b>Volume du son <output>{{ Draft.soundVolume ? Draft.soundVolume + ' %' : 'Muet' }}</output></b>
          <span>Signal au début de l’écoute. Relâchez le curseur pour l’entendre.</span></div>
        <input type="range" min="0" max="100" step="5" v-model.number="Draft.soundVolume" @change="PreviewSound" aria-label="Volume du son" />
      </div>
      <div class="row">
        <div class="rtext"><b>« À la ligne » envoie Maj+Entrée</b><span>Pour les messageries (Teams, Slack…) où Entrée envoie le message.</span></div>
        <label class="toggle"><input type="checkbox" v-model="Draft.newLineShift" /><span /></label>
      </div>
    </section>

    <h2>Accélération</h2>
    <section class="card" v-if="Accel">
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
        <ul v-if="Accel.bench && Accel.current && !Accel.running" class="bench">
          <li v-for="E in Accel.bench.entries" :key="E.backend" :class="{ win: E.backend === Accel.bench.chosen }">
            <span>{{ E.label }}</span>
            <span class="ms">{{ E.ms !== null ? Sec(E.ms) : 'échec' }}</span>
            <span class="tag">{{ E.backend === Accel.bench.chosen ? 'retenu' : '' }}</span>
          </li>
        </ul>
        <p v-if="Accel.bench && Accel.current && !Accel.running && TooSlow" class="msg err">
          Ce modèle est lent sur ce PC : environ {{ Sec(BestMs) }} par phrase de {{ Sec(Accel.bench.audioMs) }}. Parakeet v3 est recommandé.
        </p>
        <div><button type="button" class="secondary" :disabled="Accel.running" @click="RunBench">{{ Accel.running ? 'Mesure en cours…' : 'Mesurer à nouveau' }}</button></div>
      </div>
    </section>

    <h2>HUD</h2>
    <section class="card">
      <div class="row">
        <div class="rtext"><b>Position</b><span>Glissez la capsule à la souris pour la déplacer ; la position est mémorisée pour chaque écran.</span></div>
        <button type="button" class="secondary" @click="ResetHud">{{ HudReset ? 'Position réinitialisée' : 'Réinitialiser' }}</button>
      </div>
    </section>

    <h2>Réseau</h2>
    <section class="card">
      <div class="row">
        <div class="rtext"><b>Proxy des téléchargements</b>
          <span>Sert uniquement à télécharger les modèles ; la dictée ne se connecte jamais à Internet.</span></div>
        <select v-model="Draft.proxy.mode" aria-label="Proxy des téléchargements" @change="ProxyTest = null">
          <option value="system">Paramètres de Windows</option>
          <option value="manual">Proxy manuel</option>
          <option value="none">Aucun (connexion directe)</option>
        </select>
      </div>
      <div class="row" v-if="Draft.proxy.mode === 'system'">
        <div class="rtext"><span>{{ SystemProxy }}. Script PAC et détection automatique pris en charge ; authentification avec votre session Windows (Kerberos, NTLM).</span></div>
      </div>
      <div class="row" v-if="Draft.proxy.mode === 'manual'">
        <div class="rtext"><b>Adresse</b><span>Proxy HTTP, port 8080 si absent.</span></div>
        <input type="text" class="field" v-model.trim="Draft.proxy.url" placeholder="http://proxy.entreprise.local:8080" spellcheck="false" aria-label="Adresse du proxy" />
      </div>
      <div class="row col" v-if="Draft.proxy.mode !== 'none'">
        <div class="rtext"><b>Identifiants du proxy <output>facultatif</output></b>
          <span>Vides : votre session Windows est utilisée. Le mot de passe est chiffré pour votre compte Windows (DPAPI).</span></div>
        <div class="creds">
          <input type="text" class="field" v-model.trim="Draft.proxy.user" placeholder="Identifiant (DOMAINE\nom ou nom)" spellcheck="false" autocomplete="off" aria-label="Identifiant du proxy" />
          <input type="password" class="field" :value="ProxyPassword ?? ''" @input="ProxyPassword = ($event.target as HTMLInputElement).value"
            :placeholder="HasSavedPassword ? '•••••••• (enregistré)' : 'Mot de passe'" autocomplete="new-password" aria-label="Mot de passe du proxy" />
          <button v-if="HasSavedPassword" type="button" class="link" @click="ClearPassword">Effacer</button>
        </div>
      </div>
      <div class="row">
        <div class="rtext"><span :class="{ err: ProxyTest?.Kind === 'err', ok: ProxyTest?.Kind === 'ok' }">{{ ProxyTest?.Text ?? 'Vérifie l’accès au serveur des modèles (Hugging Face) avec ces réglages, sans les enregistrer.' }}</span></div>
        <button type="button" class="secondary" :disabled="ProxyTest?.Kind === 'run'" @click="TestProxy">Tester la connexion</button>
      </div>
    </section>

    <h2>Stockage</h2>
    <section class="card">
      <div class="row">
        <div class="rtext"><b>Dossier des modèles</b><span class="path">{{ Models.dir }}</span></div>
        <button type="button" class="secondary" @click="invoke('open_models_dir')">Ouvrir</button>
      </div>
    </section>

    <footer>
      <span class="msg" :class="Message?.Kind">{{ Message?.Text ?? (DraftMissing.length && Dirty ? 'Téléchargez d’abord les modèles requis.' : 'Raccourci actuel : ' + ShortcutText) }}</span>
      <button type="button" class="secondary" :disabled="!Dirty" @click="Revert">Annuler</button>
      <button type="button" class="primary" :disabled="!CanSave" @click="Save">{{ Saving ? 'Enregistrement…' : 'Enregistrer' }}</button>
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
.creds { display: flex; gap: 8px; align-items: center; }
.creds .field { flex: 1; width: auto; min-width: 0; }

.banner { display: flex; align-items: center; gap: 16px; padding: 14px 16px; border-radius: 8px; background: var(--accentSoft); border: 1px solid var(--stroke); }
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
.msg { flex: 1; font-size: 12.5px; color: var(--ink2); }
.msg.ok { color: var(--ok); } .msg.err { color: var(--err); }
.bench { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; gap: 4px; }
.bench li { display: grid; grid-template-columns: 1fr auto 56px; gap: 12px; font-size: 13px; padding: 6px 10px; border-radius: 4px; background: var(--page); }
.bench li.win { background: var(--okSoft); }
.bench .ms { font-variant-numeric: tabular-nums; color: var(--ink2); }
.bench .tag { color: var(--ok); font-size: 12px; font-weight: 600; text-align: right; }
</style>
