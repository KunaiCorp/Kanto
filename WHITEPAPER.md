# Kanto : whitepaper de développement

> Document vivant. Statut : **D1 à D38 validés ; version 1.1.0 (portable et MSI)** (25/12/2026).

## 1. Vision et périmètre

Application Windows qui fait tourner la **reconnaissance vocale en local** (Parakeet par défaut, Whisper au choix) (aucun envoi réseau) et s'affiche sous forme de **HUD** discret au-dessus des autres fenêtres. Un raccourci global déclenche la dictée ; le texte reconnu est **inséré dans la fenêtre qui a le focus**, quelle qu'elle soit (navigateur, VS Code, Teams, terminal, Office…).

### 1.1 Objectifs
- Speech-to-text 100 % local, utilisable dans n'importe quelle application.
- HUD qui ne vole jamais le focus de la fenêtre cible.
- Latence perçue faible (texte disponible < ~1 s après la fin de la parole sur les modèles adaptés au matériel).
- Français en priorité, multilingue possible.

### 1.2 Hors périmètre (à confirmer)
- Transcription de fichiers audio/vidéo longs.
- Traduction, résumé (v2 éventuelle).

## 2. Architecture

**Stack (D2)** : Tauri 2. Cœur Rust (audio, VAD, inférence, raccourcis, insertion, API Win32 via `windows`/`windows-sys`), UI du HUD en TypeScript dans WebView2 (présent nativement sur Windows 10/11). Binaire visé ~10 Mo hors modèles.

Composants (D7–D11 validés) :

| Composant | Rôle | Implémentation proposée | Phase |
|---|---|---|---|
| Capture audio | Micro → PCM 16 kHz mono | WASAPI (crate `cpal` ou appel natif), rééchantillonnage interne | MVP |
| VAD | Découpe début/fin de parole | Silero VAD intégré à whisper.cpp (modèle GGML ~1 Mo) | MVP |
| Inférence | Segment audio → texte | whisper.cpp (moteurs parakeet et whisper, D22, D30), threads dédiés, modèle chargé en mémoire | MVP |
| Insertion | Texte → fenêtre au premier plan | `SendInput` Unicode / presse-papier (D5) | MVP |
| Raccourcis | Activer / couper l'écoute | `RegisterHotKey` (bascule) ; hook clavier bas niveau si push-to-talk ajouté | MVP |
| HUD | État, niveau micro, texte partiel | Vue 3 + TS (D9), fenêtre Tauri transparente, toujours au-dessus, `WS_EX_NOACTIVATE` + `WS_EX_TOOLWINDOW` (ne vole pas le focus, absente de la barre des tâches) | MVP |
| Zone de notification | Menu, réglages, quitter | Tray icon Tauri | MVP |
| Gestion des modèles | Téléchargement, vérification, choix | Téléchargement HTTPS (Hugging Face `ggml-*`), SHA-256 vérifié, `%LOCALAPPDATA%\Kanto\models` | MVP |
| Réglages | Langue, modèle, raccourci, seuils VAD | Fenêtre de réglages Tauri, JSON dans `%APPDATA%\Kanto` | MVP |

État (1.1.0) : tous les composants ci-dessus sont en place, ainsi que le mini-bench (D18), la capsule déplaçable (D16), le proxy (D27), l'installeur (D29), le son de début d'écoute (D31), l'arrêt automatique (D33), le lancement à l'ouverture de session (D34) les animations de l'interface (D35), le dictionnaire (D36), les commandes personnalisées (D37) et l'avis de mise à jour (D38).

Vérifications : `cargo test --release -p kanto -p kanto-core` (28 tests, plus un test réseau ignoré par défaut) ; `tools/e2e-app.py` (WAV à la place du micro : texte reçu par la fenêtre cible identique au document attendu, commandes comprises, focus conservé) ; `tools/e2e-settings.mjs` (premier lancement, téléchargement, enregistrement, moteur prêt).

