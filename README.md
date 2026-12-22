# Kanto

Dictée vocale **100 % locale** (whisper.cpp) dans n'importe quelle fenêtre Windows, avec un HUD discret. Spécifications et décisions : [`WHITEPAPER.md`](WHITEPAPER.md).

## Structure

| Dossier | Contenu |
|---|---|
| `core/` | Crate Rust `kanto_core` : audio (WASAPI), VAD Silero en flux, whisper.cpp (FFI bindgen, D22), commandes vocales, insertion, double Ctrl. Indépendant de l'UI, testé avec `cargo test -p kanto-core` |
| `app/` | App Tauri 2 : `src/` = HUD Vue 3 + TypeScript, `src-tauri/` = zone de notification, fenêtre HUD non activante, branchement sur `kanto_core` |
| `spike/` | Mesures et prototypes jetables (bench, insertion, pipeline) : voir `spike/README.md` |
| `mockups/` | Maquettes HTML (HUD) |
| `tools/` | `make-icon.py` (icône), `e2e-app.py` (test de bout en bout de l'app) |
| `.tools/` | Non versionné : whisper.cpp v1.9.6 compilé (CPU + Vulkan), CMake, libclang, en-têtes Vulkan (voir `spike/README.md`) |

## Prérequis (poste de dev)

- Rust stable MSVC, Visual Studio 2022 Build Tools, Node.js.
- `.tools/build-dl` (build whisper.cpp utilisé par l'app, `tools/build-whisper-dist.cmd`) et `.tools/libclang` ; `.tools/build-vk` (build natif du spike, recette dans `spike/README.md` § « Build Vulkan sans SDK »).

## Version portable (D24)

`powershell -File tools/make-dist.ps1` → `dist/Kanto/` et `dist/Kanto-<version>.zip` (≈ 21 Mo, sans modèles). Copier le dossier suffit : runtimes Visual C++ inclus, Vulkan utilisé seulement si le pilote est présent.
- Modèles : téléchargés par l'app (Réglages…) dans `%LOCALAPPDATA%\Kanto\models`, ou dossier pointé par `KANTO_MODELS`. Réglages : `%APPDATA%\Kanto\config.json`.

## Lancer

```bash
cd app
npm install
npx tauri dev                 # développement (HUD rechargé à chaud)
npx tauri build --no-bundle   # exécutable : target/release/kanto.exe (+ DLL whisper/ggml à côté)
```

Utilisation : **double Ctrl** (ou Ctrl+Alt+Espace selon les réglages) (ou clic gauche sur l'icône de la zone de notification) active / coupe l'écoute. Le texte est inséré dans la fenêtre active à chaque pause. Commandes : « à la ligne », « nouveau paragraphe », « annule la phrase », « fin de dictée ». L'icône peut être rangée dans le menu ^ de la zone de notification par Windows : la glisser dans la barre pour la garder visible.

## Tests

```bash
cargo test -p kanto-core --release            # commandes, filtre, répétitions, double Ctrl
python tools/e2e-app.py spike/audio/commandes.wav     # app complète sur un WAV, insertion dans une fenêtre de test
SCRATCH=<dossier> node tools/e2e-settings.mjs         # réglages dans l'app réelle (CDP WebView2) : 1er lancement, téléchargement, enregistrement
cargo run -p kanto-core --release --example shortcuts                 # double Ctrl / Ctrl+Alt+Espace
cargo run -p kanto-core --release --example download -- <dossier> base  # téléchargeur seul
```

Les tests de bout en bout isolent `APPDATA` et le dossier des modèles : ils ne touchent pas la configuration réelle. Pour piloter l'interface de l'app : `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=9223`.

Variables de développement : `KANTO_MODELS`, `KANTO_FILE` (WAV au lieu du micro), `KANTO_INSERT_CLASS` (n'insère que dans cette classe de fenêtre), `KANTO_AUTOSTART=1`, `KANTO_EXIT_IDLE=1`, `KANTO_SETTINGS=1` (ouvre les réglages).

## Proxy (D27)

Réglages › Réseau. Test local : `PROXY_AUTH=user:pass node tools/test-proxy.mjs 38080` (proxy CONNECT avec authentification Basic, journal des connexions), puis `KANTO_PROXY_MODE=manual KANTO_PROXY_URL=127.0.0.1:38080 KANTO_PROXY_USER=user KANTO_PROXY_PASSWORD=pass cargo run -p kanto-core --release --example download -- <dossier> --test`.

## Logo (D28)

`python tools/make-icons.py` (Pillow + Edge) régénère les SVG, `icon.ico`, `icon.png` et le masque de la zone de notification.
