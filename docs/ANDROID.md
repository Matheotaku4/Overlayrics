# Overlayrics Android 1.0 — architecture, vérifications et publication

Overlayrics Android est l'application native Android des paroles synchronisées en surimpression : les paroles du morceau joué par le téléphone s'affichent au-dessus de toutes les applications, sans voler le focus ni intercepter les touches. Le projet vit dans [`android/`](../android) ; la version **1.0.0** (versionCode 1) est publiée dans la [release GitHub `android-v1.0.0`](https://github.com/Matheotaku4/Overlayrics/releases/tag/android-v1.0.0) (APK, AAB, `SHA256SUMS`, notes de version) ; voir §8 pour le détail et les vérifications.

Ce document décrit l'architecture (lecture des médias, paroles, overlay, rendu), les autorisations, ce qui a été vérifié dans la machine de développement et comment publier la 1.0.

---

## 1. Choix et périmètre

- **Kotlin natif** : Jetpack Compose pour l'écran de réglages, vue `Canvas` personnalisée pour l'overlay. Pas de webview, pas de compte, pas de publicité, pas de télémétrie.
- **`minSdk 26`** (Android 8.0, date de `TYPE_APPLICATION_OVERLAY`), **`compileSdk`/`targetSdk 35`** (Android 15).
- **Parité avec le bureau** : styles Karaoké et Défilement, balayage par mot, note ♪ pendant les silences instrumentaux, crédit de la source, décalage global et décalage par morceau (±50 ms), mouvement réduit, masquer en pause, aperçu animé dans les réglages.
- **Mêmes règles de paroles que le bureau** : analyse LRC / LRC enrichi / texte simple et nettoyage des métadonnées portés fidèlement de `crates/core/src/parse/lrc.rs` et `crates/core/src/clean.rs` ; fournisseurs LRCLIB puis lrc.red ; cache disque.
- **Limites assumées de la 1.0** :
  - le moteur Rust Braccato (`wgpu`/WGSL) n'est pas embarqué sur Android ; le rendu est fait en Kotlin/Canvas avec la même grammaire visuelle (texte blanc, balayage par mot, lignes voisines atténuées, défilement décéléré, note ♪ pulsante) ;
  - le TTML de lrc.red n'est pas analysé : le LRC enrichi de lrc.red (horodatage mot à mot) est utilisé ;
  - deux styles (Karaoké, Défilement) ; pas de Panneau latéral avec pochette ;
  - pas de choix manuel de paroles, pas d'autres fournisseurs (Better Lyrics API, Unison, YouLyPlus) ;
  - pas d'apprentissage du décalage par sortie audio (Bluetooth).

---

## 2. Vue d'ensemble

```text
┌──────────────────────── Android ────────────────────────┐
│  Application (OverlayricsApp)                          │
│    SettingsStore (SharedPreferences → StateFlow)       │
│    LyricsRepository (cache disque + fournisseurs)      │
│                                                        │
│  MainActivity + Compose (ui/)                          │
│    autorisations, état, style, position, taille,       │
│    opacité, fond, décalages, aperçu animé              │
│                                                        │
│  OverlayService (premier plan, specialUse)             │
│    ├── MediaSessionMonitor ◄── MediaListenerService    │
│    │      (accès notifications, MediaSessionManager)   │
│    ├── PlaybackClock (horloge monotone extrapolée)     │
│    ├── LyricsRepository (via Dispatchers.IO)           │
│    ├── DisplayList (lignes + silences instrumentaux)   │
│    ├── LyricsView (Canvas + Choreographer)             │
│    ├── OverlayWindow (TYPE_APPLICATION_OVERLAY)        │
│    └── OverlayNotifications (notification premier plan)│
└────────────────────────────────────────────────────────┘
```

Arborescence de `android/app/src/main/java/io/github/matheotaku4/overlayrics/` :

| Fichier | Rôle |
| --- | --- |
| `OverlayricsApp.kt` | Objets partagés : `SettingsStore`, `LyricsRepository`, User-Agent. |
| `MainActivity.kt` | Écran unique Compose (thème encre / blanc cassé du site). |
| `data/OverlaySettings.kt` | Réglages, bornes (`clamped()`), énumérations Style et Ancrage. |
| `data/SettingsStore.kt` | Persistance des réglages et des décalages par morceau, exposée en `StateFlow`. |
| `data/TrackOffsets.kt` | Décalages par morceau en JSON (200 entrées max). |
| `media/MediaListenerService.kt` | `NotificationListenerService` : autorisation nécessaire à `MediaSessionManager`. |
| `media/MediaSessionMonitor.kt` | Sessions média actives → événements `NowPlaying` (callbacks, reprise après refus). |
| `media/SessionPicker.kt` | Règle de choix de la session suivie, pure et testée sur JVM. |
| `media/PlaybackClock.kt` | Horloge de lecture monotone, extrapolée et recalée. |
| `lyrics/LrcParser.kt` | LRC, LRC enrichi, texte simple. |
| `lyrics/TextMatch.kt` | Nettoyage titre/artiste, similarité, score de correspondance, clés de cache. |
| `lyrics/LyricsDoc.kt` | Modèle de paroles (`SyncLevel` : `PLAIN`, `LINE`, `WORD`). |
| `lyrics/LyricsCache.kt` | Sérialisation JSON du cache. |
| `lyrics/LyricsRepository.kt` | Cache → LRCLIB → lrc.red, repli sur erreur. |
| `lyrics/providers/LrclibProvider.kt` | LRCLIB : `/api/get` puis `/api/search`. |
| `lyrics/providers/LrcredProvider.kt` | lrc.red : `/search.json`, `/s/{ISRC}.json`, `files.lrc`. |
| `overlay/OverlayService.kt` | Service au premier plan : orchestration lecteur → paroles → horloge → vue, actions Démarrer / Arrêter / Réessayer. |
| `overlay/OverlayWindow.kt` | Fenêtre système : ajout, taille, centrage, ancrage, retrait. |
| `overlay/OverlayNotifications.kt` | Canal, construction et mise à jour de la notification du service. |
| `overlay/OverlayMetrics.kt` | Hauteur de la fenêtre, partagée entre le service et l'aperçu des réglages. |
| `overlay/LyricsView.kt` | Dessin Canvas et boucle d'images par `Choreographer`. |
| `overlay/TextLayout.kt` | Mesure du texte et retour à la ligne, cache par ligne et taille. |
| `overlay/DisplayList.kt` | Liste affichée (lignes + notes ♪) et index actif. |
| `overlay/Motion.kt` | `ScrollController` (défilement décéléré) et `Pulse` (note ♪). |
| `overlay/OverlayGeometry.kt` | Ancrage vertical, largeur maximale, centrage. |
| `overlay/OverlayState.kt` | État partagé service ↔ activité (`StateFlow`). |
| `ui/` | Thème Compose, écran de réglages, permissions, paroles de démo. |
| `util/Http.kt` | `HttpURLConnection`, User-Agent identifiable, une reprise sur `429`. |

---

## 3. Lecture des médias

1. L'utilisateur accorde **Accès aux notifications** à Overlayrics. Android exige ce service (`MediaListenerService`, protégé par `BIND_NOTIFICATION_LISTENER_SERVICE`) pour autoriser `MediaSessionManager.getActiveSessions()`. Le service **ne lit ni n'archive aucune notification**.
2. `MediaSessionMonitor` s'enregistre auprès de `MediaSessionManager` (`OnActiveSessionsChangedListener`) et pose un `MediaController.Callback` sur chaque session active (`onPlaybackStateChanged`, `onMetadataChanged`, `onSessionDestroyed`).
3. Choix de la session (`SessionPicker`, règle pure couverte par des tests JVM) : celle qui joue (`STATE_PLAYING`), sinon celle déjà suivie, sinon la première qui expose un titre ou un artiste. Les sessions sans métadonnées sont ignorées. Une session qui commence à jouer prend la main.
4. Position : à chaque événement, la position est estimée à l'heure d'émission avec
   `position + (elapsedRealtime − lastPositionUpdateTime) × playbackSpeed` (bornée à la durée), puis `PlaybackClock` l'extrapole entre deux événements. L'horloge se recale sur un changement de lecture, de vitesse ou un saut de plus de 150 ms ; un écart plus petit est ignoré ; la pause fige la position ; une position n'est jamais négative ni au-delà de la durée.
5. Un changement de `title`/`artist`/`album`/`durée` identifie un nouveau morceau : l'horloge repart de zéro, le décalage par morceau est relu, le cache est consulté puis le réseau.
6. Sans session avec morceau, `onNowPlaying(null)` est émis : l'overlay ne dessine rien et l'état revient à « aucun morceau ». Sans accès aux notifications, l'enregistrement échoue proprement (`SecurityException`) et est retenté toutes les 2 s : accorder l'accès pendant que l'overlay tourne suffit.

Aucun fichier audio n'est lu : Overlayrics n'a besoin ni de stockage audio, ni du micro, ni de la position.

---

## 4. Paroles, synchronisation et décalages

### Recherche

1. **LRCLIB** (`https://lrclib.net`, sans clé) : `GET /api/get?track_name=&artist_name=&album_name=&duration=` si la durée est connue et valide (1–3600 s), puis repli sur `GET /api/search?track_name=&artist_name=` (20 premiers résultats notés côté client). Un enregistrement n'est retenu que si `match_score.valid` : titre ≥ 0,6, artiste ≥ 0,34 (ou vide), durée à ±10 s (45 % titre, 25 % artiste, 30 % durée). À score égal, la synchronisation mot > ligne l'emporte. Un enregistrement `instrumental` sans paroles devient un document « instrumental seul ».
2. **lrc.red** (`https://lrc.red`, sans clé) si LRCLIB ne trouve rien : `GET /search.json?q=` (12 premiers résultats, ISRC valides uniquement, même score et même seuil de validité), `GET /s/{ISRC}.json`, puis `GET files.lrc` (hôte `https://lrc.red/` uniquement). Un `404` sur ces appels signifie « rien trouvé » ; un `429` ou un `5xx` remonte une erreur (« débit limité par lrc.red », « lrc.red indisponible ») au lieu d'un faux « Paroles introuvables ». Le crédit `Lyrics from lrc.red` est obligatoire et toujours dessiné. Chaque requête porte `X-Client-ID: Overlayrics/<version> (Android; https://github.com/Matheotaku4/Overlayrics); matheobeucler1@gmail.com`.
3. Toutes les requêtes portent un `User-Agent` identifiable (`Overlayrics/<version> (Android; https://github.com/Matheotaku4/Overlayrics)`), des délais courts (6 s / 8 s) et une seule reprise après `429` (Retry-After plafonné à 5 s).

### Analyse (`LrcParser`)

Port fidèle de `crates/core/src/parse/lrc.rs` :

- horodatages `mm:ss`, `mm:ss.xx`, `mm:ss.xxx`, `mm:ss:xx`, virgule ou point ; secondes < 60 ;
- étiquettes `[ti:]`, `[ar:]`, `[al:]`, `[offset:]` (décalage appliqué aux horodatages, positif = paroles plus tard, plancher à 0), multi-horodatages sur une ligne ;
- lignes enrichies `<mm:ss.xx>mot …` → `SyncLevel.WORD`, chaque mot dure jusqu'au suivant, borné à la ligne ; une ligne sans horodatage de mot reste un seul bloc ;
- fin de ligne : début de la ligne suivante si l'écart est ≤ 6 s, sinon 4 s ;
- texte sans horodatage : `SyncLevel.PLAIN`, une ligne par ligne non vide, horodatages factices de 4 s pour le défilement passif ;
- un fichier sans ligne exploitable (vide, ou uniquement des étiquettes) renvoie `null`.

### Cache

`cacheDir/lyrics/<trackKey>.json`, où `trackKey` reprend la recette du bureau (titre et artiste nettoyés, album, tranche de durée de 2 s, FNV-1a 64 bits). Écriture atomique (`.tmp` puis renommage), relecture silencieuse si le fichier est corrompu, bouton « Vider le cache des paroles » dans les réglages. Le cache est illimité en taille et ne périme pas.

### Décalages

- **Global** : `settings.offsetMs`, −2000 à +2000 ms par pas de 50 ms.
- **Par morceau** : mémorisé sous la clé `normalize(cleanTitle)|normalize(cleanArtist)` (200 entrées max, la plus ancienne est oubliée), bouton « Effacer ».
- Position des paroles = position de lecture + décalage global + décalage du morceau. Un décalage **positif avance** les paroles (elles s'affichent plus tôt).

### Silences instrumentaux

`DisplayList` reproduit `instrumental_gaps` du bureau : pour des paroles synchronisées, un silence d'au moins 6 s (intro avant la première ligne, interlude entre deux lignes, outro jusqu'à la durée si elle est connue) devient un élément `NoteItem` affiché ♪. Option « Notes pendant les silences » (activée par défaut). Un morceau instrumental seul n'affiche que ♪ si cette option est active ; sinon rien n'est dessiné. La pulsation est une sinusoïde de 1,4 s (alpha 0,45–1,0), figée à 0,85 en mouvement réduit.

---

## 5. Overlay et rendu

### Service et fenêtre

`OverlayService` est un service au premier plan (`foregroundServiceType="specialUse"`, sous-type « Lyrics overlay over other apps ») ; la fenêtre est gérée par `OverlayWindow`, la notification par `OverlayNotifications` :

- notification « Paroles en surimpression » (chaîne à faible importance) avec le morceau en cours, un bouton **Masquer** et l'ouverture de l'application ; elle n'est mise à jour qu'au changement de morceau ou de lecture ;
- fenêtre `TYPE_APPLICATION_OVERLAY`, `FLAG_NOT_FOCUSABLE | FLAG_NOT_TOUCHABLE`, format `TRANSLUCENT`, gravité `TOP|START` : elle ne prend jamais le focus, ne reçoit aucun toucher, ne bloque aucun clic ;
- largeur = `min(largeur d'écran − 24 dp, 640 dp)`, centrée horizontalement ;
- ancrage vertical : **Haut** (72 dp du bord), **Centre**, **Bas** (96 dp au-dessus du bord), recalculé au changement de configuration, de style, de taille ou de présence du crédit ;
- si l'autorisation d'affichage par-dessus les autres applications a été retirée, le service s'arrête proprement ; `START_STICKY` le relance si le système tue le processus ;
- si la recherche de paroles échoue (erreur réseau, débit limité) ou ne trouve rien, l'écran de réglages affiche **Réessayer la recherche de paroles** : le service relance la recherche du morceau courant (action `ACTION_RETRY`), repasse en état « Recherche… » et redessine, sans attendre un changement de morceau.

Tout l'état (lecteur, paroles, minuterie d'animation, réglages) vit sur le **fil principal** : les callbacks `MediaController` sont postés avec le `Handler` principal, les retours réseau reviennent par `Dispatchers.Main`, `Choreographer` s'exécute sur le fil principal.