Flux (mode mains libres, D4 + D7) : raccourci → écoute active → VAD Silero détecte une phrase (texte partiel affiché dans le HUD pendant la parole) → fin de parole (silence ~700 ms, réglable) → inférence → filtre anti-hallucination → dictionnaire (§ 7.2) → commandes vocales (§ 7.1, § 7.2) → insertion dans la fenêtre au premier plan → retour à l'écoute.


## 3. Moteur de reconnaissance

### 3.0 Moteur actuel (D30)

**Parakeet TDT 0.6B v3** (q8_0, 669 Mo), exécuté par le moteur parakeet de whisper.cpp 1.9.6, sert au texte final et au texte partiel : les poids sont chargés une fois, chaque usage a son état de calcul. Sur le poste de dev (CPU), 0,3 à 0,6 s par phrase dictée ; l'iGPU y est 2 à 3 fois plus lent que le CPU. La langue est détectée par le modèle et ne peut pas être imposée. Les modèles Whisper (Base, Small, Large v3 Turbo) restent au choix, en français, avec le texte partiel produit par Base.

La suite de la section retrace les mesures et les décisions prises avec Whisper.

**D3** (liaison précisée par D22) : whisper.cpp, modèles GGML quantifiés. Backends détectés au démarrage : CUDA (NVIDIA) > Vulkan (iGPU / GPU AMD / Intel) > CPU AVX2. Le choix du modèle par défaut se fera sur mesure (spike) et non sur estimation.

