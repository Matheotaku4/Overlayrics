# Overlayrics Android

Application Android native (Kotlin, Jetpack Compose, overlay système) des paroles synchronisées en surimpression. Version **1.0.0** (versionCode 1), publiée le 29 décembre 2026 : [release android-v1.0.0](https://github.com/Matheotaku4/Overlayrics/releases/tag/android-v1.0.0) (APK, AAB, `SHA256SUMS`, notes de version) — voir [docs/ANDROID.md](../docs/ANDROID.md) pour l'architecture, les vérifications et la publication.

## Construire

Prérequis : JDK 17, Android SDK Platform 35 et Build-Tools 35.0.0 (`ANDROID_HOME` ou `ANDROID_SDK_ROOT`), Gradle fourni par le wrapper.

```bash
cd android
./gradlew testDebugUnitTest        # 91 tests unitaires JVM
./gradlew assembleDebug            # APK debug : app/build/outputs/apk/debug/app-debug.apk
./gradlew assembleRelease bundleRelease   # APK/AAB release (R8) ; signés si une clé est configurée
./gradlew lintDebug
```

## Signer la release (facultatif en local)

Créer `android/keystore.properties` (ignoré par git) :

```properties
storeFile=keystore.jks
storePassword=…
keyAlias=…
keyPassword=…
```

ou définir `OVERLAYRICS_KEYSTORE`, `OVERLAYRICS_KEYSTORE_PASSWORD`, `OVERLAYRICS_KEY_ALIAS` et `OVERLAYRICS_KEY_PASSWORD`. Sans clé, `assembleRelease` produit `app-release-unsigned.apk`.

## Utilisation

1. Installer l'APK, ouvrir Overlayrics.
2. Accorder **Accès aux notifications** (lecture du lecteur de musique) et **Affichage par-dessus les autres applications**.
3. Appuyer sur **Afficher l'overlay**, lancer un lecteur (Spotify, YouTube Music, lecteur local…).

Les réglages (style, position, taille, opacité, fond, décalages, crédit, silences, pause, mouvement réduit) sont dans l'écran unique, avec un aperçu animé. Les paroles viennent de LRCLIB puis lrc.red ; aucune donnée n'est envoyée ailleurs.

## Publication

La 1.0.0 est publiée dans la [release android-v1.0.0](https://github.com/Matheotaku4/Overlayrics/releases/tag/android-v1.0.0) (APK, AAB, `SHA256SUMS`, notes de version). Le workflow `.github/workflows/android.yml` construit et teste le projet, et publie une release GitHub (APK et AAB signés + `SHA256SUMS`) quand un tag ou une branche `android-v*` correspondant à `versionName` est poussé. Secrets et métadonnées F-Droid : [docs/ANDROID.md](../docs/ANDROID.md) §8.
