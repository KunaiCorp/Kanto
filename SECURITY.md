# Sécurité

## Signaler une faille

Ne pas ouvrir d'*issue* publique. Utiliser de préférence le bouton **Report a vulnerability** de l'onglet [Security](https://github.com/KunaiCorp/Kanto/security) du dépôt, ou écrire à <kunai-technology@proton.me>.

Préciser la version de Kanto et celle de Windows, les étapes pour reproduire et l'impact constaté. Le journal `%LOCALAPPDATA%\Kanto\journal.log` **contient le texte dicté** : retirer tout ce qui est privé avant d'en joindre un extrait.

Kanto est maintenu par une seule personne : un accusé de réception est envoyé sous 14 jours, sans délai de correction garanti.

## Versions suivies

Seule la dernière version publiée reçoit des correctifs.

## Sont notamment des failles

- de la voix ou du texte dicté qui quitte le poste ;
- un modèle téléchargé accepté malgré une empreinte SHA-256 incorrecte ;
- l'exposition du mot de passe du proxy ;
- une élévation de privilèges par l'application ou son installateur.
