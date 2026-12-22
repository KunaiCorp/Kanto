# Contribuer à Kanto

Merci de l'intérêt porté au projet. Les échanges suivent le [code de conduite](CODE_OF_CONDUCT.md).

## Signaler un bug

Ouvrir une *issue* en précisant :

- la version de Kanto et celle de Windows ;
- le processeur, la carte graphique et le modèle choisi (Base, Small, Large v3 Turbo) ;
- l'application dans laquelle le texte devait s'écrire ;
- ce qui était attendu, ce qui s'est passé, et comment le reproduire.

Le journal `%LOCALAPPDATA%\Kanto\journal.log` aide au diagnostic, mais **il contient le texte dicté** : le relire et retirer tout ce qui est privé avant d'en publier un extrait.

Pour une faille de sécurité, ne pas ouvrir d'*issue* publique : écrire à <kunai-technology@proton.me>.

## Proposer une évolution

Ouvrir une *issue* avant de coder, sauf pour une petite correction. Les décisions de conception (les repères « D… ») et leurs raisons sont dans [`WHITEPAPER.md`](WHITEPAPER.md).

Un principe n'est pas négociable : la voix et le texte restent sur le poste. Le réseau ne sert qu'à télécharger les modèles et à tester la connexion.

## Préparer son poste

Les prérequis, la compilation et le lancement sont décrits dans le [README](README.md#développement).

## Règles de code

- Noms en anglais, commentaires en français.
- Variables en `PascalCase`, y compris en Rust, TypeScript et Python.
- Scripts PowerShell compatibles 5.1 et 7.
- Interface en français, lisible en thème clair et en thème sombre.
- La capsule ne doit jamais prendre le focus, sinon le texte dicté n'arrive plus dans la bonne fenêtre.
- Un nouveau composant tiers doit être ajouté à [`THIRD-PARTY-NOTICES.md`](THIRD-PARTY-NOTICES.md).

## Vérifier avant d'envoyer

```bash
cargo test -p kanto-core --release   # tests unitaires
cd app && npm run build              # types et interface
```

Pour un changement du moteur, de l'insertion ou de la capsule, lancer aussi le test de bout en bout (voir [Tests](README.md#tests)). Essayer enfin avec sa propre voix : les fichiers audio de test sont en voix de synthèse, plus nette qu'une vraie.

Les tests ne doivent toucher ni la configuration, ni le presse-papier, ni les fenêtres de la personne qui les lance.

## Envoyer une *pull request*

- Un seul sujet par *pull request*, avec des messages de commit courts, en français.
- Expliquer le pourquoi du changement et ce qui a été testé.
- Joindre une capture d'écran si l'interface change.
- Mettre à jour le README ou le whitepaper si le comportement change.

## Licence des contributions

En envoyant une contribution, vous acceptez qu'elle soit distribuée sous la licence du projet, [PolyForm Noncommercial 1.0.0](LICENSE), et vous confirmez avoir le droit de la proposer.