### Boucle d'images

Aucun minuteur de rendu. `LyricsView` suit le schéma fluide du bureau :

- `Choreographer.postFrameCallback` n'est demandé que si `playing` est vrai ou si le défilement est encore en transition (`ScrollController.isAnimating`) ;
- chaque callback met à jour l'index actif (`DisplayList.indexAt`, recherche dichotomique), démarre ou poursuit le défilement, puis demande un `invalidate()` ;
- en pause, une seule image est dessinée, puis plus aucun callback n'est demandé ; quand la vue n'a rien à afficher (aucune parole, ou « Masquer en pause »), `source` renvoie `null` et rien n'est dessiné ;
- si l'index actif saute de plus de 4 éléments (saut dans le morceau), le défilement saute directement ; sinon il interpole sur 450 ms avec une décélération quadratique ; changer de cible en cours de route repart de la valeur courante ;
- en mouvement réduit, pas de balayage animé ni de défilement : tout changement est instantané et la note ♪ est fixe.

### Dessin

- **Fond** : rectangle arrondi (18 dp) noir translucide, alpha réglable (0–90 %, 42 % par défaut) ; l'opacité globale du réglage s'applique à toute la vue.
- **Karaoké** : élément actif centré (taille de police réglable, 16–40 sp, 22 sp par défaut) ; la ligne suivante est affichée à 0,62× en dessous, uniquement si la ligne active tient sur une rangée ; sinon seule la ligne active est montrée. Un silence affiche ♪ centré.
- **Défilement** : éléments sur 5 positions ; l'actif est centré à la taille réglée, les voisins à 0,74× sont atténués selon leur distance et dessinés avant l'actif ; le défilement est porté par `ScrollController`. Les lignes longues sont découpées en rangées par `TextLayoutCache`.
- **Balayage** : pour une ligne `WORD` de plusieurs mots, chaque mot se remplit sur sa propre durée (`endMs − startMs`) ; une ligne sans horodatage de mot (ou une ligne `LINE`) se balaye en 320 ms ; le texte non synchronisé (`PLAIN`) s'affiche sans balayage. Rendu : mot en blanc atténué (0,50 sur la ligne active, 0,34–0,38 sur les voisins), puis le même mot découpé par `clipRect` à `largeur × progression` en blanc pur. Ombre portée (3,5 dp) pour la lisibilité sur fond clair.
- **Crédit** : `Lyrics from lrc.red` toujours affiché pour lrc.red ; « Paroles : LRCLIB » si l'option « Afficher le crédit » est active ; 0,30× de la taille, en bas au centre.

