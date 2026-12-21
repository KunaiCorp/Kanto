# Spike technique Whisper_soft (21/12/2026)

Projet jetable : mesures pour fixer le modèle par défaut, le backend et la méthode d'insertion. Rien ici n'est du code de production.

## Contenu

| Élément | Rôle |
|---|---|
| `make-audio.ps1` | Génère 5 phrases françaises (voix SAPI Hortense, WAV 16 kHz mono) + `enchaine.wav` (5 phrases séparées de 1,2 s) + `reference.json` |
| `bench.py` | Lance `whisper-cli` par modèle, mesure chargement, latence par phrase (modèle chargé), RTF, WER (normalisé : casse, ponctuation, nombres) |
| `dl.sh` | Télécharge le binaire officiel CPU (b5907) et les modèles GGML + Silero VAD dans `bin/` et `models/` (ignorés par git) |
| `build-vulkan.cmd` | Build whisper.cpp v1.9.6 avec Vulkan **sans SDK Vulkan** (voir plus bas) |
| `input-test/` | Rust : SendInput Unicode, presse-papier + Ctrl+V avec restauration, niveau d'intégrité de la cible (UIPI), hook double Ctrl |
| `pipeline/` | Phase 2, Rust : pipeline complet en processus (audio → VAD Silero en flux → small + partiels base → filtre, commandes, mise en forme → insertion) |
| `make-cmd-audio.ps1` | Variantes de commandes vocales isolées (`audio/cmd/`) |
| `e2e-insert.py` | Bout en bout : pipeline `--insert-class` vers la fenêtre de test, relecture du texte reçu |
| `results/` | JSON et logs des mesures |

## Reproduire

```bash
bash dl.sh                                   # binaires + modèles (~3 Go)
powershell -File make-audio.ps1              # audio de test
EXTRA="-ac 384 -bs 1" python bench.py small  # un modèle, réglages retenus
cd input-test && cargo test && cargo run --release -- auto   # 7 tests unitaires + 12 tests d'insertion
cargo run --release -- manual   # 5 s pour mettre le focus dans une vraie app, puis frappe + collage
cargo run --release -- hook     # 30 s : affiche chaque double Ctrl détecté
```

`auto` ouvre une fenêtre de test quelques secondes et lui donne le focus ; il s'arrête sans rien frapper si la fenêtre n'a pas le focus.

## Résultats (i5-10400H 4c/8t, Intel UHD, 32 Go ; phrases de 4 à 6,4 s, voix de synthèse)

Latence = temps de transcription d'une phrase, modèle déjà chargé. RTF = latence / durée audio.

### CPU AVX2, 8 threads

| Modèle | Taille | Défaut (contexte 30 s, beam 5) | `-ac 768` | `-ac 512 -bs 1` | `-ac 384 -bs 1` | WER |
|---|---|---|---|---|---|---|
| tiny | 74 Mo | 0,92 s | 0,52 s | | | 7 à 15 % |
| base | 141 Mo | 1,64 s | 0,82 s | 0,56 s | **0,42 s** | 6 à 11 % |
| small | 465 Mo | 5,63 s | 2,60 s | 1,75 s | **1,30 s** | 5,9 % |
| small-q5_1 | 181 Mo | 6,86 s | 3,17 s | | | 5,9 % |
| medium-q5_0 | 514 Mo | 20,3 s | 9,1 s | 5,2 s | | 3,6 à 4,7 % |
| large-v3-turbo-q5_0 | 547 Mo | 28,0 s | 14,4 s | 8,6 s | | 3,6 % |
| large-v3-turbo-q8_0 | 833 Mo | 20,7 s | 10,3 s | 6,3 s | | 1,5 à 3,6 % |

- 4 threads : ~40 % plus lent que 8 (small 7,8 s contre 5,6 s) → utiliser tous les threads logiques.
- `-ac` (contexte audio réduit) divise le temps par 2 à 4 sans perte mesurée sur des phrases courtes : contexte à calculer selon la durée du segment (50 trames par seconde + marge).
- Les quantifiés q5 sont **plus lents** que f16 / q8 sur ce CPU (déquantification), seulement plus petits.
- Erreurs résiduelles de small : « fichier » au lieu de « fichiers », « administrateurs », « posts » au lieu de « postes » ; première lettre parfois en minuscule.

