// Mini-bench automatique (D18) dans l'app réelle : 1er lancement sans bench.json → mesure en arrière-plan,
// affichage dans les réglages (CDP WebView2, port 9223), puis bouton « Mesurer à nouveau »
import fs from 'fs';

// racine du dépôt, quel que soit le nom du dossier
const Root = decodeURIComponent(new URL('../', import.meta.url).pathname).replace(/^\/([A-Za-z]:)/, '$1').replace(/\/$/, '');
const Scratch = process.env.SCRATCH;
const Out = `${Scratch}/ws-settings`;
fs.mkdirSync(Out, { recursive: true });
const Sleep = ms => new Promise(r => setTimeout(r, ms));
// L'app est lancée par tools/e2e-bench.sh (bash) : quand node lançait l'app ET pilotait son CDP, la mesure ne se
// terminait jamais (non expliqué ; lancée par bash avec le même client CDP, elle passe en 10 s)
const App = { kill: () => {} };
let ExitInfo = null;
const ReadLog = () => fs.existsSync(`${Out}/app.log`) ? fs.readFileSync(`${Out}/app.log`, 'utf8') : '';

// 1. sans client CDP : un client CDP connecté pendant la mesure l'a empêchée de finir (cause non trouvée, cas
//    propre aux tests ; en lancement normal la mesure passe en ~10 s, réglages ouverts ou non)
const BenchFile = `${Scratch}/appdata-bench/Kanto/bench.json`;
const T0 = Date.now();
while (!fs.existsSync(BenchFile) && Date.now() - T0 < 90000) await Sleep(500);
console.log(`mesure automatique : ${fs.existsSync(BenchFile) ? 'terminée' : 'ABSENTE'} après ${((Date.now() - T0) / 1000).toFixed(1)} s`);
await Sleep(1000);
// 2. lecture de l'interface
let Pages = [];
let S;
for (let Try = 0; Try < 20 && !S; Try++) {
await Sleep(500);
try { Pages = (await (await fetch('http://127.0.0.1:9223/json')).json()).filter(p => p.type === 'page'); } catch { continue; }
for (const P of Pages) {
  const Ws = new WebSocket(P.webSocketDebuggerUrl); await new Promise(r => Ws.onopen = r);
  let Id = 0; const Pend = {}; const Errs = [];
  Ws.onmessage = e => { const M = JSON.parse(e.data); if (M.id && Pend[M.id]) Pend[M.id](M);
    if (M.method === 'Runtime.exceptionThrown') Errs.push(M.params.exceptionDetails.exception?.description ?? M.params.exceptionDetails.text); };
  const Cdp = (method, params = {}) => new Promise(r => { const i = ++Id; Pend[i] = r; Ws.send(JSON.stringify({ id: i, method, params })); });
  await Cdp('Runtime.enable');
  const Ev = async x => (await Cdp('Runtime.evaluate', { expression: x, returnByValue: true, awaitPromise: true })).result?.result?.value;
  // l'autre page (HUD) reste connectée : la fermer pendant la mesure a coïncidé avec un mini-bench qui ne finit jamais
  if (await Ev('document.documentElement.dataset.window') === 'settings') S = { Ws, Cdp, Ev, Errs };
}
}
if (!S) { console.log('réglages introuvables', Pages.map(p => p.url)); App.kill(); process.exit(1); }
const Accel = () => S.Ev(`(() => { const H = [...document.querySelectorAll('h2')].find(h => h.innerText === 'Accélération'); return H?.nextElementSibling?.innerText.replace(/\\n+/g, ' / ') })()`);
const Shot = async N => {
  await S.Ev(`[...document.querySelectorAll('h2')].find(h => h.innerText === 'Accélération').scrollIntoView()`);
  const R = await S.Cdp('Page.captureScreenshot', { format: 'png' }); fs.writeFileSync(`${Out}/${N}.png`, Buffer.from(R.result.data, 'base64'));
};
await Sleep(800);
console.log('fin :', await Accel());
await Shot('6-bench-resultat');
console.log('bench.json :', fs.existsSync(`${Scratch}/appdata-bench/Kanto/bench.json`) ? JSON.stringify(JSON.parse(fs.readFileSync(`${Scratch}/appdata-bench/Kanto/bench.json`, 'utf8')).entries.map(e => [e.label, e.ms])) : 'ABSENT');
console.log('erreurs JS :', JSON.stringify(S.Errs));
S.Ws.close(); App.kill(); await Sleep(400);
console.log('--- journal ---\n' + ReadLog().split('\n').filter(l => !l.startsWith('ggml_vulkan')).join('\n').trim());
