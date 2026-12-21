# Whisper_soft

Dictée vocale **100 % locale** (whisper.cpp) dans n'importe quelle fenêtre Windows, avec un HUD discret. Spécifications et décisions : [`WHITEPAPER.md`](WHITEPAPER.md).

## Structure

| Dossier | Contenu |
|---|---|
| `core/` | Crate Rust `ws_core` : audio (WASAPI), VAD Silero en flux, whisper.cpp (FFI bindgen, D22), commandes vocales, insertion, double Ctrl. Indépendant de l'UI, testé avec `cargo test -p whisper-soft-core` |
| `app/` | App Tauri 2 : `src/` = HUD Vue 3 + TypeScript, `src-tauri/` = zone de notification, fenêtre HUD non activante, branchement sur `ws_core` |
| `spike/` | Mesures et prototypes jetables (bench, insertion, pipeline) : voir `spike/README.md` |
| `mockups/` | Maquettes HTML (HUD) |
| `tools/` | `make-icon.py` (icône), `e2e-app.py` (test de bout en bout de l'app) |
| `.tools/` | Non versionné : whisper.cpp v1.9.6 compilé (CPU + Vulkan), CMake, libclang, en-têtes Vulkan (voir `spike/README.md`) |

## Prérequis (poste de dev)

- Rust stable MSVC, Visual Studio 2022 Build Tools, Node.js.
- `.tools/build-vk` (build whisper.cpp) et `.tools/libclang` : produits pendant le spike, recette dans `spike/README.md` § « Build Vulkan sans SDK ».
- Modèles dans `spike/models` (`bash spike/dl.sh`) ou le dossier pointé par `WHISPER_SOFT_MODELS` : `ggml-small.bin`, `ggml-base.bin`, `ggml-silero-v5.1.2.bin`.

## Lancer

```bash
cd app
npm install
npx tauri dev                 # développement (HUD rechargé à chaud)
npx tauri build --no-bundle   # exécutable : target/release/whisper-soft.exe (+ DLL whisper/ggml à côté)
```

Utilisation : **double Ctrl** (ou clic gauche sur l'icône de la zone de notification) active / coupe l'écoute. Le texte est inséré dans la fenêtre active à chaque pause. Commandes : « à la ligne », « nouveau paragraphe », « annule la phrase », « fin de dictée ». L'icône peut être rangée dans le menu ^ de la zone de notification par Windows : la glisser dans la barre pour la garder visible.

## Tests

```bash
cargo test -p whisper-soft-core --release            # commandes, filtre, répétitions, double Ctrl
python tools/e2e-app.py spike/audio/commandes.wav     # app complète sur un WAV, insertion dans une fenêtre de test
```

Variables de développement : `WHISPER_SOFT_MODELS`, `WHISPER_SOFT_FILE` (WAV au lieu du micro), `WHISPER_SOFT_INSERT_CLASS` (n'insère que dans cette classe de fenêtre), `WHISPER_SOFT_AUTOSTART=1`, `WHISPER_SOFT_EXIT_IDLE=1`.