Risque connu : Whisper « hallucine » sur du silence ou du bruit (« Sous-titres réalisés par… », « Merci d'avoir regardé »). Parade : ne transcrire que les segments validés par le VAD + liste de phrases parasites filtrées + seuil `no_speech_prob`.

### 3.1 Matériel de référence (poste de dev)
| Élément | Valeur |
|---|---|
| CPU | Intel Core i5-10400H (4 cœurs / 8 threads, AVX2) |
| GPU | Intel UHD Graphics (iGPU), pas de GPU NVIDIA |
| RAM | 32 Go |

### 3.2 Mesures du spike (détail et reproduction : `spike/README.md`, dans l'historique Git, tag `v0.3.0`)

Phrases de 4 à 6,4 s (voix de synthèse française), modèle déjà chargé, CPU 8 threads :

| Modèle | Latence par phrase (`-ac 384`, greedy) | WER | Verdict sur ce poste |
|---|---|---|---|
| base (141 Mo) | 0,42 s | 6 à 11 % | rapide, erreurs visibles |
| **small (465 Mo)** | **1,30 s** | 5,9 % | **meilleur compromis** |
| medium-q5_0 | 5,2 s (`-ac 512`) | 3,6 à 4,7 % | trop lent |
| large-v3-turbo-q8_0 | 6,3 s (`-ac 512`) | 1,5 à 3,6 % | trop lent ici, cible des PC avec GPU dédié |

Constats :
- Le contexte audio réduit (`audio_ctx` calculé sur la durée du segment) et le décodage greedy divisent la latence par 4 (small : 5,6 s → 1,3 s) sans perte mesurée.
- Vulkan sur l'iGPU Intel UHD est **plus lent** que le CPU (small 1,86 s contre 1,75 s ; turbo 8,9 s contre 6,3 s) : la présence d'un GPU ne suffit pas pour le choisir.
- Les modèles q5 sont plus lents que f16 / q8 sur ce CPU (déquantification) ; seul leur poids est plus faible.
- Silero VAD supprime l'hallucination « [Musique] » produite sur 12 s de bruit, et découpe correctement 5 phrases séparées de 1,2 s.
- Latence perçue estimée sur ce poste : fin de parole + 0,7 s (silence VAD) + 1,3 s (small) ≈ **2 s** avant insertion. À confirmer avec la voix réelle au micro.

### 3.3 Pipeline en processus (spike phase 2, détail : `spike/README.md`, dans l'historique Git)

Mesuré de bout en bout sur fichier rejoué en temps réel (voix de synthèse) : **1,8 s entre la fin de parole et le texte inséré** (700 ms de silence + 1,1 s d'inférence small) ; partiels base à 250–370 ms (+40 ms sur le final) ; VAD 0,46 ms par trame de 32 ms ; insertion de bout en bout identique au texte produit, commandes comprises.

**D22 (validé, précise D3)** : liaison directe à whisper.cpp (DLL, bindings bindgen sur `whisper.h`) au lieu de whisper-rs : whisper-rs 0.16 embarque whisper.cpp 1.8.3, sans VAD en flux (`whisper_vad_detect_speech_no_reset`) ni les corrections récentes. Le build whisper.cpp (CPU + Vulkan) devient une étape du build de l'app.

**D23 (validé)** : garde-fous d'inférence : `audio_ctx` plancher 384 trames, `max_tokens` = 10 par seconde d'audio + 10, réduction des répétitions dans le texte. Sans eux : partiels de 1,3 s en boucle, un final de 8,6 s sur un segment de 1,2 s, commandes répétées.

**D17 (validé, remplacé par D30 pour le modèle par défaut)** : modèle par défaut `small` (f16), CPU, tous les threads logiques, décodage greedy, `audio_ctx` = durée du segment × 50 + 64 trames ; `base` proposé comme mode « rapide » ; `large-v3-turbo-q8_0` pour les machines équipées d'un GPU dédié.

**D18 (validé, précise D3)** : le backend est choisi par un mini-bench (une phrase de référence, ~5 s) au premier lancement et à chaque changement de GPU détecté : CPU et chaque GPU disponible, le plus rapide gagne. L'ordre CUDA > Vulkan > CPU ne sert qu'à départager les égalités.

**D19 (validé, précise D14)** : sur ce poste, relancer `small` chaque seconde pour le texte partiel est impossible (1,3 s par passe). Proposition : texte partiel produit par `base` (0,42 s) en priorité basse, jamais devant la transcription finale ; désactivé automatiquement si le bench du premier lancement donne `base` > 0,5 × temps réel.

## 4. Capture audio

Micro par défaut de Windows ou micro choisi, lu par WASAPI (`cpal`). Le signal est ramené en mono 16 kHz (passe-bas puis interpolation linéaire) et découpé en blocs de 512 échantillons (32 ms) pour le VAD. Le flux n'est ouvert que pendant l'écoute. Segmentation : 320 ms conservées avant le début de parole, fin après la pause réglée (700 ms), segment coupé à 28 s, moins de 250 ms de voix ignoré. Quand le son de début est actif, son intervalle est ignoré (D31).

## 5. HUD (interface)

Charte : Windows 11 natif (Fluent) : Segoe UI Variable, surfaces Mica/flyout, rayon 8 px, couleur d'accent Windows, thème clair/sombre suivi du système. Le HUD ne prend jamais le focus (§ 2).

États à représenter : repos (écoute coupée), écoute, parole détectée (niveau micro + texte partiel), transcription, inséré, fenêtre administrateur (Ctrl+V), erreur (micro absent).

Maquette cliquable (`mockups/hud-v1.html`, dans l'historique Git) (démo scriptée, aucune transcription réelle). Trois directions :

| Direction | Principe | Au repos |
|---|---|---|
| A · Capsule | Pilule centrée au-dessus de la barre des tâches : état, niveau, texte partiel sur une ligne | Pastille micro |
| B · Au curseur | Bulle sous le caret de la fenêtre cible (UI Automation, repli souris) | Rien (icône zone de notification) |
| C · Bord + panneau | Liseré en haut de l'écran + panneau en coin avec historique des phrases insérées | Panneau réduit |

Point technique : whisper.cpp ne diffuse pas de résultat partiel en continu. Le texte partiel s'obtient en relançant l'inférence sur le tampon en cours toutes les ~1 s ; coût CPU à mesurer pendant le spike.

Choix validés :

- **D12** Direction A (capsule). B et C restent dans la maquette, marquées « écartée ».
- **D13** Au repos : rien à l'écran, l'icône de la zone de notification porte l'état (couleur + glyphe).
- **D14** Texte partiel activé par défaut, coupé automatiquement si l'inférence prend du retard (file d'attente > 1 segment ou relance partielle > ~70 % du temps réel), réglable.
- **D16** Capsule sur l'écran de la fenêtre active, déplaçable à la souris, position mémorisée par écran (identifiant du moniteur + résolution).
- **D35** Transitions entre états (voir le journal).

## 6. Insertion du texte dans la fenêtre cible

**D5** : hybride. Par défaut frappe Unicode simulée (`SendInput` + `KEYEVENTF_UNICODE`, n'écrit pas dans le presse-papier). Au-delà d'un seuil de longueur, ou pour les applications listées comme récalcitrantes, presse-papier + Ctrl+V, puis restauration du contenu précédent du presse-papier.

Mesures du spike (12/12 tests automatiques OK) : frappe Unicode fidèle (accents, « », œ, emoji en paire de substitution, retours ligne), ~580 caractères/s ; collage de 1 060 caractères en 44 ms ; sauvegarde puis restauration du presse-papier (7 formats) ; le texte collé porte les formats `ExcludeClipboardContentFromMonitorProcessing`, `CanIncludeInClipboardHistory = 0` et `CanUploadToCloudClipboard = 0` (absent de l'historique Win+V et de la synchro cloud). Nos frappes simulées portent un marqueur `dwExtraInfo` que le hook du double Ctrl ignore.

**D20 (validé, précise D5)** : frappe simulée jusqu'à 200 caractères (~0,35 s), presse-papier au-delà ; restauration du presse-papier 300 ms après le Ctrl+V ; post-traitement avant insertion : majuscule en début de phrase, espace entre deux phrases insérées successivement.

Limite Windows (UIPI) : un processus non élevé ne peut pas injecter dans une fenêtre lancée en administrateur. Traitement (**D10**) : détection de la fenêtre cible élevée avant insertion (niveau d'intégrité du processus de la fenêtre au premier plan), texte placé dans le presse-papier et message dans le HUD « Fenêtre administrateur : Ctrl+V pour coller ». Option « lancer en administrateur » et `uiAccess` : hors MVP.

## 7. Raccourcis et modes de dictée

**D4** : mains libres dès le MVP. Un raccourci global active / coupe l'écoute ; le VAD découpe la parole en phrases.

**D15** Raccourci par défaut : **double appui sur Ctrl** (modifiable). Détection par hook clavier bas niveau (`WH_KEYBOARD_LL`) : deux appuis + relâchements de Ctrl en moins de 400 ms, sans autre touche entre les deux, Ctrl non maintenu (> 300 ms = ignoré). Les combinaisons classiques (`RegisterHotKey`) restent possibles dans les réglages.

Limites connues :
- Conflit possible avec les apps qui utilisent déjà le double Ctrl (ex. JetBrains « Run Anything ») : le réglage permet d'en changer.
- UIPI : quand une fenêtre administrateur a le focus, le hook ne reçoit pas les frappes ; l'écoute se coupe alors par la commande vocale « arrête l'écoute » ou l'icône de la zone de notification. Push-to-talk et bascule simple : v1 (même pipeline, sans VAD).

### 7.1 Commandes vocales (D11, MVP ; liste révisée par D21)

**D21 (validé)** : le spike montre que « efface ça » (→ « et façon », « et face la phrase », « il fait la phrase ») et « arrête l'écoute » (→ « arrête les coups / les coudes ») sont mal reconnus, même par large-v3-turbo et avec un prompt initial. Liste proposée : « à la ligne » / « retour à la ligne », « nouveau paragraphe », **« annule la phrase »** (alias « supprime la phrase », « efface la phrase »), **« fin de dictée »** (alias « arrête la dictée »). Reconnaissance sur forme repliée (sans accents ni ponctuation) avec distance d'édition ≤ 15 % de la commande (max 2) : accepte « A la ligne, », « nouveau paragrafe », « Nouveaux paragraphes », « fin de dicter », « Suprime la phrase », rejette « relire la phrase », « à la plage ». Validé de bout en bout sur `commandes.wav`.

Liste initiale (remplacée par D21) :

Jeu fixe, en français, reconnu après transcription (texte normalisé : minuscules, sans ponctuation ni accents parasites).

| Commande dite | Action | Règle de détection |
|---|---|---|
| « à la ligne » | Entrée (`Shift+Entrée` en option pour les messageries) | Segment entier ou fin de segment |
| « nouveau paragraphe » | Deux retours à la ligne | Segment entier ou fin de segment |
| « efface ça » | Supprime la dernière insertion (N retours arrière) | Segment entier, seulement si la fenêtre au premier plan n'a pas changé depuis l'insertion |
| « arrête l'écoute » | Coupe l'écoute | Segment entier |

Une commande au milieu d'une phrase reste du texte (évite les déclenchements involontaires).

### 7.2 Vocabulaire personnel (D36, D37)

- **Dictionnaire** : liste de variantes entendues → remplacement. Mots entiers, comparaison sans casse ni accents, expression la plus longue d'abord, une seule passe. Un remplacement vide retire le mot et recolle la ponctuation. Appliqué aussi au texte partiel, et avant les commandes.
- **Commandes personnalisées** : phrase → bloc de texte, touche Entrée, ou une commande de Kanto. Mêmes règles de position que § 7.1, mais une commande d'un seul mot doit former tout le segment. Tolérance d'une seule faute à partir de 14 lettres, aucune en dessous : avec 15 %, « la signature » déclenchait « ma signature ». À distance égale, la commande la plus longue l'emporte, puis la personnalisée.
- Un bloc de plusieurs lignes est toujours collé (jamais tapé), sinon Entrée enverrait le message dans une messagerie. La touche Entrée ignore l'option Maj+Entrée.
- Les règles sont lues à chaque phrase : aucun rechargement du moteur.

## 8. Configuration et stockage

| Élément | Emplacement | Détail |
|---|---|---|
| Réglages | `%APPDATA%\Kanto\config.json` | JSON (camelCase), écriture atomique (fichier temporaire + renommage), valeurs manquantes = défauts, validation au chargement (modèle inconnu → Parakeet v3, pause bornée 300–2000 ms, arrêt automatique borné à 600 s) |
| Modèles | `%LOCALAPPDATA%\Kanto\models` (modifiable) | `ggml-<clé>.bin` ; téléchargés depuis Hugging Face dans `<fichier>.part`, taille et SHA-256 vérifiées contre le catalogue embarqué, puis renommés ; « installé » = taille exacte |

Réglages exposés (fenêtre « Réglages… » de la zone de notification) : modèle principal (Parakeet v3 recommandé, Base, Small, Large v3 Turbo), texte en cours de dictée, micro (liste WASAPI ou défaut de Windows), raccourci (double Ctrl ou Ctrl+Alt+Espace via `RegisterHotKey`, refus si déjà pris), pause de fin de phrase, « à la ligne » en Maj+Entrée (D11), accélération (D18), volume du son (D31), arrêt automatique de l'écoute (D33), lancement à l'ouverture de session (D34), dictionnaire et commandes personnalisées (D36, D37), avis de mise à jour (D38), proxy (D27), dossier des modèles (lecture seule dans l'UI pour l'instant).

Comportements :
- Premier lancement ou modèles requis absents : moteur en état « à configurer », fenêtre de réglages ouverte avec un bandeau « Modèles à télécharger » (670 Mo pour la configuration par défaut). Le double Ctrl ouvre les réglages tant que le moteur n'est pas prêt.
- Enregistrer recharge le moteur seulement si un paramètre du moteur change (modèle, texte en cours, micro, pause, Maj+Entrée, dossier) ; le raccourci change à chaud. L'ancien moteur est libéré avant le chargement du nouveau.
- Un modèle utilisé par les réglages enregistrés ne peut pas être supprimé.
- Zone de notification : clic = activer / couper l'écoute (après le délai de double-clic de Windows), double-clic = ouvrir les réglages.

## 9. Sécurité et confidentialité

- L'audio et le texte restent sur le poste. Le réseau ne sert qu'au téléchargement des modèles, au test de connexion et à la recherche de version (D38, une demande par jour à GitHub, désactivable) : GitHub voit l'adresse IP et la version de Kanto, rien d'autre.
- Modèles téléchargés en HTTPS (certificats du magasin Windows), taille et SHA-256 vérifiés.
- Mot de passe du proxy chiffré par DPAPI ; l'interface ne le relit jamais.
- Le texte collé par le presse-papier est exclu de l'historique Win+V et de la synchronisation, et le contenu précédent est restauré.
- `%LOCALAPPDATA%\Kanto\journal.log` contient le texte dicté (local, remis à zéro au-delà de 1 Mo) ; le contenu des blocs personnalisés n'y est pas ajouté.
- L'application tourne sans élévation ; elle n'injecte rien dans une fenêtre administrateur (D10).
- Signalement d'une faille : [`SECURITY.md`](SECURITY.md).

## 10. Packaging, installation, mises à jour

`tools/setup.ps1` compile whisper.cpp, `tools/make-dist.ps1` produit le zip portable (D24) et le MSI par utilisateur (D29), avec les licences : `LICENSE`, `THIRD-PARTY-NOTICES.md` et `THIRD-PARTY-LICENSES.txt` (généré par `tools/make-licenses.mjs`). GitHub Actions refait ce build à chaque *push* ; un tag `v<version>` crée un brouillon de release avec les SHA-256. Les binaires ne sont pas signés. Pas de mise à jour automatique : une nouvelle version est signalée (D38), à installer par-dessus.

## 11. Roadmap

| Phase | Contenu |
|---|---|
| Spike, MVP | **faits** (code du spike dans l'historique Git) |
| 0.3.x | **publiée** : Parakeet v3, portable et MSI, réglages, commandes vocales fixes |
| 1.0 | Arrêt automatique, lancement à l'ouverture de session, double-clic sur l'icône, animations des réglages et du HUD |
| 1.1 | Dictionnaire personnel, commandes et blocs de texte personnalisés, avis de mise à jour |
| 1.x | Push-to-talk et bascule, accélération GPU affinée |
| v2 | Option de lancement élevé ou `uiAccess` (exe signé, Program Files) |

## 12. Journal des décisions

| ID | Décision | Statut |
|---|---|---|
| D1 | Application locale Windows, Whisper exécuté sur le poste, HUD + insertion dans la fenêtre active | **validé** |
| D2 | Stack Tauri 2 : cœur Rust + UI HUD TypeScript (WebView2) | **validé** |
| D3 | Moteur whisper.cpp (whisper-rs), backends auto CUDA > Vulkan > CPU AVX2, modèles GGML quantifiés | **validé** |
| D4 | Dictée mains libres (VAD) dès le MVP ; push-to-talk et bascule en v1 | **validé** |
| D5 | Insertion hybride : SendInput Unicode par défaut, presse-papier + Ctrl+V (restauré) pour textes longs / apps listées | **validé** |
| D6 | Usage perso d'abord (poste i5 + iGPU Intel), conçu pour être distribuable plus tard | **validé** |
| D7 | Mains libres : insertion phrase par phrase à chaque pause (~700 ms, réglable), texte partiel dans le HUD | **validé** |
| D8 | VAD Silero intégré à whisper.cpp | **validé** |
| D9 | UI Vue 3 + TypeScript | **validé** |
| D10 | Fenêtre cible élevée : détection, texte au presse-papier + avertissement HUD ; élévation / uiAccess hors MVP | **validé** |
| D11 | Commandes vocales fixes au MVP (à la ligne, nouveau paragraphe, efface ça, arrête l'écoute), reconnues en segment entier ou fin de segment ; « efface ça » seulement si la fenêtre n'a pas changé ; option Maj+Entrée | **validé** |
| D12 | HUD direction A : capsule au-dessus de la barre des tâches | **validé** |
| D13 | Au repos : rien à l'écran, état porté par l'icône de la zone de notification | **validé** |
| D14 | Texte partiel par défaut, coupure auto si l'inférence prend du retard (seuils à confirmer au spike) | **validé** |
| D15 | Raccourci par défaut : double Ctrl (hook bas niveau, < 400 ms), modifiable ; inopérant sur fenêtre admin (UIPI) | **validé** |
| D16 | Capsule sur l'écran de la fenêtre active, déplaçable, position mémorisée par écran | **validé** |
| D17 | Modèle par défaut small f16, CPU, greedy, audio_ctx dynamique (1,3 s par phrase de 6 s sur le poste de dev) ; base = mode rapide ; turbo q8 si GPU dédié | **validé** |
| D18 | Backend choisi par mini-bench au premier lancement et au changement de GPU (Vulkan iGPU Intel plus lent que le CPU) | **validé** |
| D19 | Texte partiel produit par base en priorité basse, coupé si base > 0,5 × temps réel | **validé** |
| D20 | Frappe simulée ≤ 200 caractères, presse-papier au-delà, restauration à 300 ms, majuscule initiale + espace entre phrases | **validé** |
| D21 | Commandes révisées : à la ligne, nouveau paragraphe, annule la phrase, fin de dictée ; tolérance d'édition ≤ 15 % | **validé** |
| D22 | Liaison directe à whisper.cpp 1.9.6 (bindgen) au lieu de whisper-rs (1.8.3, pas de VAD en flux) | **validé** |
| D23 | Garde-fous d'inférence : audio_ctx ≥ 384, max_tokens 10/s + 10, réduction des répétitions | **validé** |
| D24 | Version portable : dossier autonome (`tools/make-dist.ps1` → `dist/Kanto` + zip), backends ggml chargés à la demande (`GGML_BACKEND_DL`, variantes CPU SSE4.2 → AVX-512, Vulkan facultatif), runtimes VC++/OpenMP embarqués ; réglages et modèles restent dans AppData | **validé** |
| D25 | Bloc-notes Windows 11 : collage d'office (la frappe VK_PACKET y arrive en points) ; liste `PASTE_CLASSES` | **validé** |
| D26 | Nom du produit : **Kanto** (« chanter » en espéranto), ex-Whisper_soft. Renommés : exe `kanto.exe`, crates `kanto-core` / `kanto_core`, variables `KANTO_*`, identifiant `fr.chomaz.kanto`, dossiers `%APPDATA%\Kanto` et `%LOCALAPPDATA%\Kanto` (déplacés depuis `Whisper_soft` au premier lancement). Dossier du dépôt : `C:\dev\Kanto` (renommé le 22/12/2026, ex-`C:\dev\Whisper_soft`). Conservés : mentions de l'ancien nom dans le spike et la maquette v1. Les scripts de test calculent la racine du dépôt depuis leur emplacement | **validé** |
| D27 | Proxy des téléchargements (entreprise) : WinHTTP au lieu de ureq. Modes « Paramètres de Windows » (défaut : adresse fixe, script PAC, WPAD), « manuel » (http://hôte:port) ou « aucun ». Authentification au proxy par la session Windows (Kerberos / NTLM) ou identifiant + mot de passe (Basic, NTLM, Negotiate), mot de passe chiffré DPAPI dans config.json. Certificats vérifiés par le magasin Windows (proxys d'inspection TLS acceptés). Bouton « Tester la connexion » ; le téléchargement utilise les réglages affichés, pour pouvoir télécharger avant le premier enregistrement. SOCKS non pris en charge | **validé** |
| D28 | Logo : K massif traversé par une onde (la voix), blanc sur tuile corail `#d9480f`. Source unique : `tools/make-icons.py` (SVG dans `app/assets`, `icon.ico` 16 à 256 px avec une variante simplifiée jusqu'à 32 px, masque de la zone de notification). Près de l'horloge : logo en une couleur, gris au repos, gris atténué au chargement, bleu à l'écoute, rouge en erreur. L'interface garde le bleu de Windows | **validé** |
| D29 | Installateur MSI par utilisateur : `%LOCALAPPDATA%\Programs\Kanto`, sans droits administrateur. Modèle WiX de Tauri adapté dans `app/src-tauri/wix/main.wxs` (celui d'origine impose Program Files). Une ancienne installation machine n'est pas retirée automatiquement : la désinstaller d'abord | **validé** |
| D30 | Parakeet TDT 0.6B v3 (q8_0, moteur parakeet de whisper.cpp) : modèle par défaut, texte final et texte partiel (mêmes poids, deux états de calcul). Constaté à la voix réelle bien meilleur que Whisper. Les modèles Whisper restent proposés (partiel par base). Remplace D17 pour le modèle par défaut et précise D19. Limite : langue détectée, non réglable | **validé** |
| D31 | Son au début de l'écoute (`sound/on.mp3`, volume réglable, 0 = muet). Le micro l'entend et Parakeet le transcrivait « Yeah » : les premières ~0,9 s (partie audible + 250 ms) sont ignorées. Pas de son de fin | **validé** |
| D32 | Licence **AGPL-3.0-only** à partir de la 0.4.0 (auparavant PolyForm Noncommercial 1.0.0). Les contributions gardent le droit de relicence accordé à l'auteur | **validé** |
| D33 | Arrêt automatique de l'écoute après N secondes sans activité du moteur (aucun changement d'état : ni parole, ni transcription), réglable de 5 s à 10 min, 0 = jamais (défaut). Vérifié chaque seconde côté app, sans recharger le moteur | **validé** |
| D34 | Lancement à l'ouverture de session : valeur `Kanto` de `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` (sans administrateur), désactivé par défaut. Le registre fait foi (la case lit la clé) ; chemin corrigé au démarrage si l'exe portable a été déplacé. Limite : la désinstallation MSI ne retire pas la valeur | **validé** |
| D35 | Animations : réglages (apparition échelonnée, sections repliables mémorisées, carte « en direct » avec niveau et texte partiel en fondu, retour d'enregistrement) et HUD (icône, libellé, largeurs du libellé et du texte partiel animés avec une seule courbe : la capsule épouse son contenu, l'orbe et le raccourci restent collés aux bords). Toutes coupées si Windows réduit les animations | **validé** |
| D36 | Dictionnaire personnel : variantes → remplacement, mots entiers, sans casse ni accents, remplacement vide = mot retiré ; appliqué au texte final et partiel, avant les commandes (§ 7.2) | **validé** |
| D37 | Commandes vocales personnalisées : bloc de texte (collé s'il a plusieurs lignes), touche Entrée ou commande existante ; tolérance réduite par rapport à D21. Pas de lancement de programme (§ 7.2) | **validé** |
| D38 | Avis de mise à jour : dernière release GitHub, une minute après le démarrage puis chaque jour, à travers le proxy (D27). Actif par défaut, désactivable. Signalé dans les réglages, le menu et l'infobulle de l'icône ; ouvre la page de la version, ne télécharge et n'installe rien | **validé** |

## 13. Points ouverts
- Insertion à vérifier à la main dans Teams, Office, Windows Terminal et un terminal administrateur.
- Binaires non signés (avertissement SmartScreen).
- Droits de redistribution de `sound/on.mp3` à confirmer.

## 14. Risques acceptés

- Une commande personnalisée dite naturellement en fin de phrase se déclenche (« il faut qu'il envoie le message ») : choisir une phrase distinctive.
- Parakeet détecte la langue : une phrase très courte ou pleine d'anglicismes peut sortir dans une autre langue.
- Le début de l'écoute est ignoré tant que le son joue (~0,9 s).
- UIPI : pas de double Ctrl ni d'insertion dans une fenêtre administrateur.