### Vulkan sur Intel UHD (iGPU)

| Modèle (`-ac 512 -bs 1`) | CPU | Vulkan |
|---|---|---|
| base | 0,56 s | 1,42 s |
| small | 1,75 s | 1,86 s |
| large-v3-turbo-q8_0 | 6,3 s | 8,9 s |

Aucun gain sur ce GPU intégré : le choix CPU / GPU doit se faire par un mini-bench au premier lancement, pas par simple présence d'un GPU.

### VAD (Silero v5.1.2 intégré à whisper.cpp)

| Fichier | Sans VAD | Avec VAD |
|---|---|---|
| `bruit.wav` (12 s de souffle + clics) | hallucination « [Musique] » | 0 segment, rien transcrit |
| `enchaine.wav` (5 phrases, pauses 1,2 s) | 5 phrases | 5 segments détectés aux bonnes bornes (±0,1 s) |

### Insertion (`input-test auto`, 12/12 OK)

| Test | Résultat |
|---|---|
| SendInput Unicode : accents, « », œ, ß, emoji 🎤 (paire de substitution), retour ligne | texte identique |
| Débit frappe simulée | ~580 caractères/s (1 060 car. en 1,8 s, build en parallèle) |
| Presse-papier + Ctrl+V | 1 060 caractères collés en 44 ms |
| Sauvegarde / restauration du presse-papier (7 formats) | contenu d'origine restauré ; texte inséré marqué hors historique Win+V et hors synchro cloud |
| Niveau d'intégrité de la cible | lu correctement (moyen / moyen → non bloqué) |
| Hook double Ctrl : rapide, lent, Ctrl+A puis Ctrl, Ctrl maintenu, Ctrl gauche + droit, frappes internes marquées | 6/6 conformes |

**Non testé ici (à faire à la main)** : vraies applications (VS Code, navigateur, Teams, Windows Terminal, Office) avec `manual`, double Ctrl tapé physiquement avec `hook`, fenêtre administrateur (lancer un terminal admin puis `manual`), voix réelle au micro (les mesures ci-dessus utilisent une voix de synthèse, très propre).

## Build Vulkan sans SDK (pas d'admin)

`build-vulkan.cmd` utilise : en-têtes `KhronosGroup/Vulkan-Headers` (git), `SPIRV-Headers` installé via CMake dans `.tools/vk/spirv` **et copié dans le dossier include des en-têtes Vulkan** (la cible CMake n'ajoute pas le chemin d'include), `vulkan-1.lib` du paquet conda-forge `libvulkan-loader`, `glslc.exe` des paquets conda-forge `shaderc` + `spirv-tools` (extraits avec `compression.zstd` de Python 3.14), CMake portable. Les releases officielles whisper.cpp ne fournissent pas de binaire Vulkan Windows x64.

## Phase 2 : pipeline en processus (`pipeline/`)

Lié dynamiquement à whisper.cpp **v1.9.6** compilé dans `.tools/build-vk` (CPU + Vulkan), bindings générés par bindgen (libclang installé par pip dans `.tools/libclang`). Pas whisper-rs : sa dernière version (0.16, mars 2026) embarque whisper.cpp 1.8.3, sans `whisper_vad_detect_speech_no_reset` (VAD en flux).

```bash
cd pipeline && cargo test --release          # 7 tests : commandes, filtre, répétitions, mise en forme
pipeline.exe --file ../audio/commandes.wav   # rejoue un fichier en temps réel, affiche partiels / finals / document
pipeline.exe --mic-check                     # ouvre le micro 2 s : périphérique, niveau, VAD (rien n'est enregistré)
pipeline.exe --mic --duration 60             # TA VOIX : affiche le texte, n'insère rien
pipeline.exe --mic --insert --duration 60    # TA VOIX : tape dans la fenêtre au premier plan (cliquer dans le Bloc-notes)
python ../e2e-insert.py ../audio/commandes.wav
```

