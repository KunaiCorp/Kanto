[English](README.md) | Français

<p align="center">
  <img src="app/assets/kanto-logo.svg" width="112" alt="Logo Kanto">
</p>

<h1 align="center">Kanto</h1>

<p align="center">
  Dictée vocale 100 % locale pour Windows : double Ctrl, parlez, le texte s'écrit dans la fenêtre active.
</p>

Kanto (« chanter » en espéranto) transcrit votre voix avec [Parakeet](https://huggingface.co/nvidia/parakeet-tdt-0.6b-v3) ou Whisper, exécutés par [whisper.cpp](https://github.com/ggml-org/whisper.cpp) directement sur votre machine. Aucun audio ni texte n'est envoyé sur le réseau : la connexion ne sert qu'à télécharger les modèles et à chercher les nouvelles versions (désactivable).

<p align="center">
  <img src="app/assets/kanto-demo-fr.gif" width="720" alt="Démo : double Ctrl, le HUD suit la dictée et le texte s'écrit dans la fenêtre active">
</p>

## Fonctionnalités

- **Partout** : navigateur, éditeur de code, messagerie, terminal, suite bureautique.
- **Signal sonore** au début de l'écoute, volume réglable.
- **HUD discret** qui ne vole jamais le focus, déplaçable, avec texte affiché en cours de dictée.
- **Processeur ou carte graphique** : Vulkan utilisé si le pilote est présent, choix guidé par un mini-bench.
- **Dictionnaire personnel** : noms propres et jargon corrigés avant l'insertion, tics de langage retirés.
- **Commandes vocales** pour mettre en forme sans toucher au clavier, et commandes personnalisées : bloc de texte (signature, réponse type) ou touche Entrée.
- **Réseau d'entreprise** : proxy système (PAC, Kerberos/NTLM) ou manuel, identifiants chiffrés (DPAPI).
- **Portable** : un dossier à copier, sans installation.

## Installation

Prérequis : Windows 10 ou 11 64 bits et le runtime WebView2 (inclus dans Windows 11).

Depuis la page *Releases*, au choix :

- **Installateur** : exécuter `Kanto-<version>-setup-fr.msi` (assistant en français) ou `Kanto-<version>-setup.msi` (en anglais) (installation pour l'utilisateur courant dans `%LOCALAPPDATA%\Programs\Kanto`, sans droits administrateur). La langue de l'assistant n'impose pas celle de l'application.
- **Portable** : décompresser `Kanto-<version>.zip` et lancer `kanto.exe` (notice : `LISEZMOI.txt` en français, `README.txt` en anglais).

Au premier lancement, télécharger un modèle depuis les réglages (Parakeet v3 est présélectionné).

| Modèle | Taille | Usage |
|---|---|---|
| Parakeet v3 | 669 Mo | **Recommandé** : précis et rapide sur processeur, langue détectée automatiquement |
| Base | 148 Mo | Très léger, plus d'erreurs |
| Small | 488 Mo | Whisper équilibré, dans la langue de l'application |
| Large v3 Turbo | 874 Mo | Whisper le plus précis, lent sans carte graphique dédiée |

## Utilisation

**Double Ctrl** (ou Ctrl+Alt+Espace, selon les réglages), ou un clic sur l'icône de la zone de notification, active et coupe l'écoute. Le texte est inséré à chaque pause.

Un double-clic sur l'icône ouvre les réglages. Options : arrêt automatique de l'écoute après un délai sans parole, lancement à l'ouverture de session.

### Langue

Kanto est disponible en français et en anglais. Par défaut il suit la langue d'affichage de Windows : français si Windows est en français, anglais sinon. Le réglage **Langue** (Automatique / Français / English), première ligne de la section **Dictée**, permet de choisir ; il s'applique à l'enregistrement. Il change l'interface, le menu de l'icône, le HUD, les messages d'erreur, la langue de dictée de Whisper (Parakeet v3 détecte toujours la langue lui-même) et les commandes vocales intégrées.

### Commandes vocales

Seules les commandes de la langue courante sont actives.

| En français, dites | En anglais, dites | Effet |
|---|---|---|
| « à la ligne », « retour à la ligne » | « new line » | Retour à la ligne |
| « nouveau paragraphe » | « new paragraph » | Nouveau paragraphe |
| « efface la phrase », « annule la phrase », « supprime la phrase » | « delete sentence », « delete the sentence », « scratch that » | Efface la dernière phrase |
| « fin de dictée », « arrête la dictée » | « end dictation », « stop dictation » | Coupe l'écoute |

Les commandes personnalisées et le dictionnaire ne dépendent pas de la langue.

### Réglages

La fenêtre des réglages comporte les sections Reconnaissance, Dictée, Vocabulaire, Accélération, HUD, Réseau, Stockage et Mises à jour.

### Vocabulaire

Réglages › Vocabulaire, appliqué dès l'enregistrement :

- **Dictionnaire** : « kionix, kyo nix » → « Kyonix ». Mots entiers, sans tenir compte des majuscules ni des accents. Un remplacement vide retire le mot (« euh »).
- **Commandes vocales** : « insère ma signature » insère un texte d'une ou plusieurs lignes, « envoie le message » appuie sur Entrée. La phrase se dit seule ou à la fin d'une dictée ; une commande d'un seul mot doit être dite seule.

### Mises à jour

Kanto demande une fois par jour à GitHub le numéro de la dernière version et la signale dans les réglages et le menu de l'icône. Rien n'est installé automatiquement. Réglages › Mises à jour permet de désactiver cette recherche.

Astuce : Windows peut ranger l'icône dans le menu `^` ; la glisser dans la barre des tâches pour la garder visible.

## Développement

Les spécifications et les décisions de conception (les repères « D… ») sont dans [`WHITEPAPER.md`](WHITEPAPER.md).

### Structure

| Dossier | Contenu |
|---|---|
| `core/` | Crate Rust `kanto_core` : audio (WASAPI), VAD Silero en flux, whisper.cpp (FFI bindgen, D22), commandes vocales, insertion, double Ctrl. Indépendant de l'UI, testé avec `cargo test -p kanto-core` |
| `app/` | App Tauri 2 : `src/` = HUD Vue 3 + TypeScript, `src-tauri/` = zone de notification, fenêtre HUD non activante, branchement sur `kanto_core` |
| `tools/` | Préparation du build, icônes, version portable, tests de bout en bout |
| `.tools/` | Non versionné : whisper.cpp v1.9.6 compilé (CPU + Vulkan), CMake, libclang, en-têtes Vulkan |

### Prérequis (poste de dev)

- Rust stable MSVC, Visual Studio 2022 Build Tools, Node.js.
- [SDK Vulkan](https://vulkan.lunarg.com/sdk/home) et Python (pour libclang, si LLVM n'est pas installé).
- Une fois après le clone : `powershell -File tools/setup.ps1` récupère whisper.cpp et le compile dans `.tools/` (`-NoVulkan` pour s'en passer, `-Force` pour recompiler).

GitHub Actions (`.github/workflows/build.yml`) suit la même recette à chaque *push* et *pull request* ; un tag `v<version>` crée un brouillon de release avec les deux MSI, le zip et leurs SHA-256.

### Version portable (D24)

`powershell -File tools/make-dist.ps1` → `dist/Kanto/`, `dist/Kanto-<version>.zip`, `dist/Kanto-<version>-setup.msi` (anglais) et `dist/Kanto-<version>-setup-fr.msi` (français) (≈ 21 Mo, sans modèles). Copier le dossier suffit : runtimes Visual C++ inclus, Vulkan utilisé seulement si le pilote est présent.
- Modèles : téléchargés par l'app (Réglages…) dans `%LOCALAPPDATA%\Kanto\models`, ou dossier pointé par `KANTO_MODELS`. Réglages : `%APPDATA%\Kanto\config.json`.

### Lancer

```bash
cd app
npm install
npx tauri dev                 # développement (HUD rechargé à chaud)
npx tauri build --no-bundle   # exécutable : target/release/kanto.exe (+ DLL whisper/ggml à côté)
```

### Tests

```bash
cargo test -p kanto-core --release            # commandes, filtre, répétitions, double Ctrl
python tools/e2e-app.py tools/audio/commandes.wav     # app complète sur un WAV (fenêtre de test : cargo build --release dans tools/input-test)
SCRATCH=<dossier> node tools/e2e-settings.mjs         # réglages dans l'app réelle (CDP WebView2) : 1er lancement, téléchargement, enregistrement
cargo run -p kanto-core --release --example shortcuts                 # double Ctrl / Ctrl+Alt+Espace
cargo run -p kanto-core --release --example download -- <dossier> base  # téléchargeur seul
```

Les tests de bout en bout isolent `APPDATA` et le dossier des modèles : ils ne touchent pas la configuration réelle. Pour piloter l'interface de l'app : `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=9223`.

Variables de développement : `KANTO_MODELS`, `KANTO_FILE` (WAV au lieu du micro), `KANTO_INSERT_CLASS` (n'insère que dans cette classe de fenêtre), `KANTO_AUTOSTART=1`, `KANTO_EXIT_IDLE=1`, `KANTO_SETTINGS=1` (ouvre les réglages), `KANTO_VERSION` (version simulée pour la recherche de mise à jour).

### Proxy (D27)

Réglages › Réseau. Test local : `PROXY_AUTH=user:pass node tools/test-proxy.mjs 38080` (proxy CONNECT avec authentification Basic, journal des connexions), puis `KANTO_PROXY_MODE=manual KANTO_PROXY_URL=127.0.0.1:38080 KANTO_PROXY_USER=user KANTO_PROXY_PASSWORD=pass cargo run -p kanto-core --release --example download -- <dossier> --test`.

### Logo (D28)

`python tools/make-icons.py` (Pillow + Edge) régénère les SVG, `icon.ico`, `icon.png` et le masque de la zone de notification.

## Contribuer

Voir [`CONTRIBUTING.md`](CONTRIBUTING.md). Les échanges autour du projet suivent le [code de conduite](CODE_OF_CONDUCT.md).

## Licence

Copyright (c) 2026 Jeremy CHOMAZ. [GNU Affero General Public License v3.0](LICENSE) (`AGPL-3.0-only`) : utilisation, modification et redistribution libres, y compris commerciales, à condition de publier le code source des versions modifiées sous la même licence, également quand elles sont proposées à travers un réseau. Aucune garantie.

Les versions jusqu'à la 0.3.1 ont été publiées sous PolyForm Noncommercial 1.0.0 et le restent.

Les composants tiers gardent leur propre licence : voir [`THIRD-PARTY-NOTICES.md`](THIRD-PARTY-NOTICES.md).
