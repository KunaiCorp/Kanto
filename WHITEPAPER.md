# Kanto: development whitepaper

> Living document. Status: **D1 to D39 validated; version 1.2.0 (portable and MSI)** (27/12/2026).

## 1. Vision and scope

Windows application that runs **speech recognition locally** (Parakeet by default, Whisper optional) (nothing sent over the network) and shows up as a discreet **HUD** above other windows. A global shortcut triggers dictation; the recognized text is **inserted into the window that has focus**, whatever it is (browser, VS Code, Teams, terminal, Office…).

### 1.1 Goals
- 100% local speech-to-text, usable in any application.
- A HUD that never steals focus from the target window.
- Low perceived latency (text available < ~1 s after the end of speech on models suited to the hardware).
- French first, multilingual possible.

### 1.2 Out of scope (to be confirmed)
- Transcription of long audio/video files.
- Translation, summarization (possible v2).

## 2. Architecture

**Stack (D2)**: Tauri 2. Rust core (audio, VAD, inference, shortcuts, insertion, Win32 API through `windows`/`windows-sys`), HUD UI in TypeScript in WebView2 (natively present on Windows 10/11). Target binary ~10 MB excluding models.

Components (D7–D11 validated):

| Component | Role | Proposed implementation | Phase |
|---|---|---|---|
| Audio capture | Microphone → 16 kHz mono PCM | WASAPI (`cpal` crate or native call), internal resampling | MVP |
| VAD | Detects start/end of speech | Silero VAD built into whisper.cpp (~1 MB GGML model) | MVP |
| Inference | Audio segment → text | whisper.cpp (parakeet and whisper engines, D22, D30), dedicated threads, model loaded in memory | MVP |
| Insertion | Text → foreground window | `SendInput` Unicode / clipboard (D5) | MVP |
| Shortcuts | Start / stop listening | `RegisterHotKey` (toggle); low-level keyboard hook if push-to-talk is added | MVP |
| HUD | State, microphone level, partial text | Vue 3 + TS (D9), transparent Tauri window, always on top, `WS_EX_NOACTIVATE` + `WS_EX_TOOLWINDOW` (does not steal focus, absent from the taskbar) | MVP |
| Notification area | Menu, settings, quit | Tauri tray icon | MVP |
| Model management | Download, verification, choice | HTTPS download (Hugging Face `ggml-*`), SHA-256 verified, `%LOCALAPPDATA%\Kanto\models` | MVP |
| Settings | Language, model, shortcut, VAD thresholds | Tauri settings window, JSON in `%APPDATA%\Kanto` | MVP |

State (1.2.0): all the components above are in place, as well as the mini-benchmark (D18), the movable capsule (D16), the proxy (D27), the installer (D29), the listening start sound (D31), automatic stop (D33), launch at sign-in (D34), the interface animations (D35), the dictionary (D36), custom commands (D37) the update notice (D38) and the French / English interface (D39).

Checks: `cargo test --release -p kanto -p kanto-core` (28 tests, plus one network test ignored by default); `tools/e2e-app.py` (WAV instead of the microphone: text received by the target window identical to the expected document, commands included, focus kept); `tools/e2e-settings.mjs` (first launch, download, save, engine ready).

Flow (hands-free mode, D4 + D7): shortcut → listening active → Silero VAD detects a sentence (partial text shown in the HUD while speaking) → end of speech (~700 ms of silence, adjustable) → inference → anti-hallucination filter → dictionary (§ 7.2) → voice commands (§ 7.1, § 7.2) → insertion into the foreground window → back to listening.


## 3. Recognition engine

### 3.0 Current engine (D30)

**Parakeet TDT 0.6B v3** (q8_0, 669 MB), run by the parakeet engine of whisper.cpp 1.9.6, is used for both the final text and the partial text: the weights are loaded once, each use has its own compute state. On the development machine (CPU), 0.3 to 0.6 s per dictated sentence; the iGPU is 2 to 3 times slower than the CPU there. The language is detected by the model and cannot be forced. The Whisper models (Base, Small, Large v3 Turbo) remain available, in the application language (D39), with the partial text produced by Base.

