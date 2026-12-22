// Test de la fenêtre de réglages dans l'app réelle : WebView2 piloté par CDP (port 9223)
// Premier lancement (dossier de modèles vide) → choix Base → téléchargement → Enregistrer → moteur prêt
import fs from 'fs';
import { spawn } from 'child_process';

// racine du dépôt, quel que soit le nom du dossier
const Root = decodeURIComponent(new URL('../', import.meta.url).pathname).replace(/^\/([A-Za-z]:)/, '$1').replace(/\/$/, '');
const Scratch = process.env.SCRATCH;
const Out = `${Scratch}/ws-settings`;
fs.mkdirSync(Out, { recursive: true });
const Sleep = ms => new Promise(r => setTimeout(r, ms));
const Env = { ...process.env, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: '--remote-debugging-port=9223', WEBVIEW2_USER_DATA_FOLDER: `${Scratch}/webview2-test-${Date.now()}`,
  APPDATA: `${Scratch}/appdata`, KANTO_MODELS: `${Scratch}/models-vide`, KANTO_MULTI_INSTANCE: '1', KANTO_NO_BENCH: '1' };
fs.rmSync(`${Scratch}/appdata`, { recursive: true, force: true });
fs.rmSync(`${Scratch}/models-vide`, { recursive: true, force: true });
const App = spawn(process.env.WS_EXE ?? `${Root}/target/release/kanto.exe`, [], { env: Env, stdio: ['ignore', 'pipe', 'pipe'] });
let Log = ''; App.stdout.on('data', d => Log += d); App.stderr.on('data', d => Log += d);

let Pages = [];
// les pages existent d'abord en about:blank : attendre qu'elles aient chargé l'app
for (let i = 0; i < 60 && (Pages.length < 2 || Pages.some(p => p.url === 'about:blank')); i++) {
  await Sleep(500);
  try { Pages = (await (await fetch('http://127.0.0.1:9223/json')).json()).filter(p => p.type === 'page'); } catch {}
}
async function Connect(P) {
  const Ws = new WebSocket(P.webSocketDebuggerUrl); await new Promise(r => Ws.onopen = r);
  let Id = 0; const Pend = {}; const Errs = [];
  Ws.onmessage = e => { const M = JSON.parse(e.data); if (M.id && Pend[M.id]) { Pend[M.id](M); delete Pend[M.id]; }
    if (M.method === 'Runtime.exceptionThrown') Errs.push(M.params.exceptionDetails.exception?.description ?? M.params.exceptionDetails.text);
    if (M.method === 'Runtime.consoleAPICalled' && M.params.type === 'error') Errs.push(M.params.args.map(a => a.value ?? a.description).join(' ')); };
  const Cdp = (method, params = {}) => new Promise(r => { const i = ++Id; Pend[i] = r; Ws.send(JSON.stringify({ id: i, method, params })); });
  await Cdp('Runtime.enable');
  const Ev = async x => (await Cdp('Runtime.evaluate', { expression: x, returnByValue: true, awaitPromise: true })).result?.result?.value;
  return { Ws, Cdp, Ev, Errs };
}
let S = null;
for (const P of Pages) { const C = await Connect(P); if (await C.Ev('document.documentElement.dataset.window') === 'settings') S = C; else C.Ws.close(); }
if (!S) { console.log('fenêtre de réglages introuvable', Pages.map(p => p.title)); App.kill(); process.exit(1); }
const Shot = async N => { const R = await S.Cdp('Page.captureScreenshot', { format: 'png' }); fs.writeFileSync(`${Out}/${N}.png`, Buffer.from(R.result.data, 'base64')); };
const Text = () => S.Ev(`document.querySelector('.state')?.innerText + ' | ' + (document.querySelector('.banner')?.innerText ?? 'pas de bandeau') + ' | ' + document.querySelector('footer .msg')?.innerText`);

await Sleep(800);
console.log('1. premier lancement :', JSON.stringify(await Text()));
await Shot('1-premier-lancement');
await S.Ev(`document.querySelector('input[value="base"]').click()`);
await Sleep(200);
console.log('2. Base choisi :', JSON.stringify(await Text()));
await S.Ev(`document.querySelector('.banner .primary').click()`);
await Sleep(700); await Shot('2-telechargement');
console.log('   pendant :', JSON.stringify(await S.Ev(`[...document.querySelectorAll('.pct')].map(e => e.innerText).join(', ')`)));
for (let i = 0; i < 240; i++) { await Sleep(500); if (!(await S.Ev(`!!document.querySelector('.banner')`))) break; }
console.log('3. après téléchargement :', JSON.stringify(await Text()));
await S.Ev(`document.querySelector('footer .primary').click()`);
for (let i = 0; i < 60; i++) { await Sleep(500); if ((await S.Ev(`document.querySelector('.state').innerText`)).startsWith('Prêt')) break; }
await Sleep(300);
console.log('4. après Enregistrer :', JSON.stringify(await Text()));
await Shot('3-pret');
console.log('config.json :', fs.readFileSync(`${Scratch}/appdata/Kanto/config.json`, 'utf8').replace(/\s+/g, ' '));
console.log('modèles :', fs.readdirSync(`${Scratch}/models-vide`).join(', '));
console.log('erreurs JS :', JSON.stringify(S.Errs));
S.Ws.close(); App.kill();
await Sleep(500);
console.log('--- journal app ---\n' + Log.trim());
