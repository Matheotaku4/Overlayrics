# Overlayrics Android

Application Android native (Kotlin, Jetpack Compose, overlay système) des paroles synchronisées en surimpression. Version **1.0.0** (versionCode 2), publiée **dans la même release que le bureau Linux** : [release v1.0.0](https://github.com/Matheotaku4/Overlayrics/releases/tag/v1.0.0) — `overlayrics-android-v1.0.0.apk`, `overlayrics-android-v1.0.0.aab`, `overlayrics-v1.0.0-x86_64-linux.tar.gz` et `SHA256SUMS`. Voir [docs/ANDROID.md](../docs/ANDROID.md) pour l'architecture, les vérifications et la publication, et [docs/RELEASE_NOTES_v1.0.0.md](../docs/RELEASE_NOTES_v1.0.0.md) pour les notes de version.

## Fonctions (mêmes que le bureau)

- **Trois styles** : Karaoké, Défilement, Panneau latéral (pochette, titre, artiste).
- **Animations Better Lyrics** (mêmes constantes et formules que le bureau, portées de `site/app.js`) : balayage doux par mot et par syllabe, halo, oscillation du mot actif, vague de lettres, focus des lignes voisines (opacité, flou, échelle), défilement chronométré, scène Karaoké, points instrumentaux, états vides, mouvement réduit, limite d'images.
- **Cinq sources** : Better Lyrics API (clé facultative), Unison, LRCLIB, YouLyPlus (LyricsPlus, KPoe), lrc.red (TTML puis LRC enrichi) ; ordre et activation configurables ; crédits Unison, YouLyPlus et lrc.red toujours affichés.
- **TTML** (syllabes, mots, chœurs, duos, RTL) et **KPoe** ; duos alignés à droite, chœurs entre parenthèses.
- **Choix manuel** : recherche multi-sources, candidats avec aperçu, import LRC / LRC enrichi / TTML / texte, « pas de paroles ».
- **Pochettes** : lecteur, sinon iTunes, sinon MusicBrainz + Cover Art Archive.
- **Préréglages** (8, identiques au bureau), **10 positions**, réglages complets (texte, interligne, opacité, fond, arrondi, contour, crédit, silences, pause, sans paroles, mouvement réduit, images/s).
- **Décalage global et par morceau**, **décalage appris par lecteur** (mêmes règles que le bureau), **lecteur préféré**.
- **Mode édition tactile** : glisser pour déplacer, poignée pour redimensionner, pincer pour la taille du texte ; notification avec actions **Édition**, **Paroles**, **Masquer**.

## Construire

Prérequis : JDK 17, Android SDK Platform 35 et Build-Tools 35.0.0.

```bash
./gradlew testDebugUnitTest          # 188 tests JVM
./gradlew assembleDebug              # APK debug
./gradlew assembleRelease bundleRelease   # APK + AAB release (signés si android/keystore.properties ou secrets)
```

La signature de release est facultative en local (`android/keystore.properties` ou `keystore.jks` ignorés par git) ; la CI et la release utilisent les quatre secrets GitHub (`ANDROID_KEYSTORE_BASE64`, `ANDROID_KEYSTORE_PASSWORD`, `ANDROID_KEY_ALIAS`, `ANDROID_KEY_PASSWORD`).

## Publication

- `.github/workflows/release.yml` : release **unifiée** bureau Linux + Android pour un tag ou une branche `v*` (par exemple `v1.0.0`) — construit les deux plateformes, publie une seule release avec le `SHA256SUMS` commun et supprime l'ancienne release séparée `android-v1.0.0`.
- `.github/workflows/android.yml` : CI Android seule (push `main`, pull request `android/**`, `workflow_dispatch`) — tests, APK debug, APK/AAB release en artefacts.

L'APK publié se met à jour par-dessus la version 1.0.0 précédente (même clé de signature, `versionCode` 1 → 2).

## Licence

GPL-3.0-or-later. Code source : https://github.com/Matheotaku4/Overlayrics
