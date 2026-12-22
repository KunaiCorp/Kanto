# Kanto : whitepaper de développement

> Document vivant. Statut : **D1 à D31 validés ; MVP fonctionnel, version portable (`core/` + `app/`)** (21/12/2026).

## 1. Vision et périmètre

Application Windows qui fait tourner **Whisper en local** (aucun envoi réseau) et s'affiche sous forme de **HUD** discret au-dessus des autres fenêtres. Un raccourci global déclenche la dictée ; le texte reconnu est **inséré dans la fenêtre qui a le focus**, quelle qu'elle soit (navigateur, VS Code, Teams, terminal, Office…).

### 1.1 Objectifs
- Speech-to-text 100 % local, utilisable dans n'importe quelle application.
- HUD qui ne vole jamais le focus de la fenêtre cible.
- Latence perçue faible (texte disponible < ~1 s après la fin de la parole sur les modèles adaptés au matériel).
- Français en priorité, multilingue possible.

### 1.2 Hors périmètre (à confirmer)
- Transcription de fichiers audio/vidéo longs.
- Traduction, résumé, commandes vocales (v2 éventuelle).

## 2. Architecture

**Stack (D2)** : Tauri 2. Cœur Rust (audio, VAD, inférence, raccourcis, insertion, API Win32 via `windows`/`windows-sys`), UI du HUD en TypeScript dans WebView2 (présent nativement sur Windows 10/11). Binaire visé ~10 Mo hors modèles.

Composants (D7–D11 validés) :

| Composant | Rôle | Implémentation proposée | Phase |
|---|---|---|---|
| Capture audio | Micro → PCM 16 kHz mono | WASAPI (crate `cpal` ou appel natif), rééchantillonnage interne | MVP |
| VAD | Découpe début/fin de parole | Silero VAD intégré à whisper.cpp (modèle GGML ~1 Mo) | MVP |
| Inférence | Segment audio → texte | whisper.cpp via `whisper-rs`, thread dédié, modèle chargé en mémoire | MVP |
| Insertion | Texte → fenêtre au premier plan | `SendInput` Unicode / presse-papier (D5) | MVP |
| Raccourcis | Activer / couper l'écoute | `RegisterHotKey` (bascule) ; hook clavier bas niveau si push-to-talk ajouté | MVP |
| HUD | État, niveau micro, texte partiel | Vue 3 + TS (D9), fenêtre Tauri transparente, toujours au-dessus, `WS_EX_NOACTIVATE` + `WS_EX_TOOLWINDOW` (ne vole pas le focus, absente de la barre des tâches) | MVP |
| Zone de notification | Menu, réglages, quitter | Tray icon Tauri | MVP |
| Gestion des modèles | Téléchargement, vérification, choix | Téléchargement HTTPS (Hugging Face `ggml-*`), SHA-256 vérifié, `%LOCALAPPDATA%\Kanto\models` | MVP |
| Réglages | Langue, modèle, raccourci, seuils VAD | Fenêtre de réglages Tauri, JSON dans `%APPDATA%\Kanto` | MVP |

État d'implémentation (squelette MVP, voir [`README.md`](README.md)) :

| Composant | État |
|---|---|
| `core/` (`kanto_core`) : audio, VAD en flux, whisper.cpp, partiels, commandes D21, insertion D20/D10, double Ctrl D15 | fait, 14 tests unitaires |
| HUD capsule (D12) : 7 états, niveau, texte partiel, non activant, traversé par la souris, écran de la fenêtre active | fait (position fixe ; déplacement et mémoire par écran D16 : à faire) |
| Zone de notification (D13) : icône d'état dessinée à la volée, clic = activer / couper, menu | fait |
| Réglages + téléchargement des modèles (§ 8) | fait ; testé dans l'app réelle pilotée par CDP (premier lancement → Base → téléchargement → Enregistrer → moteur prêt) |
| Mini-bench CPU/GPU (D18), capsule déplaçable (D16), installeur | à faire |