Options : `--mic-buffer 200` (tampon WASAPI en ms), `--mic-check --duration 15 --partial load` (test micro sous charge de transcription),
`--model small|base|…`, `--partial base|none`, `--threads 8`, `--hangover 700` (ms de silence de fin), `--gpu`, `--out rapport.json`, `--insert-class <classe>` (n'insère que dans les fenêtres de cette classe : garde-fou des tests).

### Fonctionnement

- VAD : Silero via `whisper_vad_detect_speech_no_reset`, une probabilité par trame de 32 ms, état LSTM remis à zéro entre deux phrases. Entrée en parole à p ≥ 0,5, maintien à p ≥ 0,35, fin après 700 ms sous le seuil ; 320 ms de pré-roulement, 200 ms gardés après la dernière trame parlée, segments < 250 ms ignorés, coupure forcée à 28 s.
- Final : `small`, 8 threads, greedy, replis en température autorisés, `audio_ctx` = durée × 50 + 64 avec **plancher 384**, `max_tokens` = durée × 10 + 10.
- Partiel : `base`, 4 threads, thread en priorité basse, toutes les secondes sur le tampon en cours, interrompu (`abort_callback`) dès la fin de parole, jamais pendant une transcription finale ; coupé si > 0,5 × temps réel trois fois de suite.
- Texte : retrait des balises `[..]` `(..)`, réduction des répétitions, filtre des hallucinations connues, commandes (tolérance d'édition), majuscule initiale, espace entre phrases.

### Résultats (voix de synthèse, fichier rejoué en temps réel)

| Scénario | Résultat |
|---|---|
| `enchaine.wav` : 5 phrases, pauses 1,2 s | 5 segments, texte identique au bench ; **latence après fin de parole 1,82 s** en moyenne (700 ms de silence + 1,1 s d'inférence) |
| Même chose avec texte partiel | 23 partiels de 250 à 370 ms (≤ 0,07 × temps réel) ; latence finale 1,86 s (+40 ms) |
| `commandes.wav` : dictée + à la ligne, annule la phrase, nouveau paragraphe, fin de dictée, puis une phrase après l'arrêt | document exact ; la phrase prononcée après « fin de dictée » n'est pas transcrite ; commandes en 1,5 s |
| `e2e-insert.py` sur `commandes.wav` | texte reçu par la fenêtre **identique** au document (frappe, retours ligne, effacement de 31 caractères) |
| `bruit.wav` | 0 segment |
| VAD | 0,46 ms par trame de 32 ms (p99 0,9 ms) : coût négligeable |
| Micro (`--mic-check`) | « Réseau de microphones (Realtek(R) Audio) », 48 kHz stéréo F32 → 16 kHz mono OK ; un avertissement « buffer underrun or overrun » au démarrage du flux |

### Problèmes trouvés et corrigés

| Problème | Cause | Correction |
|---|---|---|
| Partiels de 1,3 s qui répètent la phrase en boucle (« Il faudra redémarrer. Il faudra redémarrer. … ») | greedy sans repli, aucune limite de jetons | `max_tokens` ≈ 10 par seconde d'audio |
| Segment final de 1,2 s : 8,6 s d'inférence, la phrase suivante attend 5,5 s | boucle de répétition + 5 replis en température | même plafond, appliqué aussi au final |
| Segments courts (commandes) transcrits en boucle (« annule la phrase annule la phrase … ») | `audio_ctx` trop petit (~150 trames) | plancher de 384 trames (+0,5 s sur les segments courts) + réduction des répétitions dans le texte |
| « erreur micro : A buffer underrun or overrun occurred » à chaque lancement `--mic` | le pilote Realtek marque le 1er paquet après le démarrage du flux comme discontinu ; mesuré sur 15 s, avec et sans 8 threads de transcription en parallèle : 1 fois par ouverture, aucun échantillon manquant | ignoré pendant la 1re seconde, compteur ensuite (1 ligne puis toutes les 50) ; tampon WASAPI porté à 200 ms (`--mic-buffer`) par marge |
| « Efface ça » → « Et façon », « Et face la phrase », « Il fait la phrase » ; « Arrête l'écoute » → « Arrête les coups / les coudes » | commandes courtes et ambiguës à l'oreille (y compris pour large-v3-turbo, prompt initial sans effet) | nouvelles commandes (voir D21 du whitepaper) + tolérance d'édition ≤ 15 % |

### Reste à valider avec ta voix

Toutes les mesures utilisent la voix de synthèse Hortense (diction parfaite, aucun bruit). À faire : `--mic` dans une vraie pièce (latence, erreurs, déclenchements sur bruit de clavier, commandes), `--mic --insert` dans tes applications.