---

## 6. Autorisations et vie privée

| Autorisation | Pourquoi | Quand |
| --- | --- | --- |
| `INTERNET` | Chercher les paroles sur LRCLIB et lrc.red | Toujours (aucun autre hôte contacté) |
| `SYSTEM_ALERT_WINDOW` | Afficher la fenêtre d'overlay par-dessus les autres applications | Réglage système « Affichage par-dessus les autres applications » |
| Accès aux notifications (`MediaListenerService`) | Autoriser la lecture des `MediaSession` actives | Réglage système « Accès aux notifications » ; aucune notification n'est lue ni conservée |
| `POST_NOTIFICATIONS` | Afficher la notification du service au premier plan | Android 13+, demandé au premier démarrage de l'overlay |
| `FOREGROUND_SERVICE`, `FOREGROUND_SERVICE_SPECIAL_USE` | Maintenir l'overlay en vie | Déclaré au manifeste |

- Aucune position, aucun accès aux fichiers audio, aucun micro, aucun compte.
- Données locales : réglages, décalages par morceau, cache des paroles.
- Réseau : seules les requêtes de recherche à LRCLIB et lrc.red, avec le titre, l'artiste, l'album et la durée du morceau ; l'en-tête `X-Client-ID` de lrc.red identifie l'application.
- Licence : GPL-3.0-or-later, comme le bureau.