Test de bout en bout de l'exécutable (`tools/e2e-app.py`, WAV à la place du micro) : texte reçu par la fenêtre cible identique au document attendu (commandes comprises), la cible garde le focus pendant toute la dictée, HUD rendu correctement (captures vérifiées).

Flux (mode mains libres, D4 + D7) : raccourci → écoute active → VAD Silero détecte une phrase (texte partiel affiché dans le HUD pendant la parole) → fin de parole (silence ~700 ms, réglable) → inférence → filtre anti-hallucination → commandes vocales (§ 7.1) → insertion dans la fenêtre au premier plan → retour à l'écoute.


## 3. Moteur de reconnaissance (Whisper)

**D3** : whisper.cpp (via `whisper-rs`), modèles GGML quantifiés. Backends détectés au démarrage : CUDA (NVIDIA) > Vulkan (iGPU / GPU AMD / Intel) > CPU AVX2. Le choix du modèle par défaut se fera sur mesure (spike) et non sur estimation.

Risque connu : Whisper « hallucine » sur du silence ou du bruit (« Sous-titres réalisés par… », « Merci d'avoir regardé »). Parade : ne transcrire que les segments validés par le VAD + liste de phrases parasites filtrées + seuil `no_speech_prob`.

### 3.1 Matériel de référence (poste de dev)
| Élément | Valeur |
|---|---|
| CPU | Intel Core i5-10400H (4 cœurs / 8 threads, AVX2) |
| GPU | Intel UHD Graphics (iGPU), pas de GPU NVIDIA |
| RAM | 32 Go |

### 3.2 Mesures du spike (détail et reproduction : [`spike/README.md`](spike/README.md))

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

### 3.3 Pipeline en processus (spike phase 2, détail : [`spike/README.md`](spike/README.md#phase-2--pipeline-en-processus-pipeline))

Mesuré de bout en bout sur fichier rejoué en temps réel (voix de synthèse) : **1,8 s entre la fin de parole et le texte inséré** (700 ms de silence + 1,1 s d'inférence small) ; partiels base à 250–370 ms (+40 ms sur le final) ; VAD 0,46 ms par trame de 32 ms ; insertion de bout en bout identique au texte produit, commandes comprises.

**D22 (validé, précise D3)** : liaison directe à whisper.cpp (DLL, bindings bindgen sur `whisper.h`) au lieu de whisper-rs : whisper-rs 0.16 embarque whisper.cpp 1.8.3, sans VAD en flux (`whisper_vad_detect_speech_no_reset`) ni les corrections récentes. Le build whisper.cpp (CPU + Vulkan) devient une étape du build de l'app.

**D23 (validé)** : garde-fous d'inférence : `audio_ctx` plancher 384 trames, `max_tokens` = 10 par seconde d'audio + 10, réduction des répétitions dans le texte. Sans eux : partiels de 1,3 s en boucle, un final de 8,6 s sur un segment de 1,2 s, commandes répétées.

**D17 (validé)** : modèle par défaut `small` (f16), CPU, tous les threads logiques, décodage greedy, `audio_ctx` = durée du segment × 50 + 64 trames ; `base` proposé comme mode « rapide » ; `large-v3-turbo-q8_0` pour les machines équipées d'un GPU dédié.

**D18 (validé, précise D3)** : le backend est choisi par un mini-bench (une phrase de référence, ~5 s) au premier lancement et à chaque changement de GPU détecté : CPU et chaque GPU disponible, le plus rapide gagne. L'ordre CUDA > Vulkan > CPU ne sert qu'à départager les égalités.

**D19 (validé, précise D14)** : sur ce poste, relancer `small` chaque seconde pour le texte partiel est impossible (1,3 s par passe). Proposition : texte partiel produit par `base` (0,42 s) en priorité basse, jamais devant la transcription finale ; désactivé automatiquement si le bench du premier lancement donne `base` > 0,5 × temps réel.

## 4. Capture audio

> À spécifier

## 5. HUD (interface)

Charte : Windows 11 natif (Fluent) : Segoe UI Variable, surfaces Mica/flyout, rayon 8 px, couleur d'accent Windows, thème clair/sombre suivi du système. Le HUD ne prend jamais le focus (§ 2).

États à représenter : repos (écoute coupée), écoute, parole détectée (niveau micro + texte partiel), transcription, inséré, fenêtre administrateur (Ctrl+V), erreur (micro absent).

Maquette cliquable : [`mockups/hud-v1.html`](mockups/hud-v1.html) (démo scriptée, aucune transcription réelle). Trois directions :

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

Une commande au milieu d'une phrase reste du texte (évite les déclenchements involontaires). Commandes personnalisables : v1.

## 8. Configuration et stockage

| Élément | Emplacement | Détail |
|---|---|---|
| Réglages | `%APPDATA%\Kanto\config.json` | JSON (camelCase), écriture atomique (fichier temporaire + renommage), valeurs manquantes = défauts, validation au chargement (modèle inconnu → small, pause bornée 300–2000 ms) |
| Modèles | `%LOCALAPPDATA%\Kanto\models` (modifiable) | `ggml-<clé>.bin` ; téléchargés depuis Hugging Face dans `<fichier>.part`, taille et SHA-256 vérifiées contre le catalogue embarqué, puis renommés ; « installé » = taille exacte |

Réglages exposés (fenêtre « Réglages… » de la zone de notification) : modèle principal (Parakeet v3 recommandé, Base, Small, Large v3 Turbo), texte en cours de dictée, micro (liste WASAPI ou défaut de Windows), raccourci (double Ctrl ou Ctrl+Alt+Espace via `RegisterHotKey`, refus si déjà pris), pause de fin de phrase, « à la ligne » en Maj+Entrée (D11), dossier des modèles (lecture seule dans l'UI pour l'instant).

Comportements :
- Premier lancement ou modèles requis absents : moteur en état « à configurer », fenêtre de réglages ouverte avec un bandeau « Modèles à télécharger » (636 Mo pour la configuration par défaut). Le double Ctrl ouvre les réglages tant que le moteur n'est pas prêt.
- Enregistrer recharge le moteur seulement si un paramètre du moteur change (modèle, texte en cours, micro, pause, Maj+Entrée, dossier) ; le raccourci change à chaud. L'ancien moteur est libéré avant le chargement du nouveau.
- Un modèle utilisé par les réglages enregistrés ne peut pas être supprimé.

## 9. Sécurité et confidentialité

> À spécifier

## 10. Packaging, installation, mises à jour

> À spécifier

## 11. Roadmap

| Phase | Contenu |
|---|---|
| Spike | Phase 1 **faite** : bench modèles CPU / Vulkan, VAD sur fichiers, insertion et double Ctrl automatisés. Phase 2 **faite** : pipeline Rust en processus (VAD en flux, small + partiels base, commandes, insertion de bout en bout, 1,8 s de latence). Reste : voix réelle au micro, vraies apps |
| MVP | **Squelette + réglages faits** (moteur, HUD, zone de notification, insertion, réglages, modèles) ; reste D16, D18, installeur. Contenu : HUD non activant, écoute mains libres (VAD Silero), insertion phrase par phrase, whisper.cpp, insertion hybride + gestion fenêtres admin, commandes vocales fixes, tray, réglages, téléchargement des modèles |
| v1 | Push-to-talk + bascule, commandes vocales personnalisables, accélération GPU affinée |
| v2 | Option lancement élevé ou `uiAccess` (exe signé, Program Files) |
| v2 | > À spécifier |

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

## 13. Points ouverts
- Tests manuels à faire par Jeremy : `spike/input-test` en mode `manual` dans VS Code, navigateur, Teams, Windows Terminal, Office et un terminal administrateur ; mode `hook` pour le double Ctrl physique.
- Test à la voix réelle : `spike/pipeline` en `--mic` puis `--mic --insert` (latence, erreurs, bruit de clavier, commandes).
- Blocs restants : § 4 capture audio, § 8 configuration, § 9 sécurité, § 10 packaging.

## 14. Risques acceptés

> À spécifier
