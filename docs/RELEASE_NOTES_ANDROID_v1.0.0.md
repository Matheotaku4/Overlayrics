# Overlayrics Android 1.0.0 — premières paroles en surimpression sur téléphone

Première version Android d'Overlayrics : une application native Kotlin qui affiche les paroles synchronisées du morceau en cours par-dessus toutes les applications, sans voler le focus ni bloquer les clics. Version 1.0.0 (`android-v1.0.0`).

## Ce qui arrive

### Lecture des médias
- Détection du lecteur en cours par les sessions média Android (Spotify, YouTube Music, Deezer, lecteurs locaux…).
- Choix automatique de la session qui joue, suivi des changements de lecture et de métadonnées.
- Horloge de lecture extrapolée au rythme annoncé, recalée sur les sauts, figée en pause, bornée à la durée du morceau.

### Paroles
- Recherche automatique sur **LRCLIB** puis **lrc.red**, avec les mêmes règles de nettoyage des titres et de score que la version bureau.
- LRC enrichi (mot à mot) quand la source en fournit, sinon synchronisation par ligne, sinon texte simple.
- Cache disque des paroles, vidable depuis les réglages.
- Bouton « Réessayer la recherche de paroles » quand la recherche échoue ou ne trouve rien.
- Crédit obligatoire « Lyrics from lrc.red » toujours affiché ; crédit générique optionnel pour les autres sources.

### Overlay
- Fenêtre par-dessus les autres applications, sans focus ni toucher : `TYPE_APPLICATION_OVERLAY`.
- Styles **Karaoké** et **Défilement**, position **Haut / Centre / Bas**, taille du texte, opacité et fond translucide réglables.
- Balayage par mot, défilement fluide, note ♪ pendant les silences instrumentaux de 6 s ou plus, mouvement réduit, masquer en pause.
- Décalage global et décalage mémorisé par morceau (±50 ms).
- Aperçu animé dans l'application.
- Notification du service au premier plan avec bouton **Masquer**.

### Vie privée
- Aucun compte, aucune publicité, aucune télémétrie.
- Le réseau ne sert qu'à chercher les paroles sur LRCLIB et lrc.red.
- L'accès aux notifications sert uniquement à lire les sessions média ; aucune notification n'est lue ni conservée.

## Installation

- APK : `overlayrics-android-v1.0.0.apk` (signé avec la clé de release), empreinte dans `SHA256SUMS`.
- AAB (Google Play) : `overlayrics-android-v1.0.0.aab` (signé avec la même clé), publié avec la release, empreinte dans `SHA256SUMS`.
- Empreinte SHA-256 du certificat de signature (APK et AAB) : `29:DB:96:85:BC:43:CD:6F:8A:BA:B8:1C:AA:51:D4:54:8C:88:6E:07:62:1F:15:2B:EE:FC:A0:96:46:7F:EC:58` (`apksigner verify --print-certs` ou `keytool -printcert -jarfile`).
- Android 8.0 (API 26) ou plus récent.
- Au premier lancement : accorder **Accès aux notifications** et **Affichage par-dessus les autres applications**, puis appuyer sur **Afficher l'overlay**.

## Limites connues de la 1.0

- Le moteur d'animation Rust Braccato du bureau n'est pas embarqué : le rendu est fait en Kotlin/Canvas avec la même grammaire visuelle.
- Le TTML de lrc.red n'est pas analysé ; son LRC enrichi est utilisé.
- Deux styles (Karaoké, Défilement) ; pas de Panneau latéral avec pochette.
- Pas de choix manuel des paroles ni d'autres fournisseurs.
- Pas encore d'apprentissage du décalage par sortie Bluetooth.
- Aucun test sur appareil réel n'a été fait dans la machine de développement : voir `docs/ANDROID.md` §7 pour la liste de contrôle à valider avant publication.

## Licence

GPL-3.0-or-later. Code source : https://github.com/Matheotaku4/Overlayrics