The rest of this section retraces the measurements and decisions made with Whisper.

**D3** (binding clarified by D22): whisper.cpp, quantized GGML models. Backends detected at startup: CUDA (NVIDIA) > Vulkan (iGPU / AMD / Intel GPU) > AVX2 CPU. The default model will be chosen from measurements (spike), not estimates.

Known risk: Whisper "hallucinates" on silence or noise (« Sous-titres réalisés par… » ("Subtitles by…"), « Merci d'avoir regardé » ("Thanks for watching")). Countermeasure: only transcribe segments validated by the VAD + a list of filtered parasitic phrases + a `no_speech_prob` threshold.

### 3.1 Reference hardware (development machine)
| Item | Value |
|---|---|
| CPU | Intel Core i5-10400H (4 cores / 8 threads, AVX2) |
| GPU | Intel UHD Graphics (iGPU), no NVIDIA GPU |
| RAM | 32 GB |

### 3.2 Spike measurements (details and reproduction: `spike/README.md`, in Git history, tag `v0.3.0`)

Sentences of 4 to 6.4 s (synthetic French voice), model already loaded, CPU 8 threads:

| Model | Latency per sentence (`-ac 384`, greedy) | WER | Verdict on this machine |
|---|---|---|---|
| base (141 MB) | 0.42 s | 6 to 11% | fast, visible errors |
| **small (465 MB)** | **1.30 s** | 5.9% | **best trade-off** |
| medium-q5_0 | 5.2 s (`-ac 512`) | 3.6 to 4.7% | too slow |
| large-v3-turbo-q8_0 | 6.3 s (`-ac 512`) | 1.5 to 3.6% | too slow here, target for PCs with a dedicated GPU |

Findings:
- Reduced audio context (`audio_ctx` computed from the segment duration) and greedy decoding divide latency by 4 (small: 5.6 s → 1.3 s) with no measured loss.
- Vulkan on the Intel UHD iGPU is **slower** than the CPU (small 1.86 s vs 1.75 s; turbo 8.9 s vs 6.3 s): the presence of a GPU is not enough to choose it.
- q5 models are slower than f16 / q8 on this CPU (dequantization); only their size is smaller.
- Silero VAD removes the « [Musique] » ("[Music]") hallucination produced on 12 s of noise, and correctly splits 5 sentences separated by 1.2 s.
- Estimated perceived latency on this machine: end of speech + 0.7 s (VAD silence) + 1.3 s (small) ≈ **2 s** before insertion. To be confirmed with a real voice on a microphone.

### 3.3 In-process pipeline (spike phase 2, details: `spike/README.md`, in Git history)

Measured end to end on a file replayed in real time (synthetic voice): **1.8 s between the end of speech and the inserted text** (700 ms of silence + 1.1 s of small inference); base partials at 250–370 ms (+40 ms on the final); VAD 0.46 ms per 32 ms frame; end-to-end insertion identical to the produced text, commands included.

**D22 (validated, clarifies D3)**: direct binding to whisper.cpp (DLL, bindgen bindings on `whisper.h`) instead of whisper-rs: whisper-rs 0.16 bundles whisper.cpp 1.8.3, without streaming VAD (`whisper_vad_detect_speech_no_reset`) or recent fixes. The whisper.cpp build (CPU + Vulkan) becomes a step of the app build.

**D23 (validated)**: inference safeguards: `audio_ctx` floor of 384 frames, `max_tokens` = 10 per second of audio + 10, reduction of repetitions in the text. Without them: 1.3 s partials in a loop, an 8.6 s final on a 1.2 s segment, repeated commands.

**D17 (validated, replaced by D30 for the default model)**: default model `small` (f16), CPU, all logical threads, greedy decoding, `audio_ctx` = segment duration × 50 + 64 frames; `base` offered as a "fast" mode; `large-v3-turbo-q8_0` for machines with a dedicated GPU.

**D18 (validated, clarifies D3)**: the backend is chosen by a mini-benchmark (one reference sentence, ~5 s) on first launch and whenever a GPU change is detected: CPU and every available GPU, the fastest wins. The CUDA > Vulkan > CPU order is only used to break ties.

**D19 (validated, clarifies D14)**: on this machine, rerunning `small` every second for the partial text is impossible (1.3 s per pass). Proposal: partial text produced by `base` (0.42 s) at low priority, never ahead of the final transcription; automatically disabled if the first-launch benchmark gives `base` > 0.5 × real time.

## 4. Audio capture

Default Windows microphone or chosen microphone, read through WASAPI (`cpal`). The signal is downmixed to 16 kHz mono (low-pass then linear interpolation) and split into blocks of 512 samples (32 ms) for the VAD. The stream is only open while listening. Segmentation: 320 ms kept before the start of speech, end after the configured pause (700 ms), segment cut at 28 s, less than 250 ms of voice ignored. When the start sound is on, its interval is ignored (D31).

## 5. HUD (interface)

Design guidelines: native Windows 11 (Fluent): Segoe UI Variable, Mica/flyout surfaces, 8 px radius, Windows accent color, light/dark theme following the system. The HUD never takes focus (§ 2).

States to represent: idle (not listening), listening, speech detected (microphone level + partial text), transcribing, inserted, administrator window (Ctrl+V), error (no microphone).

Clickable mockup (`mockups/hud-v1.html`, in Git history) (scripted demo, no real transcription). Three directions:

| Direction | Principle | Idle |
|---|---|---|
| A · Capsule | Pill centered above the taskbar: state, level, partial text on one line | Microphone dot |
| B · At the cursor | Bubble under the target window's caret (UI Automation, mouse fallback) | Nothing (notification area icon) |
| C · Edge + panel | Thin border at the top of the screen + corner panel with the history of inserted sentences | Reduced panel |

Technical point: whisper.cpp does not stream partial results continuously. Partial text is obtained by rerunning inference on the current buffer every ~1 s; CPU cost to be measured during the spike.

Validated choices:

- **D12** Direction A (capsule). B and C remain in the mockup, marked "rejected".
- **D13** Idle: nothing on screen, the notification area icon carries the state (color + glyph).
- **D14** Partial text enabled by default, automatically turned off if inference falls behind (queue > 1 segment or partial rerun > ~70% of real time), configurable.
- **D16** Capsule on the active window's screen, movable with the mouse, position remembered per screen (monitor identifier + resolution).
- **D35** Transitions between states (see the log).

## 6. Text insertion into the target window

**D5**: hybrid. By default, simulated Unicode typing (`SendInput` + `KEYEVENTF_UNICODE`, does not write to the clipboard). Beyond a length threshold, or for applications listed as uncooperative, clipboard + Ctrl+V, then restoration of the previous clipboard content.

Spike measurements (12/12 automated tests OK): faithful Unicode typing (accents, « », œ, surrogate-pair emoji, line breaks), ~580 characters/s; pasting 1,060 characters in 44 ms; clipboard saved then restored (7 formats); pasted text carries the `ExcludeClipboardContentFromMonitorProcessing`, `CanIncludeInClipboardHistory = 0` and `CanUploadToCloudClipboard = 0` formats (absent from Win+V history and cloud sync). Our simulated keystrokes carry a `dwExtraInfo` marker that the double Ctrl hook ignores.

**D20 (validated, clarifies D5)**: simulated typing up to 200 characters (~0.35 s), clipboard beyond; clipboard restored 300 ms after Ctrl+V; post-processing before insertion: capital letter at the start of a sentence, space between two sentences inserted in succession.

Windows limitation (UIPI): a non-elevated process cannot inject into a window running as administrator. Handling (**D10**): detection of an elevated target window before insertion (integrity level of the foreground window's process), text placed on the clipboard and a HUD message "Administrator window: press Ctrl+V to paste". A "run as administrator" option and `uiAccess`: outside the MVP.

## 7. Shortcuts and dictation modes

**D4**: hands-free from the MVP. A global shortcut starts / stops listening; the VAD splits speech into sentences.

**D15** Default shortcut: **double-tap Ctrl** (configurable). Detection by low-level keyboard hook (`WH_KEYBOARD_LL`): two presses + releases of Ctrl within 400 ms, with no other key between them, Ctrl not held (> 300 ms = ignored). Classic combinations (`RegisterHotKey`) remain available in the settings.

Known limitations:
- Possible conflict with apps that already use double Ctrl (e.g. JetBrains "Run Anything"): the setting lets you change it.
- UIPI: when an administrator window has focus, the hook does not receive keystrokes; listening is then stopped with the voice command « arrête l'écoute » ("stop listening") or the notification area icon. Push-to-talk and simple toggle: v1 (same pipeline, without VAD).

### 7.1 Voice commands (D11, MVP; list revised by D21)

**Current built-in commands** (D21, D39): only those of the current language are active.

| French | English | Action |
|---|---|---|
| « à la ligne », « retour à la ligne » | "new line" | New line |
| « nouveau paragraphe » | "new paragraph" | New paragraph |
| « efface la phrase », « annule la phrase », « supprime la phrase » | "delete sentence", "delete the sentence", "scratch that" | Delete the last sentence |
| « fin de dictée », « arrête la dictée » | "end dictation", "stop dictation" | Stop listening |

**D21 (validated)**: the spike shows that « efface ça » ("delete that"; heard as « et façon », « et face la phrase », « il fait la phrase ») and « arrête l'écoute » ("stop listening"; heard as « arrête les coups / les coudes ») are poorly recognized, even by large-v3-turbo and with an initial prompt. Proposed list: « à la ligne » / « retour à la ligne », « nouveau paragraphe », **« annule la phrase »** (aliases « supprime la phrase », « efface la phrase »), **« fin de dictée »** (alias « arrête la dictée »). Matching on the folded form (no accents or punctuation) with edit distance ≤ 15% of the command (max 2): accepts « A la ligne, », « nouveau paragrafe », « Nouveaux paragraphes », « fin de dicter », « Suprime la phrase », rejects « relire la phrase », « à la plage ». Validated end to end on `commandes.wav`.

Initial list (replaced by D21):

Fixed set, in French, recognized after transcription (normalized text: lowercase, without stray punctuation or accents).

| Spoken command | Action | Detection rule |
|---|---|---|
| « à la ligne » ("new line") | Enter (`Shift+Enter` optional for messaging apps) | Whole segment or end of segment |
| « nouveau paragraphe » ("new paragraph") | Two line breaks | Whole segment or end of segment |
| « efface ça » ("delete that") | Deletes the last insertion (N backspaces) | Whole segment, only if the foreground window has not changed since the insertion |
| « arrête l'écoute » ("stop listening") | Stops listening | Whole segment |

A command in the middle of a sentence remains text (avoids accidental triggering).

### 7.2 Personal vocabulary (D36, D37)

- **Dictionary**: list of heard variants → replacement. Whole words, comparison ignoring case and accents, longest expression first, single pass. An empty replacement removes the word and rejoins the punctuation. Also applied to the partial text, and before commands.
- **Custom commands**: phrase → block of text, Enter key, or a Kanto command. Same position rules as § 7.1, but a one-word command must make up the whole segment. A single mistake is tolerated from 14 letters, none below: with 15%, « la signature » ("the signature") triggered « ma signature » ("my signature"). At equal distance, the longest command wins, then the custom one.
- A multi-line block is always pasted (never typed), otherwise Enter would send the message in a messaging app. The Enter key ignores the Shift+Enter option.
- The rules are read for every sentence: no engine reload.

## 8. Configuration and storage

| Item | Location | Details |
|---|---|---|
| Settings | `%APPDATA%\Kanto\config.json` | JSON (camelCase), atomic write (temporary file + rename), missing values = defaults, validation on load (unknown model → Parakeet v3, pause clamped to 300–2000 ms, automatic stop capped at 600 s) |
| Models | `%LOCALAPPDATA%\Kanto\models` (configurable) | `ggml-<key>.bin`; downloaded from Hugging Face into `<file>.part`, size and SHA-256 checked against the embedded catalog, then renamed; "installed" = exact size |

Exposed settings ("Settings…" window from the notification area): language (Automatic / Français / English, first row of the "Dictation" section, default Automatic, D39), main model (Parakeet v3 recommended, Base, Small, Large v3 Turbo), live text during dictation, microphone (WASAPI list or Windows default), shortcut (double Ctrl or Ctrl+Alt+Space through `RegisterHotKey`, refused if already taken), end-of-sentence pause, "new line" as Shift+Enter (D11), acceleration (D18), sound volume (D31), automatic stop of listening (D33), launch at sign-in (D34), dictionary and custom commands (D36, D37), update notice (D38), proxy (D27), models folder (read-only in the UI for now).

The window's sections are Recognition, Dictation, Vocabulary, Acceleration, HUD, Network, Storage and Updates.

Behaviour:
- First launch or required models missing: engine in "setup needed" state, settings window open with a "Models to download" banner (670 MB for the default configuration). Double Ctrl opens the settings as long as the engine is not ready.
- Saving reloads the engine only if an engine parameter changes (model, live text, microphone, pause, Shift+Enter, folder); the shortcut changes on the fly. The old engine is released before the new one is loaded.
- The language applies on Save (D39).
- A model used by the saved settings cannot be deleted.
- Notification area: click = start / stop listening (after the Windows double-click delay), double-click = open the settings.

## 9. Security and privacy

- Audio and text stay on the machine. The network is only used to download models, test the connection and check for a new version (D38, one request a day to GitHub, can be turned off): GitHub sees the IP address and the Kanto version, nothing else.
- Models downloaded over HTTPS (Windows certificate store), size and SHA-256 verified.
- Proxy password encrypted with DPAPI; the interface never reads it back.
- Text pasted through the clipboard is excluded from Win+V history and synchronization, and the previous content is restored.
- `%LOCALAPPDATA%\Kanto\journal.log` contains the dictated text (local, reset above 1 MB); the content of custom blocks is not added to it.
- The application runs without elevation; it injects nothing into an administrator window (D10).
- Reporting a vulnerability: [`SECURITY.md`](SECURITY.md).

## 10. Packaging, installation, updates

`tools/setup.ps1` builds whisper.cpp, `tools/make-dist.ps1` produces the portable zip (D24) and the per-user MSI (D29), with the licenses: `LICENSE`, `THIRD-PARTY-NOTICES.md` and `THIRD-PARTY-LICENSES.txt` (generated by `tools/make-licenses.mjs`). There is one MSI per installer wizard language, `Kanto-<version>-setup.msi` (English) and `Kanto-<version>-setup-fr.msi` (French); the portable zip contains `README.txt` and `LISEZMOI.txt`. GitHub Actions redoes this build on every *push*; a `v<version>` tag creates a draft release with the SHA-256. The binaries are not signed. No automatic update: a new version is reported (D38), to be installed over the old one.

## 11. Roadmap

| Phase | Contents |
|---|---|
| Spike, MVP | **done** (spike code in Git history) |
| 0.3.x | **released**: Parakeet v3, portable and MSI, settings, fixed voice commands |
| 1.0 | Automatic stop, launch at sign-in, double-click on the icon, settings and HUD animations |
| 1.1 | Personal dictionary, custom commands and text blocks, update notice |
| 1.2 | French / English interface, dictation and voice commands; public documentation and code in English |
| 1.x | Push-to-talk and toggle, refined GPU acceleration |
| v2 | Elevated launch option or `uiAccess` (signed exe, Program Files) |

## 12. Decision log

| ID | Decision | Status |
|---|---|---|
| D1 | Local Windows application, Whisper run on the machine, HUD + insertion into the active window | **validated** |
| D2 | Tauri 2 stack: Rust core + TypeScript HUD UI (WebView2) | **validated** |
| D3 | whisper.cpp engine (whisper-rs), automatic backends CUDA > Vulkan > AVX2 CPU, quantized GGML models | **validated** |
| D4 | Hands-free dictation (VAD) from the MVP; push-to-talk and toggle in v1 | **validated** |
| D5 | Hybrid insertion: SendInput Unicode by default, clipboard + Ctrl+V (restored) for long texts / listed apps | **validated** |
| D6 | Personal use first (i5 machine + Intel iGPU), designed to be distributable later | **validated** |
| D7 | Hands-free: insertion sentence by sentence at each pause (~700 ms, adjustable), partial text in the HUD | **validated** |
| D8 | Silero VAD built into whisper.cpp | **validated** |
| D9 | Vue 3 + TypeScript UI | **validated** |
| D10 | Elevated target window: detection, text to clipboard + HUD warning; elevation / uiAccess outside the MVP | **validated** |
| D11 | Fixed voice commands in the MVP (à la ligne, nouveau paragraphe, efface ça, arrête l'écoute), recognized as a whole segment or at the end of a segment; « efface ça » only if the window has not changed; Shift+Enter option | **validated** |
| D12 | HUD direction A: capsule above the taskbar | **validated** |
| D13 | Idle: nothing on screen, state carried by the notification area icon | **validated** |
| D14 | Partial text by default, automatic cut-off if inference falls behind (thresholds to be confirmed in the spike) | **validated** |
| D15 | Default shortcut: double Ctrl (low-level hook, < 400 ms), configurable; inoperative on an admin window (UIPI) | **validated** |
| D16 | Capsule on the active window's screen, movable, position remembered per screen | **validated** |
| D17 | Default model small f16, CPU, greedy, dynamic audio_ctx (1.3 s per 6 s sentence on the development machine); base = fast mode; turbo q8 if dedicated GPU | **validated** |
| D18 | Backend chosen by mini-benchmark on first launch and on GPU change (Intel iGPU Vulkan slower than the CPU) | **validated** |
| D19 | Partial text produced by base at low priority, cut off if base > 0.5 × real time | **validated** |
| D20 | Simulated typing ≤ 200 characters, clipboard beyond, restore at 300 ms, initial capital + space between sentences | **validated** |
| D21 | Revised commands: à la ligne, nouveau paragraphe, annule la phrase, fin de dictée; edit tolerance ≤ 15% | **validated** |
| D22 | Direct binding to whisper.cpp 1.9.6 (bindgen) instead of whisper-rs (1.8.3, no streaming VAD) | **validated** |
| D23 | Inference safeguards: audio_ctx ≥ 384, max_tokens 10/s + 10, repetition reduction | **validated** |
| D24 | Portable version: self-contained folder (`tools/make-dist.ps1` → `dist/Kanto` + zip), ggml backends loaded on demand (`GGML_BACKEND_DL`, CPU variants SSE4.2 → AVX-512, optional Vulkan), bundled VC++/OpenMP runtimes; settings and models stay in AppData | **validated** |
| D25 | Windows 11 Notepad: always paste (VK_PACKET typing arrives there as dots); `PASTE_CLASSES` list | **validated** |
| D26 | Product name: **Kanto** ("to sing" in Esperanto), formerly Whisper_soft. Renamed: exe `kanto.exe`, crates `kanto-core` / `kanto_core`, variables `KANTO_*`, identifier `fr.chomaz.kanto`, folders `%APPDATA%\Kanto` and `%LOCALAPPDATA%\Kanto` (moved from `Whisper_soft` on first launch). Repository folder: `C:\dev\Kanto` (renamed on 22/12/2026, formerly `C:\dev\Whisper_soft`). Kept: mentions of the old name in the spike and the v1 mockup. Test scripts compute the repository root from their location | **validated** |
| D27 | Download proxy (corporate): WinHTTP instead of ureq. Modes "Windows settings" (default: fixed address, PAC script, WPAD), "manual" (http://host:port) or "none". Proxy authentication through the Windows session (Kerberos / NTLM) or user name + password (Basic, NTLM, Negotiate), password DPAPI-encrypted in config.json. Certificates verified by the Windows store (TLS-inspecting proxies accepted). "Test connection" button; the download uses the displayed settings, so you can download before the first save. SOCKS not supported | **validated** |
| D28 | Logo: a bold K crossed by a wave (the voice), white on a coral tile `#d9480f`. Single source: `tools/make-icons.py` (SVG in `app/assets`, `icon.ico` 16 to 256 px with a simplified variant up to 32 px, notification area mask). Near the clock: single-color logo, grey when idle, dimmed grey while loading, blue when listening, red on error. The interface keeps the Windows blue | **validated** |
| D29 | Per-user MSI installer: `%LOCALAPPDATA%\Programs\Kanto`, without administrator rights. Tauri WiX template adapted in `app/src-tauri/wix/main.wxs` (the original one forces Program Files). A former machine-wide installation is not removed automatically: uninstall it first | **validated** |
| D30 | Parakeet TDT 0.6B v3 (q8_0, parakeet engine of whisper.cpp): default model, final text and partial text (same weights, two compute states). Observed with a real voice to be far better than Whisper. Whisper models are still offered (partial by base). Replaces D17 for the default model and clarifies D19. Limitation: language detected, not configurable | **validated** |
| D31 | Sound when listening starts (`sound/on.mp3`, adjustable volume, 0 = muted). The microphone hears it and Parakeet transcribed it as "Yeah": the first ~0.9 s (audible part + 250 ms) are ignored. No end sound | **validated** |
| D32 | **AGPL-3.0-only** license from 0.4.0 (previously PolyForm Noncommercial 1.0.0). Contributions keep the relicensing right granted to the author | **validated** |
| D33 | Automatic stop of listening after N seconds without engine activity (no state change: neither speech nor transcription), adjustable from 5 s to 10 min, 0 = never (default). Checked every second on the app side, without reloading the engine | **validated** |
| D34 | Launch at sign-in: `Kanto` value of `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` (no administrator), disabled by default. The registry is authoritative (the checkbox reads the key); path corrected at startup if the portable exe has been moved. Limitation: MSI uninstall does not remove the value | **validated** |
| D35 | Animations: settings (staggered appearance, remembered collapsible sections, "live" card with level and fading partial text, save feedback) and HUD (icon, label, label and partial text widths animated with a single curve: the capsule hugs its content, the orb and shortcut stay against the edges). All disabled if Windows reduces animations | **validated** |
| D36 | Personal dictionary: variants → replacement, whole words, ignoring case and accents, empty replacement = word removed; applied to final and partial text, before commands (§ 7.2) | **validated** |
| D37 | Custom voice commands: text block (pasted if it has several lines), Enter key or existing command; reduced tolerance compared with D21. No program launching (§ 7.2) | **validated** |
| D38 | Update notice: latest GitHub release, one minute after startup then every day, through the proxy (D27). Enabled by default, can be turned off. Reported in the settings, the menu and the icon tooltip; opens the version page, downloads and installs nothing | **validated** |
| D39 | Bilingual French / English. The language follows the Windows display language with a manual override ("Language" setting: Automatic / Français / English, applied on Save): French for any French locale, English otherwise. It covers the interface, tray menu, HUD, error messages, Whisper dictation language (Parakeet v3 still auto-detects) and built-in voice commands (§ 7.1); custom commands and dictionary are unaffected. Strings are written inline as `T(fr, en)` / `Tr!` pairs, without an i18n library; implemented in `core/src/i18n.rs` and `app/src/i18n.ts` | **validated** |

## 13. Open points
- Insertion to be checked by hand in Teams, Office, Windows Terminal and an administrator terminal.
- Unsigned binaries (SmartScreen warning).
- Redistribution rights for `sound/on.mp3` to be confirmed.

## 14. Accepted risks

- A custom command said naturally at the end of a sentence is triggered (« il faut qu'il envoie le message » ("he needs to send the message")): choose a distinctive phrase.
- Parakeet detects the language: a very short sentence or one full of anglicisms may come out in another language.
- The start of listening is ignored while the sound plays (~0.9 s).
- UIPI: no double Ctrl and no insertion in an administrator window.