---

## 7. Vérifications faites et limites

Machine de développement : Linux x86_64 sans appareil ni émulateur Android (JDK 17 Temurin, Android SDK Platform 35, Build-Tools 35.0.0, Gradle 8.11.1, AGP 8.7.3, Kotlin 2.0.21, Compose BOM 2024.12.01).

**Vérifié :**

- `./gradlew testDebugUnitTest` : **91 tests JVM, 0 échec** — `PlaybackClock` (extrapolation, pause, reprise, saut, petite dérive ignorée, vitesse, bornes, remise à zéro), `LrcParser` (LRC, LRC enrichi, ligne lrc.red réelle, offsets, bornes 6 s / 4 s, texte simple, BOM/CRLF, variantes d'horodatage, multi-horodatages, bornage des mots), `TextMatch` (nettoyage de titres et d'artistes, normalisation, similarités, listes d'artistes, score et seuils, clés stables et sûres pour un nom de fichier, vecteurs FNV-1a), `DisplayList` (intro/interlude/outro, seuil de 6 s, non synchronisé, instrumental seul affiché avec l'option et masqué sans, `indexAt`), `ScrollController`/`Pulse`, `OverlayGeometry`, `OverlayMetrics` (hauteur de l'aperçu égale à la hauteur réelle), `OverlaySettings`, `TrackOffsets`, `LyricsCache`, `SessionPicker` (session qui joue, session suivie conservée ou remplacée, sessions sans métadonnées ignorées), `LrclibProvider` et `LrcredProvider` avec un faux HTTP (signature exacte, repli recherche, préférence mot > ligne, mauvaise correspondance écartée, instrumental, texte seul, `429`, `503`, `404` → introuvable, `429`/`5xx` sur les fichiers lrc.red → erreur, hôte lrc.red refusé, en-tête `X-Client-ID`), `LyricsRepository` (cache, repli lrc.red, erreur réseau sur un fournisseur, introuvable, échec, cache corrompu, vidage).
- `./gradlew assembleDebug` : APK debug de 8,9 Mo.
- `./gradlew assembleRelease` : R8 et réduction des ressources, APK release **non signé** d'environ 0,92 Mo sans clé de signature (voir §8).
- `./gradlew assembleRelease bundleRelease` avec une clé de test jetable (supprimée ensuite) : `app-release.apk` (0,93 Mo) et `app-release.aab` (2,1 Mo) signés ; `apksigner verify` confirme la signature, `aapt2 dump badging` confirme `io.github.matheotaku4.overlayrics`, `versionCode=1`, `versionName=1.0.0`, `minSdk 26`, `targetSdk 35` et les cinq autorisations attendues.
- `./gradlew testDebugUnitTest assembleRelease bundleRelease` avec la clé de release (`android/overlayrics-release.jks`) : **BUILD SUCCESSFUL**, 91 tests ; APK de 928 483 octets et AAB de 2 149 188 octets signés, `apksigner verify` (schéma v2, certificat `CN=Overlayrics, O=Matheotaku4`, SHA-256 `29:DB:…:EC:58`) et `jarsigner -verify` (exit 0) OK.
- `./gradlew lintDebug` (après les correctifs d'audit) : 0 erreur ; 19 avertissements, tous informatifs : versions plus récentes disponibles pour AGP et les bibliothèques AndroidX (versions choisies de fin 2024, testées ensemble) et dossier `mipmap-anydpi-v26` signalé comme redondant avec `minSdk 26` (il reste nécessaire : Android n'accepte l'icône adaptative que dans un dossier `-v26`).
- **Fournisseurs en réel** depuis la VM avec `UrlConnectionHttpFetcher` (test temporaire, non conservé) : « Killer Queen » (Queen) → LRCLIB renvoie un LRC ligne par ligne (43 lignes, 2 670 ms → 164 830 ms), lrc.red renvoie un LRC enrichi mot à mot (48 lignes, crédit `Lyrics from lrc.red`, titre/artiste/durée 181 024 ms) ; `LyricsRepository.load` trouve puis sert depuis le cache au second appel.

**Workflow GitHub :** le job `build` tourne sur `main` (sans filtre de chemins sur `push` ; run vert sur `13f6c44` : tests, APK debug, APK/AAB release, artefacts). Le job `release` a tourné sur la branche `android-v1.0.0` (run [52530165532](https://github.com/Matheotaku4/Overlayrics/actions/runs/52530165532)) : clé déchiffrée, 91 tests, APK et AAB signés, signatures vérifiées, release publiée, AAB déposé en artéfact, branche supprimée — toutes les étapes vertes. La release publiée a été téléchargée et contrôlée : `sha256sum -c SHA256SUMS` OK pour l'APK et l'AAB, `apksigner verify` (schéma v2, certificat `CN=Overlayrics, O=Matheotaku4`, SHA-256 `29:DB:96:85:BC:43:CD:6F:8A:BA:B8:1C:AA:51:D4:54:8C:88:6E:07:62:1F:15:2B:EE:FC:A0:96:46:7F:EC:58`), `aapt2 dump badging` (`io.github.matheotaku4.overlayrics`, `versionCode=1`, `versionName=1.0.0`, `minSdkVersion 26`, `targetSdkVersion 35`), `jarsigner -verify` et `keytool -printcert` OK pour l'AAB, et le corps de la release est identique à [`docs/RELEASE_NOTES_ANDROID_v1.0.0.md`](RELEASE_NOTES_ANDROID_v1.0.0.md).

**Non vérifié (aucun appareil ni émulateur ici) :**

- l'exécution réelle de l'application : aucun écran n'a été lancé, aucun APK n'a été installé ;
- l'overlay à l'écran : autorisation `SYSTEM_ALERT_WINDOW`, position et taille réelles de la fenêtre, rendu du balayage, du défilement, de la note ♪, crédit, rotation, changement de style ou de taille en direct ;
- la lecture réelle des `MediaSession` (Spotify, YouTube Music, lecteur local…), les autorisations, la position extrapolée sur de vrais lecteurs, pause/saut/changement de morceau ;
- le service au premier plan (notification, bouton Masquer, redémarrage après arrêt par le système, Android 13+ sans autorisation de notification, Android 15) ;
- l'aperçu animé des réglages, le bouton « Réessayer la recherche de paroles », le comportement batterie, l'accessibilité et les polices non latines (arabe, hébreu, CJK : dessin mot à mot, pas de réordonnancement bidi).

**À tester sur un appareil** (liste de contrôle pour la 1.0) : installer l'APK, accorder les deux accès, lancer un lecteur, vérifier détection + paroles + synchro + balayage, changer de style/position/taille/opacité/fond, décalages global et morceau, pause/saut/reprise, changement de morceau, note ♪ sur un morceau à long silence, rotation, « Masquer en pause », bouton Masquer de la notification, absence de clic avalé, consommation quand la musique est en pause, lecture écran éteint puis rallumé.

---

## 8. Publication de la 1.0

### État actuel

- **Release GitHub publiée le 29 décembre 2026** : [`android-v1.0.0`](https://github.com/Matheotaku4/Overlayrics/releases/tag/android-v1.0.0) (« Overlayrics Android 1.0.0 »), tag `android-v1.0.0` sur le commit `13f6c44f4bd926370c3e46160be286d8ffbe622a` (`main`), branche `android-v1.0.0` supprimée après publication, run Actions [52530165532](https://github.com/Matheotaku4/Overlayrics/actions/runs/52530165532) vert (jobs `build` et `release`). Assets publiés :
  - `overlayrics-android-v1.0.0.apk` — 928 483 octets, SHA-256 `7a9133ed77c680cbfaad39c9ec59642f5bcecacfe1f2823788db25b882d691ac` (schéma v2, certificat `CN=Overlayrics, O=Matheotaku4`, SHA-256 `29:DB:…:EC:58`) ;
  - `overlayrics-android-v1.0.0.aab` — 2 149 188 octets, SHA-256 `70bcf02e5053cfecb8a83d4f28590e9b59b7e1d0b7c813f9c10d9167b9215007` (signé avec la même clé) ;
  - `SHA256SUMS` — 194 octets (une ligne par fichier ; `sha256sum -c SHA256SUMS` OK sur les deux téléchargements) ;
  - notes de version : le corps de la release est identique à [`docs/RELEASE_NOTES_ANDROID_v1.0.0.md`](RELEASE_NOTES_ANDROID_v1.0.0.md).
- `versionName = "1.0.0"`, `versionCode = 1` dans [`android/app/build.gradle.kts`](../android/app/build.gradle.kts) ; l'APK publié déclare `io.github.matheotaku4.overlayrics`, `minSdkVersion 26`, `targetSdkVersion 35`.
- Workflow : [`.github/workflows/android.yml`](../.github/workflows/android.yml) ; le job `build` tourne sur `main`, le job `release` sur `android-v*`.
- Clé de signature de release : `android/overlayrics-release.jks` (RSA 4096, alias `overlayrics`, PKCS12, valide 10 000 jours), avec `android/keystore.properties` et `android/keystore.b64` (base64 pour `ANDROID_KEYSTORE_BASE64`) — fichiers ignorés par git, à sauvegarder hors du dépôt. Empreinte SHA-256 du certificat : `29:DB:96:85:BC:43:CD:6F:8A:BA:B8:1C:AA:51:D4:54:8C:88:6E:07:62:1F:15:2B:EE:FC:A0:96:46:7F:EC:58`. Les quatre secrets GitHub Actions sont configurés dans le dépôt.

### Option A — release GitHub (recommandée pour publier tout de suite)

Le workflow `Android` (déclenché aussi à la main par `workflow_dispatch`) :

- sur `push` vers `main` (sans filtre de chemins) et sur pull request (chemins `android/**` et workflow) : lance les tests, construit l'APK debug et l'APK/AAB release (signé si les quatre secrets sont présents, sinon non signé) et les dépose en artefacts ; le secret `ANDROID_KEYSTORE_BASE64` est exposé en variable d'environnement `KEYSTORE_B64` pour être testé dans un `if` (le contexte `secrets` n'y est pas lisible) ;
- sur un tag `android-v*` **ou une branche `android-v*`** (par exemple `android-v1.0.0`) : vérifie que le nom correspond à `versionName`, exige la clé de signature, construit l'APK et l'AAB release signés, crée le tag `android-v1.0.0` s'il manque (cas d'une branche), vérifie la signature des deux fichiers, publie la release GitHub `Overlayrics Android 1.0.0` avec `overlayrics-android-v1.0.0.apk`, `overlayrics-android-v1.0.0.aab` et `SHA256SUMS` (empreintes SHA-256 des deux fichiers), puis supprime la branche `android-v1.0.0` ; l'AAB est aussi déposé en artéfact de workflow.

Secrets dans GitHub (Settings → Secrets and variables → Actions) — les quatre sont configurés dans le dépôt :

| Secret | Contenu |
| --- | --- |
| `ANDROID_KEYSTORE_BASE64` | Fichier de clés PKCS12 encodé en base64 (`base64 -w0 keystore.jks`) |
| `ANDROID_KEYSTORE_PASSWORD` | Mot de passe du magasin |
| `ANDROID_KEY_ALIAS` | Alias de la clé |
| `ANDROID_KEY_PASSWORD` | Mot de passe de la clé |

Création de la clé (déjà faite pour la 1.0 ; à conserver précieusement : sans elle, plus de mise à jour possible) :

```bash
keytool -genkeypair -v -keystore overlayrics.jks -alias overlayrics \
  -keyalg RSA -keysize 4096 -validity 10000 \
  -storetype PKCS12 -dname "CN=Overlayrics, O=Matheotaku4"
base64 -w0 overlayrics.jks   # à coller dans ANDROID_KEYSTORE_BASE64
```

Les mêmes valeurs peuvent être fournies localement via `android/keystore.properties` (`storeFile`, `storePassword`, `keyAlias`, `keyPassword`, fichier ignoré par git) ou les variables `OVERLAYRICS_KEYSTORE`, `OVERLAYRICS_KEYSTORE_PASSWORD`, `OVERLAYRICS_KEY_ALIAS`, `OVERLAYRICS_KEY_PASSWORD` ; sans clé, `assembleRelease` produit un APK non signé. Pour la 1.0, ces fichiers sont `android/overlayrics-release.jks`, `android/keystore.properties` et `android/keystore.b64` (tous ignorés par git).

Publication :

```bash
git tag android-v1.0.0
git push origin android-v1.0.0                # tag -> release
# ou, comme pour le bureau : git push origin HEAD:android-v1.0.0
#   (la branche est supprimée automatiquement après la publication)
```

La release publiée est ici : [github.com/Matheotaku4/Overlayrics/releases/tag/android-v1.0.0](https://github.com/Matheotaku4/Overlayrics/releases/tag/android-v1.0.0). Pour vérifier une release (APK, AAB + `SHA256SUMS`) : télécharger les trois fichiers, lancer `sha256sum -c SHA256SUMS`, comparer l'empreinte du certificat (voir ci-dessus) et installer l'APK sur un appareil (section 7).

### Option B — F-Droid

Les métadonnées de fiche sont dans `fastlane/metadata/android/fr-FR/` et `en-US/` (titre, description courte, description complète). F-Droid compile depuis les sources (`android/`, Gradle 8.11.1, JDK 17, SDK 35) et signe lui-même l'APK ; le build ne nécessite donc aucune clé. Points à anticiper dans la demande : les autorisations `SYSTEM_ALERT_WINDOW` et l'accès aux notifications sont expliquées dans la fiche, et le réseau se limite à LRCLIB et lrc.red. Aucune image de capture n'est fournie (pas d'appareil pour les prendre) : l'icône est reprise de l'APK.

### Option C — Google Play

`./gradlew bundleRelease` produit l'Android App Bundle (`android/app/build/outputs/bundle/release/app-release.aab`), signé si la clé est configurée. La publication Play demande un compte Play Console, une fiche et la politique de confidentialité ; rien n'est configuré dans le dépôt.

### À chaque nouvelle version

Incrémenter `versionCode` et `versionName` dans `android/app/build.gradle.kts`, créer `docs/RELEASE_NOTES_ANDROID_v<version>.md`, puis pousser le tag (ou la branche) `android-v<version>`. Pour F-Droid, ajouter une entrée de version dans `fastlane/metadata/android/*/changelogs/<versionCode>.txt`.

---

## 9. Suite après la 1.0

- Embarquer le moteur Braccato (`braccato-core-rs`, `wgpu`/Vulkan via JNI et `ANativeWindow`) pour un rendu identique au bureau.
- Analyser le TTML de lrc.red, ajouter le Panneau latéral (pochette, titre, artiste), le choix manuel des paroles et les autres fournisseurs.
- Apprentissage du décalage par sortie Bluetooth, comme le bureau.
- Retours d'usage réels sur la batterie et la compatibilité des lecteurs.
