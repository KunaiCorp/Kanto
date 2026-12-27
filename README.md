English | [Français](README.fr.md)

<p align="center">
  <img src="app/assets/kanto-logo.svg" width="112" alt="Kanto logo">
</p>

<h1 align="center">Kanto</h1>

<p align="center">
  100% local voice dictation for Windows: double-tap Ctrl, speak, and the text is written into the active window.
</p>

Kanto ("to sing" in Esperanto) transcribes your voice with [Parakeet](https://huggingface.co/nvidia/parakeet-tdt-0.6b-v3) or Whisper, run by [whisper.cpp](https://github.com/ggml-org/whisper.cpp) directly on your machine. No audio or text is sent over the network: the connection is only used to download models and to check for new versions (can be turned off).

<p align="center">
  <img src="app/assets/kanto-demo-en.gif" width="720" alt="Demo: double-tap Ctrl, the HUD follows the dictation and the text is written into the active window">
</p>

## Features

- **Everywhere**: browser, code editor, messaging, terminal, office suite.
- **Sound cue** when listening starts, with adjustable volume.
- **Discreet HUD** that never steals focus, can be moved, and shows the text while you dictate.
- **Processor or graphics card**: Vulkan is used if the driver is present, with the choice guided by a mini-benchmark.
- **Personal dictionary**: proper nouns and jargon are corrected before insertion, filler words removed.
- **Voice commands** to format without touching the keyboard, plus custom commands: a block of text (signature, canned reply) or the Enter key.
- **Corporate networks**: system proxy (PAC, Kerberos/NTLM) or manual proxy, encrypted credentials (DPAPI).
- **French and English**: follows the Windows display language, with a manual override.
- **Portable**: a folder you can copy, no installation.

## Installation

Requirements: 64-bit Windows 10 or 11 and the WebView2 runtime (included in Windows 11).

From the *Releases* page, pick one:

- **Installer**: run `Kanto-<version>-setup.msi` (English setup wizard) or `Kanto-<version>-setup-fr.msi` (French setup wizard). It installs for the current user in `%LOCALAPPDATA%\Programs\Kanto`, without administrator rights. The wizard language does not set the application language.
- **Portable**: unzip `Kanto-<version>.zip` and run `kanto.exe` (instructions in `README.txt`, or `LISEZMOI.txt` in French).

On first launch, download a model from the settings (Parakeet v3 is preselected).

| Model | Size | Use |
|---|---|---|
| Parakeet v3 | 669 MB | **Recommended**: accurate and fast on the processor, language detected automatically |
| Base | 148 MB | Very light, more mistakes |
| Small | 488 MB | Balanced Whisper, transcribes in the app language |
| Large v3 Turbo | 874 MB | Most accurate Whisper, slow without a dedicated graphics card |

## Usage

**Double-tap Ctrl** (or press Ctrl+Alt+Space, depending on the settings), or click the notification area icon, to start and stop listening. Text is inserted at each pause.

Double-clicking the icon opens the settings. Options: stop listening automatically after a delay without speech, launch at sign-in.

### Language

Kanto is available in French and English. By default it follows the Windows display language: French if Windows is in French, English otherwise. The **Language** setting (Automatic / Français / English), first row of the **Dictation** section, lets you choose; it applies on Save. It changes the interface, the tray menu, the HUD, error messages, the Whisper dictation language (Parakeet v3 still auto-detects) and the built-in voice commands.

### Voice commands

Only the commands of the current language are active.

| In English, say | In French, say | Effect |
|---|---|---|
| "new line" | « à la ligne », « retour à la ligne » | Line break |
| "new paragraph" | « nouveau paragraphe » | New paragraph |
| "delete sentence", "delete the sentence", "scratch that" | « efface la phrase », « annule la phrase », « supprime la phrase » | Deletes the last sentence |
| "end dictation", "stop dictation" | « fin de dictée », « arrête la dictée » | Stops listening |

Custom commands and the dictionary do not depend on the language.

### Settings

The settings window has these sections: Recognition, Dictation, Vocabulary, Acceleration, HUD, Network, Storage, Updates.

### Vocabulary

Settings › Vocabulary, applied as soon as you save:

- **Dictionary**: "kionix, kyo nix" → "Kyonix". Whole words, ignoring case and accents. An empty replacement removes the word ("um").
- **Voice commands**: "insert my signature" inserts a text of one or more lines, "send the message" presses Enter. Say the phrase on its own or at the end of a dictation; a one-word command must be said on its own.

### Updates

Once a day Kanto asks GitHub for the latest version number and reports it in the settings and the icon menu. Nothing is installed automatically. Settings › Updates lets you turn this check off.

Tip: Windows may tuck the icon into the `^` menu; drag it onto the taskbar to keep it visible.

## Development

Specifications and design decisions (the "D…" references) are in [`WHITEPAPER.md`](WHITEPAPER.md).

### Structure

| Folder | Contents |
|---|---|
| `core/` | Rust crate `kanto_core`: audio (WASAPI), streaming Silero VAD, whisper.cpp (bindgen FFI, D22), voice commands, insertion, double Ctrl. Independent of the UI, tested with `cargo test -p kanto-core` |
| `app/` | Tauri 2 app: `src/` = Vue 3 + TypeScript HUD, `src-tauri/` = notification area, non-activating HUD window, wiring to `kanto_core` |
| `tools/` | Build preparation, icons, portable version, end-to-end tests |
| `.tools/` | Not versioned: built whisper.cpp v1.9.6 (CPU + Vulkan), CMake, libclang, Vulkan headers |

### Requirements (development machine)

- Rust stable MSVC, Visual Studio 2022 Build Tools, Node.js.
- [Vulkan SDK](https://vulkan.lunarg.com/sdk/home) and Python (for libclang, if LLVM is not installed).
- Once after cloning: `powershell -File tools/setup.ps1` fetches whisper.cpp and builds it in `.tools/` (`-NoVulkan` to do without it, `-Force` to rebuild).

GitHub Actions (`.github/workflows/build.yml`) follows the same recipe on every *push* and *pull request*; a `v<version>` tag creates a draft release with both MSIs, the zip and their SHA-256.

### Portable version (D24)

`powershell -File tools/make-dist.ps1` → `dist/Kanto/`, `dist/Kanto-<version>.zip`, `dist/Kanto-<version>-setup.msi` (English) and `dist/Kanto-<version>-setup-fr.msi` (French) (≈ 21 MB, without models). Copying the folder is enough: Visual C++ runtimes included, Vulkan used only if the driver is present.
- Models: downloaded by the app (Settings…) into `%LOCALAPPDATA%\Kanto\models`, or a folder pointed to by `KANTO_MODELS`. Settings: `%APPDATA%\Kanto\config.json`.

### Run

```bash
cd app
npm install
npx tauri dev                 # development (hot-reloaded HUD)
npx tauri build --no-bundle   # executable: target/release/kanto.exe (+ whisper/ggml DLLs next to it)
```

### Tests

```bash
cargo test -p kanto-core --release            # commands, filter, repetitions, double Ctrl
python tools/e2e-app.py tools/audio/commandes.wav     # full app on a WAV (test window: cargo build --release in tools/input-test)
SCRATCH=<folder> node tools/e2e-settings.mjs         # settings in the real app (WebView2 CDP): first launch, download, save
cargo run -p kanto-core --release --example shortcuts                 # double Ctrl / Ctrl+Alt+Space
cargo run -p kanto-core --release --example download -- <folder> base  # downloader only
```

End-to-end tests isolate `APPDATA` and the models folder: they do not touch the real configuration. To drive the app interface: `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=9223`.

Development variables: `KANTO_MODELS`, `KANTO_FILE` (WAV instead of the microphone), `KANTO_INSERT_CLASS` (inserts only into this window class), `KANTO_AUTOSTART=1`, `KANTO_EXIT_IDLE=1`, `KANTO_SETTINGS=1` (opens the settings), `KANTO_VERSION` (simulated version for the update check).

### Proxy (D27)

Settings › Network. Local test: `PROXY_AUTH=user:pass node tools/test-proxy.mjs 38080` (CONNECT proxy with Basic authentication, logs connections), then `KANTO_PROXY_MODE=manual KANTO_PROXY_URL=127.0.0.1:38080 KANTO_PROXY_USER=user KANTO_PROXY_PASSWORD=pass cargo run -p kanto-core --release --example download -- <folder> --test`.

### Logo (D28)

`python tools/make-icons.py` (Pillow + Edge) regenerates the SVGs, `icon.ico`, `icon.png` and the notification area mask.

## Contributing

See [`CONTRIBUTING.md`](CONTRIBUTING.md). Interactions around the project follow the [code of conduct](CODE_OF_CONDUCT.md).

## License

Copyright (c) 2026 Jeremy CHOMAZ. [GNU Affero General Public License v3.0](LICENSE) (`AGPL-3.0-only`): free to use, modify and redistribute, including commercially, provided that the source code of modified versions is published under the same license, also when they are offered over a network. No warranty.

Versions up to 0.3.1 were released under PolyForm Noncommercial 1.0.0 and remain so.

Third-party components keep their own licenses: see [`THIRD-PARTY-NOTICES.md`](THIRD-PARTY-NOTICES.md).
