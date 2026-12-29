# Overlayrics Android 1.0.0 — architecture, vérifications et publication

Overlayrics Android est l'application native Android des paroles synchronisées en surimpression : les paroles du morceau joué par le téléphone s'affichent au-dessus de toutes les applications, sans voler le focus ni intercepter les touches. Le projet vit dans [`android/`](../android).

**Depuis la 1.0.0, Android est publié dans la même release que le bureau Linux** : la release GitHub [`v1.0.0`](https://github.com/Matheotaku4/Overlayrics/releases/tag/v1.0.0) contient `overlayrics-v1.0.0-x86_64-linux.tar.gz`, `overlayrics-android-v1.0.0.apk`, `overlayrics-android-v1.0.0.aab` et un seul `SHA256SUMS`. La version Android reprend **les fonctions et les animations du bureau** (portage Kotlin/Canvas du modèle Better Lyrics, constantes et formules identiques ; limites précises au §1 et au §5). L'ancienne release séparée `android-v1.0.0` est supprimée automatiquement par le workflow de publication.

Ce document décrit l'architecture, les fonctions, les animations, les autorisations, ce qui a été vérifié dans la machine de développement et comment publier.

---

## 1. Choix et périmètre

- **Kotlin natif** : Jetpack Compose pour l'écran de réglages, vue `Canvas` personnalisée pour l'overlay. Pas de webview, pas de compte, pas de publicité, pas de télémétrie.
- **`minSdk 26`** (Android 8.0, date de `TYPE_APPLICATION_OVERLAY`), **`compileSdk`/`targetSdk 35`** (Android 15).
- **Parité fonctionnelle avec le bureau** :
  - trois styles : **Karaoké**, **Défilement**, **Panneau latéral** (pochette, titre, artiste, paroles, crédit) ;
  - **animations Better Lyrics** portées de `site/app.js` avec les mêmes constantes et formules : balayage doux par mot et par syllabe, halo, oscillation, vague de lettres, focus des lignes voisines (opacité, flou, échelle), défilement chronométré et ciblé, scène Karaoké, points instrumentaux, fondus, états vides ; mouvement réduit ; limite d'images ;
  - **cinq sources** : Better Lyrics API (TTML syllabique, clé facultative), Unison (TTML/LRC/texte, crédit et contributeur), LRCLIB, YouLyPlus (KPoe mot à mot, miroirs), lrc.red (TTML puis LRC enrichi, crédit obligatoire) ; activation et ordre configurables, choix par précision de synchronisation puis score puis priorité ;
  - **TTML** complet (syllabes, mots, lignes, chœurs `x-bg`, agents, duos, RTL) et **KPoe** (YouLyPlus) ;
  - **choix manuel** (recherche multi-sources, candidats avec aperçu, sélection mémorisée, import LRC/LRC enrichi/TTML/texte, « pas de paroles », retour à la recherche automatique) ;
  - **pochettes** : lecteur (octets ou URI de la MediaSession), sinon iTunes (`600x600bb`), sinon MusicBrainz + Cover Art Archive ; cache disque ;
  - **préréglages** identiques au bureau (8 : Better Lyrics, Petit/Normal/Grand, Normale/Légère/Sans fond, Minimal) ; **10 positions** (9 préréglages + personnalisée) ; tous les réglages d'apparence (dont la police : sans-serif, serif, monospace, condensée, medium), de silence, de pause, de lecteur ;
  - **mode édition tactile** (glisser, poignée de redimensionnement, pincer pour la taille) ;
  - **décalage appris par lecteur** (mêmes règles que le bureau), **lecteur préféré**, **masquer sans paroles**, décalage global et décalage par morceau (±50 ms).
- **Limites assumées** (écarts restants avec le bureau) :
  - le moteur Rust Braccato (`wgpu`/WGSL) n'est pas embarqué ; le rendu est fait en Kotlin/Canvas avec les mêmes constantes, formules et géométrie logique (largeurs 920 / 760 / 660, texte 44 px, marges 36 / 72, rayon 22, contour 1,5) mis à l'échelle de la largeur de la fenêtre, d'où de petits écarts de rendu (flou, arrondis de police) par rapport à Braccato ;
  - **décalage automatique** : Android n'utilise pas la latence de sortie PipeWire/Bluetooth ; l'option « Décalage automatique » correspond à l'**apprentissage par lecteur** (médiane des derniers morceaux) ;
  - **pas de mises à jour intégrées** : les nouvelles versions arrivent par la release GitHub, F-Droid ou Google Play ;
  - **RTL/bidi** : les marques RTL du TTML sont lues, mais le dessin mot à mot ne fait pas de réordonnancement bidi complet (arabe, hébreu) ; le CJK est dessiné sans problème ;
  - l'état « Lecture en pause » n'apparaît que sans paroles affichables ; avec des paroles, celles-ci restent figées sur la dernière position (ou l'overlay est masqué si « Masquer en pause » est actif).

---

## 2. Vue d'ensemble

```text
┌──────────────────────── Android ────────────────────────────┐
│  Application (OverlayricsApp)                              │
│    SettingsStore (SharedPreferences → StateFlow)           │
│    LyricsRepository (cache + 5 sources + choix manuel)     │
│                                                        │
│  MainActivity + Compose (ui/)                          │
│    overlay, paroles (recherche/import/choix),          │
│    synchronisation, sources, lecteur préféré,          │
│    apparence, aperçu animé                             │
│                                                        │
│  OverlayService (premier plan, specialUse)             │
│    ├── MediaSessionMonitor ◄── MediaListenerService    │
│    ├── PlaybackClock (horloge monotone extrapolée)     │
│    ├── LyricsRepository + CoverRepository (IO)         │
│    ├── SettingsStore (décalages appris, choix manuels) │
│    ├── LyricsView (Canvas + Choreographer, Better Lyrics)│
│    ├── OverlayWindow (TYPE_APPLICATION_OVERLAY)        │
│    └── OverlayNotifications (Édition / Paroles / Masquer)│
└─────────────────────────────────────────────────────────┘
```

Arborescence de `android/app/src/main/java/io/github/matheotaku4/overlayrics/` :

| Fichier | Rôle |
| --- | --- |
| `OverlayricsApp.kt` | Objets partagés : `SettingsStore`, `LyricsRepository`, client HTTP, User-Agent. |
| `MainActivity.kt` | Écran unique Compose (thème encre / blanc cassé du site). |
| `data/OverlaySettings.kt` | Réglages complets, bornes (`clamped()`), styles, positions, `Preset`, `SourceSettings`, `ManualChoice`. |
| `data/SettingsStore.kt` | Persistance (réglages, sources, choix manuels, décalages par morceau et appris), migration de l'ancienne taille en sp (× 2), `StateFlow`. |
| `data/TrackOffsets.kt`, `data/ManualChoices.kt`, `data/OffsetLearning.kt` | Décalages par morceau (200 max), choix manuels (500 max), apprentissage par lecteur (médiane 3–5 morceaux, ±150 ms, seuil 10 ms, plafond ±500 ms). |
| `data/CoverRepository.kt` | Pochettes : lecteur → iTunes → MusicBrainz/Cover Art Archive, cache disque par morceau. |
| `media/MediaListenerService.kt` | `NotificationListenerService` : autorisation nécessaire à `MediaSessionManager`. |
| `media/MediaSessionMonitor.kt` | Sessions média actives → `NowPlaying` (lecteur, pochette, URI d'art), liste des lecteurs actifs, reprise après refus. |
| `media/SessionPicker.kt` | Règle de choix de session (lecteur préféré, sinon celle qui joue, sinon déjà suivie, sinon première avec métadonnées), pure et testée. |
| `media/PlaybackClock.kt` | Horloge de lecture monotone, extrapolée et recalée. |
| `lyrics/LyricsDoc.kt` | Modèle : `SyncLevel` (PLAIN/LINE/WORD/SYLLABLE), `LyricsFormat`, `LyricPart`, `LyricWord` (fragments), `LyricLine` (chœurs, agent, chanteur, instrumental), `SourceCredit`, `LyricsDoc` (`refreshed()`, `creditText()`, `preview()`, `instrumentalGaps()`, duos). |
| `lyrics/LrcParser.kt`, `lyrics/TtmlParser.kt`, `lyrics/Formats.kt` | LRC / LRC enrichi / texte, TTML (port de `crates/core/src/parse/ttml.rs`), formats et import de fichier. |
| `lyrics/TextMatch.kt` | Nettoyage titre/artiste, similarité, score, clés de cache. |
| `lyrics/LyricsCache.kt` | Sérialisation JSON du cache (crédit structuré, fragments, compatibilité ancien crédit texte). |
| `lyrics/LyricsRepository.kt` | Cache auto, cache manuel (`manual/<clé>.json`), cinq sources dans l'ordre configuré, choix par synchronisation/score/priorité, recherche, récupération d'un candidat, import, vidage. |
| `lyrics/providers/*` | `LrclibProvider`, `LrcredProvider` (TTML puis LRC), `BetterLyricsProvider`, `UnisonProvider`, `LyricsPlusProvider` (KPoe), interfaces `LyricsProvider` / `FetchRef` / `LyricsCandidate`. |
| `overlay/Motion.kt` | `BetterLyricsMotion` : portage fidèle de `site/app.js` (`cubic-bezier`, focus, balayage, halo, oscillation, vague de lettres, `planLetterWave`, points, durées et plan de défilement, `computeScrollDecision`, `ScrollCurves`, `Transition`, `FocusTransition`) ; `ScrollController`/`Pulse` conservés pour les tests hérités. |
| `overlay/LyricsView.kt` | Rendu Canvas en px logiques : fond, 3 styles, texte mot/syllabe avec contour 8 copies, balayage dégradé, halo, oscillation, vague, flou/échelle/opacité de focus, défilement chronométré, scène Karaoké, points, crédit, Panneau (pochette, titre, artiste), états vides, chrome et gestes du mode édition. |
| `overlay/BlLayout.kt` | Mise en page (retour à la ligne, interligne, lignes de base) en px logiques. |
| `overlay/OverlayService.kt` | Orchestration : lecteur → contexte (lecteur/morceau, décalage appris) → paroles (choix manuel/cache/sources) → pochette → horloge → vue ; actions Démarrer / Arrêter / Réessayer / Recharger / Édition. |
| `overlay/OverlayWindow.kt` | Fenêtre système : taille, position (10 positions + personnalisée), drapeaux tactiles selon le mode édition. |
| `overlay/OverlayNotifications.kt` | Notification : **Édition / Terminer l'édition**, **Paroles**, **Masquer**. |
| `overlay/OverlayMetrics.kt`, `OverlayGeometry.kt` | Proportions du style (920×200, 760×440, 660×580), largeur `min(écran − 24 dp, 640 dp)` ou taille personnalisée ; positions, marges à l'échelle, fractions personnalisées. |
| `overlay/DisplayList.kt` | Liste affichée (lignes + silences instrumentaux) et index actif. |
| `overlay/OverlayState.kt` | État partagé service ↔ activité (`StateFlow`) : service, morceau, paroles, lecteurs, lecteur suivi. |
| `ui/` | Thème Compose, écran de réglages complet, permissions, paroles de démo (syllabes, duo, chœur, crédit). |
| `util/Http.kt` | `HttpURLConnection` (texte et binaire), User-Agent identifiable, une reprise sur `429`. |

---

## 3. Lecture des médias

1. L'utilisateur accorde **Accès aux notifications** à Overlayrics. Android exige ce service (`MediaListenerService`, protégé par `BIND_NOTIFICATION_LISTENER_SERVICE`) pour autoriser `MediaSessionManager.getActiveSessions()`. Le service **ne lit ni n'archive aucune notification**.
2. `MediaSessionMonitor` s'enregistre auprès de `MediaSessionManager` et pose un `MediaController.Callback` sur chaque session active.
3. Choix de la session (`SessionPicker`) : le **lecteur préféré** s'il expose un morceau (et qu'aucun autre ne joue, ou qu'il joue lui-même), sinon celle qui joue, sinon celle déjà suivie, sinon la première avec un titre ou un artiste. La liste des lecteurs actifs (nom de l'application, en lecture, suivi) est exposée aux réglages.
4. Position : estimée à l'heure d'émission (`position + (elapsedRealtime − lastPositionUpdateTime) × playbackSpeed`, bornée à la durée), puis extrapolée par `PlaybackClock` ; recalage sur changement de lecture, de vitesse ou saut > 150 ms ; pause figée ; jamais négative ni au-delà de la durée.
5. Un changement de `title`/`artist`/`album`/`durée` identifie un nouveau morceau : horloge remise à zéro, contexte lecteur/morceau mis à jour (application de la valeur apprise), décalage par morceau relu, cache puis réseau, pochette.
6. La pochette du lecteur est lue dans les métadonnées (bitmap compressé en octets) ou via son URI (`content://`, `file://`, `http(s)`).
7. Sans session avec morceau, `onNowPlaying(null)` est émis : état « En attente de musique… », fenêtre transparente. Sans accès aux notifications, l'enregistrement échoue proprement (`SecurityException`) et est retenté toutes les 2 s.

Aucun fichier audio n'est lu : Overlayrics n'a besoin ni de stockage audio, ni du micro, ni de la position.

---

## 4. Paroles, synchronisation et décalages

### Sources (dans l'ordre configuré)

1. **Better Lyrics API** : `GET https://api.betterlyrics.org/getLyrics?s=&a=&al=&d=` avec `X-API-Key` si une clé est saisie (401 → message clair, les autres sources prennent le relais) ; réponse TTML analysée par `TtmlParser`.
2. **Unison** : `GET https://unison.betterlyrics.org/lyrics?song=&artist=&album=&duration=` (ou `?v=`, `/lyrics/{id}`), enveloppe `{success, data, error, code, hint}`, `search` pour le choix manuel ; TTML rétrogradé en ligne si `syncType` vaut `linesync` ; crédit `Lyrics from Unison · submitted by <contributeur>` (page du morceau et profil du contributeur) toujours affiché.
3. **LRCLIB** (`https://lrclib.net`, sans clé) : `/api/get` par signature si la durée est valide, sinon `/api/search` (20 premiers) ; seuils de correspondance du bureau (titre ≥ 0,6, artiste ≥ 0,34 ou vide, durée ±10 s) ; instrumental seul conservé.
4. **YouLyPlus / LyricsPlus** : miroirs essayés dans l'ordre avec mémorisation du dernier valide, `/v2/lyrics/get`, `/v1/songlist/search` ; KPoe converti (syllabus fusionnés en mots à fragments datés, chœurs, agents, durée chaîne ou nombre) ; crédit `Lyrics from YouLyPlus` toujours affiché.
5. **lrc.red** : `/search.json?q=` (20 résultats, ISRC valides), `/s/{ISRC}.json`, `files.ttml` (TTML prioritaire) puis `files.lrc` (LRC enrichi) ; seules les URL `https://lrc.red/` sont contactées, en-tête `X-Client-ID: Overlayrics/<version> (Android; …)` ; crédit `Lyrics from lrc.red` toujours affiché ; 429 → « débit limité par lrc.red », 5xx → « lrc.red indisponible ».

Toutes les requêtes portent un `User-Agent` identifiable, des délais courts (6 s / 8 s) et une seule reprise après `429` (`Retry-After` plafonné à 5 s).

### Choix du résultat

Pour chaque source activée, la recherche automatique n'est retenue que si le morceau correspond (`TextMatch.matchScore` valide). Le meilleur est choisi par **précision de synchronisation** (syllabes > mots > lignes > texte), puis **score** de correspondance, puis **ordre de priorité** des sources. Une erreur réseau sur une source n'empêche pas d'essayer les suivantes ; si aucune n'aboutit et qu'une erreur a été relevée, elle est affichée (sinon « Aucune parole trouvée »).

### Choix manuel et import

- **Recherche** sur toutes les sources activées depuis l'écran « Paroles », candidats triés par score puis synchronisation, avec source, niveau, format et aperçu ; toucher un candidat le récupère et le mémorise (`manual/<clé>.json` + choix `manual`).
- **Importer un fichier** (LRC, LRC enrichi, TTML, texte) via le sélecteur système (2 Mo max), analyse par `Formats.detectAndParse`, source « Fichier local », mémorisé.
- **Pas de paroles** : choice `none`, le morceau n'affiche plus de paroles.
- **Paroles auto** : efface le choix manuel et relance la recherche automatique.
- Le service relit le choix à chaque morceau et applique les changements immédiatement (`ACTION_RELOAD`).

### Cache

`cacheDir/lyrics/<trackKey>.json` (auto) et `cacheDir/lyrics/manual/<trackKey>.json` (choix manuel / import) ; `trackKey` reprend la recette du bureau (titre et artiste nettoyés, album, tranche de durée de 2 s, FNV-1a 64 bits). Écriture atomique, relecture silencieuse si corrompu, « Vider le cache des paroles » supprime les deux dossiers et renvoie le nombre de fichiers supprimés. `cacheDir/covers/<trackKey>.cover` pour les pochettes.

### Décalages

- **Global** : `settings.offsetMs`, −10 000 à +10 000 ms par pas de 50 ms.
- **Par morceau** : mémorisé sous `normalize(cleanTitle)|normalize(cleanArtist)` (200 entrées max), bouton « Effacer ».
- **Appris par lecteur** (`OffsetLearning`, mêmes règles que `crates/core/src/cache.rs`) : chaque changement manuel du décalage global pendant un morceau (sans décalage par morceau) est retenu comme échantillon du morceau pour le lecteur courant (paquet de la session média) ; un nouveau changement remplace l'échantillon ; 3 à 5 derniers morceaux distincts ; médiane retenue si au moins 3 échantillons sont à ±150 ms ; médiane < 10 ms ramenée à 0 ; plafond ±500 ms. Au début d'un morceau ou au changement de lecteur, la valeur apprise **remplace** le décalage global (jamais ajoutée). Poser un décalage par morceau retire l'échantillon du morceau. Bouton « Oublier » par lecteur ; 3 morceaux requis.
- Position des paroles = position de lecture + décalage global + décalage du morceau. Un décalage **positif avance** les paroles.

### Silences instrumentaux

`DisplayList` reproduit `instrumental_gaps` du bureau : pour des paroles synchronisées, un silence d'au moins `instrumentalGapMs` (2 000 à 60 000 ms, 6 000 par défaut ; intro, interlude, outro jusqu'à la durée connue) devient un élément `NoteItem` affiché en **trois points pulsants** (période 1100 ms, échelle 0,72–1,10, décalage 0,55 rad, figés en mouvement réduit). Un morceau instrumental seul n'affiche que les points si l'option est active.

---

## 5. Overlay et rendu

### Service et fenêtre

`OverlayService` est un service au premier plan (`foregroundServiceType="specialUse"`, sous-type « Lyrics overlay over other apps ») ; la fenêtre est gérée par `OverlayWindow`, la notification par `OverlayNotifications` :

- notification « Paroles en surimpression » (importance faible) : morceau en cours, action **Édition / Terminer l'édition** (`ACTION_TOGGLE_EDIT`), action **Paroles** (ouvre l'application), action **Masquer** (arrête le service) ;
- fenêtre `TYPE_APPLICATION_OVERLAY`, format `TRANSLUCENT`, gravité `TOP|START` : hors mode édition `FLAG_NOT_FOCUSABLE | FLAG_NOT_TOUCHABLE` (aucun focus, aucun toucher, aucun clic bloqué) ; en mode édition `FLAG_NOT_FOCUSABLE` seul, la fenêtre devient tactile ;
- largeur par défaut `min(largeur d'écran − 24 dp, 640 dp)` (ou largeur personnalisée en dp) ; hauteur aux **proportions du style** (920×200 Karaoké, 760×440 Défilement, 660×580 Panneau) ou hauteur personnalisée ;
- **positions** : 9 préréglages (haut / milieu / bas × gauche / centre / droite) avec marges 36 / 72 px logiques à l'échelle de la fenêtre, ou **personnalisée** en fractions de l'espace libre ;
- **mode édition** : anneau accent, poignée en bas à droite, bandeau « Mode édition · glisser : déplacer · coins : redimensionner · pincer : taille » ; glisser déplace (position personnalisée), la poignée redimensionne (largeur et hauteur en dp), le pincement change la taille du texte ; le bouton « Taille de fenêtre par défaut » réinitialise la taille ;
- **masquer en pause** (lecture en pause) et **masquer sans paroles** (aucune parole chargée ou trouvée) : la vue ne dessine rien et ne demande aucune image ;
- si l'autorisation d'affichage par-dessus les autres applications a été retirée, le service s'arrête proprement ; `START_STICKY` le relance si le système tue le processus ;
- « Réessayer la recherche de paroles » (erreur ou introuvable) relance la recherche (`ACTION_RETRY`, efface un choix « pas de paroles »).

Tout l'état (lecteur, paroles, réglages, animations) vit sur le **fil principal** : les callbacks `MediaController` sont postés avec le `Handler` principal, les retours réseau reviennent par `Dispatchers.Main`, `Choreographer` s'exécute sur le fil principal.

### Rendu et animations Better Lyrics

`LyricsView` dessine en **pixels logiques du bureau** (largeur 920 / 760 / 660, hauteur du style, texte 44 px, interligne 1,25) puis met toute la scène à l'échelle `largeurFenêtre / largeurDéfautStyle` : les proportions sont identiques à celles du bureau. Le modèle d'animation est `BetterLyricsMotion` (portage de `site/app.js`, constantes et formules identiques) :

- **Balayage doux par mot** : bords `e0` / `e1` (−0,2 → 1,4 et −0,1 → 1,5) sur une durée de 1,6 × le mot avec 10 % d'avance ; rendu par dégradé linéaire entre les deux bords ; premier plan blanc pur, base à 30 % de blanc. Syllabes : chaque fragment daté (TTML) a son propre balayage. Synchronisation par ligne : la ligne entière apparaît en fondu (`fadeIn` 330 ms).
- **Halo** : rayon 0,8 rem → 0 sur `max(1,2 s, 1,2 × durée)`, dégradé radial blanc, alpha 50 %.
- **Oscillation** du mot actif : translation 0,05 em, échelle X 1,025 (pic à 12,5 %, retour à 75 %), durée 1 s.
- **Vague de lettres** : fenêtres par lettre calculées par `planLetterWave` depuis la progression du balayage ; soulèvement 6 %, retombée 5 %, durée 0,9 s, crête à 40 % ; note > 1,5 s grossie × 1,08.
- **Focus des lignes** : distance à la **première ligne suivie** (`focused[0]` à l'horloge de défilement, comme la référence) → opacité 1 / 0,9 / 0,73 / 0,48 / 0,25 (avant : 1 / 0,78 / 0,45 / 0,21), flou 0 → 0,4 → 1 unité (référence 40 px, max 6,25 px), échelle 0,95 ↔ 1 (la ligne chantée garde l'échelle 1) ; transitions 360 ms (`ease-in-out`) pour opacité et flou, 166 ms (`ease`) pour l'échelle ; en Panneau, pas de flou et opacité minimale 42 %.
- **Défilement chronométré** (Défilement et Panneau) : horloge de défilement = position + **500 ms** (`SCROLL_TIMING_OFFSET_MS`) ; cible calculée par `computeScrollDecision` (ligne active à 37 % de la zone, 40 % en Panneau, en tenant compte des lignes chantées et de l'ancrage, anticipation 540 ms, seuil de fin 500 ms), **commit quand l'horloge atteint le début de la nouvelle ligne de tête** ; chaque ligne visible reçoit sa courbe additive (`planLineScroll` + `ScrollCurves`) : durée 825 ms (`750 + ln(2)·80 + 20`) pour la ligne active, plus longue pour les lignes éloignées (étagement différentiel), ease `cubic-bezier(0.86, 0, 0.2, 1)`, bande morte 2 px, saut direct si écart > 1,5 zone, saut de position ou mouvement réduit ; la ligne qui cesse d'être chantée **fond son surlignage en 500 ms** (`fadeOut`) au lieu de repasser au blanc instantanément.
- **Karaoké** : scène translatée 380 ms (`cubic-bezier(0.2, 0, 0, 1)`), fondu entrant 300 ms avec délai 70 ms, ancienne ligne sortante 220 ms en montant, écart de scène 0,32 em, ligne suivante à 0,62× et 0,6 em sous la ligne active.
- **Contour** : 8 copies noires à 60 % autour du texte, épaisseur réglable (1,5 px par défaut) ; **fond** noir translucide arrondi (rayon 22, opacité 42 % par défaut, désactivable) ; l'opacité globale (97 % par défaut) s'applique à toute la vue.
- **Panneau latéral** : pochette 190 px logiques (ou placeholder ♪), titre et artiste (ou en tête sans pochette), colonne de paroles à droite ; lignes de duo alignées à droite ; chœurs en plus petit entre parenthèses.
- **Crédit** : `Lyrics from <source>` (et contributeur Unison) toujours dessiné pour Unison, YouLyPlus et lrc.red ; « Paroles : <source> » si l'option est active.
- **États vides** : « En attente de musique… », « Lancez une lecture pour afficher les paroles », « Lecture en pause » (titre et artiste), « Recherche des paroles… », « Aucune parole trouvée », « Paroles indisponibles pour le moment » (avec le message d'erreur), et points animés pour un morceau instrumental (masqués si « Notes pendant les silences » est désactivé, y compris pour un morceau instrumental seul). Changer « Notes pendant les silences » ou « Silence minimum » reconstruit immédiatement la liste affichée, dans l'overlay comme dans l'aperçu.
- **Boucle d'images** : `Choreographer.postFrameCallback` n'est demandé que pendant la lecture ou une transition (défilement, focus, scène) ; limite d'images respectée en sautant le dessin sans arrêter les callbacks ; en pause, une seule image puis plus rien ; mouvement réduit : tout instantané (pas de balayage animé, halo, vague, oscillation, flou ni défilement), points fixes.

---

## 6. Autorisations et vie privée

| Autorisation | Pourquoi | Quand |
| --- | --- | --- |
| `INTERNET` | Chercher les paroles (Better Lyrics, Unison, LRCLIB, YouLyPlus, lrc.red) et les pochettes (iTunes, MusicBrainz, Cover Art Archive) | Toujours |
| `SYSTEM_ALERT_WINDOW` | Afficher la fenêtre d'overlay par-dessus les autres applications | Réglage système « Affichage par-dessus les autres applications » |
| Accès aux notifications (`MediaListenerService`) | Autoriser la lecture des `MediaSession` actives | Réglage système « Accès aux notifications » ; aucune notification n'est lue ni conservée |
| `POST_NOTIFICATIONS` | Afficher la notification du service au premier plan | Android 13+, demandé au premier démarrage de l'overlay |
| `FOREGROUND_SERVICE`, `FOREGROUND_SERVICE_SPECIAL_USE` | Maintenir l'overlay en vie | Déclaré au manifeste |

- Aucune position, aucun accès aux fichiers audio, aucun micro, aucun compte.
- Données locales : réglages, sources et clé Better Lyrics facultative, choix manuels, décalages par morceau et appris, cache des paroles et des pochettes.
- Réseau : requêtes de recherche des paroles et des pochettes avec le titre, l'artiste, l'album et la durée du morceau ; l'en-tête `X-Client-ID` de lrc.red identifie l'application.
- Licence : GPL-3.0-or-later, comme le bureau.

---

## 7. Vérifications faites et limites

Machine de développement : Linux x86_64 sans appareil ni émulateur Android (JDK 17 Temurin, Android SDK Platform 35, Build-Tools 35.0.0 et 34.0.0, Gradle 8.11.1, AGP 8.7.3, Kotlin 2.0.21, Compose BOM 2024.12.01).

**Vérifié :**

- `./gradlew testDebugUnitTest` : **188 tests JVM, 0 échec** — `MotionTest` (constantes et formules Better Lyrics : easings, focus et flou, balayage, fondus, halo, oscillation, vague de lettres, `planLetterWave`, points instrumentaux, durées et plan de défilement, `computeScrollDecision`, `ScrollCurves`, `Transition`, `FocusTransition`), `TtmlParserTest` (TTML syllabes/mots/lignes, chœurs `x-bg`, agents, `<br/>`, RTL, codes temporels, XML invalide), `FormatsTest` (LRC/LRC enrichi/TTML/texte, import), `ProvidersTest` (48 tests : LRCLIB, lrc.red TTML et LRC, Better Lyrics, Unison et crédit, YouLyPlus/KPoe), `LyricsRepositoryTest` (19 tests : cache, ordre et activation des sources, préférence de synchronisation, erreurs, choix manuel, import, recherche, candidat, vidage), `OverlayCoreTest` (géométrie 10 positions et marges à l'échelle, réglages et bornes, préréglages, sources, décalages par morceau, choix manuels, apprentissage du décalage, cache avec crédit structuré et fragments, compatibilité ancien crédit, `LyricsDoc` dérivé et duos, silences, métriques), `CoverRepositoryTest` (pochette lecteur, URI, iTunes `600x600bb`, MusicBrainz/Cover Art Archive, cache, refus au-delà de 12 Mo, échecs silencieux), `SessionPickerTest` (lecteur préféré, session qui joue, session suivie, métadonnées), `DisplayListTest`, `LrcParserTest`, `PlaybackClockTest`, `TextMatchTest`, `MotionTest` (anciens `ScrollController`/`Pulse` couverts dans `OverlayCoreTest`).
- `./gradlew assembleDebug` : APK debug construit.
- `./gradlew assembleRelease bundleRelease` avec la clé de release (`android/overlayrics-release.jks`) : **BUILD SUCCESSFUL** ; APK release (environ 1,17 Mo) et AAB (environ 2,79 Mo) signés (les tailles exactes varient à chaque build).
- `apksigner verify --print-certs` : schéma vérifié, certificat `CN=Overlayrics, O=Matheotaku4`, SHA-256 `29:DB:96:85:BC:43:CD:6F:8A:BA:B8:1C:AA:51:D4:54:8C:88:6E:07:62:1F:15:2B:EE:FC:A0:96:46:7F:EC:58` (même clé que l'APK 1.0.0 précédent, `versionCode 1` → mise à jour directe).
- `aapt2 dump badging` : `io.github.matheotaku4.overlayrics`, `versionCode='2'`, `versionName='1.0.0'`, `minSdkVersion 26`, `targetSdkVersion 35`, permissions attendues.
- `keytool -printcert -jarfile` sur l'AAB : signé par la même clé.
- YAML des deux workflows relu (PyYAML) et tous les blocs `run:` validés par `bash -n`.

**Workflow GitHub :** `.github/workflows/release.yml` construit le bureau Linux et Android en parallèle pour un tag ou une branche `v*`, puis `publish` assemble les deux artefacts, un `SHA256SUMS`, publie la release `vX.Y.Z`, supprime l'ancienne release et le tag `android-v1.0.0`, puis supprime la branche de version. `.github/workflows/android.yml` est la CI Android seule (push `main`, PR `android/**`, `workflow_dispatch` : tests, APK debug, APK/AAB release en artefacts).

**Non vérifié (aucun appareil ni émulateur ici) :**

- l'exécution réelle de l'application : aucun écran n'a été lancé, aucun APK n'a été installé ;
- l'overlay à l'écran : autorisation `SYSTEM_ALERT_WINDOW`, position et taille réelles de la fenêtre, rendu des animations (balayage dégradé, halo, vague de lettres, flou, défilement chronométré, scène Karaoké, points), Panneau avec pochette, rotation, changement de style ou de taille en direct ;
- le mode édition tactile (glisser, poignée, pincement) et la notification à trois actions ;
- la lecture réelle des `MediaSession` (Spotify, YouTube Music, lecteur local…), les pochettes de lecteur, la liste des lecteurs et le lecteur préféré ;
- les fournisseurs en réel depuis cette machine pour la nouvelle version (seuls les tests à faux HTTP ont tourné ; les requêtes réseau n'ont pas été relancées) ;
- l'apprentissage du décalage sur plusieurs morceaux réels, l'import de fichier via le sélecteur système, le service au premier plan (Android 13+ sans autorisation de notification, Android 15), la batterie, l'accessibilité et les polices non latines (arabe, hébreu, CJK : dessin mot à mot, pas de réordonnancement bidi complet).

**À tester sur un appareil** : installer l'APK (mise à jour par-dessus la 1.0.0 précédente), accorder les deux accès, lancer un lecteur, vérifier détection + paroles + synchro + animations des trois styles, choisir une autre source et un candidat manuel, importer un fichier `.lrc` et `.ttml`, tester « Pas de paroles » puis « Paroles auto », mode édition (déplacer, redimensionner, pincer), positions et préréglages, pochettes, décalages (global, morceau, appris, lecteur préféré), pause/saut/reprise, « Masquer en pause », « Masquer sans paroles », rotation, notification, absence de clic avalé, consommation quand la musique est en pause, lecture écran éteint puis rallumé.

---

## 8. Publication

### État actuel

- **Release unifiée** : pousser `v1.0.0` (tag ou branche) déclenche `Release` : bureau Linux + Android dans la release [`v1.0.0`](https://github.com/Matheotaku4/Overlayrics/releases/tag/v1.0.0) (« Overlayrics 1.0.0 ») avec `overlayrics-v1.0.0-x86_64-linux.tar.gz`, `overlayrics-android-v1.0.0.apk`, `overlayrics-android-v1.0.0.aab` et `SHA256SUMS` ; l'ancienne release `android-v1.0.0` et son tag sont supprimés par l'étape « Supprimer l'ancienne release Android séparée », puis la branche `v1.0.0` est supprimée.
- `versionName = "1.0.0"`, `versionCode = 2` dans [`android/app/build.gradle.kts`](../android/app/build.gradle.kts) ; `Cargo.toml` et `Cargo.lock` sont en `1.0.0`.
- Clé de signature de release : `android/overlayrics-release.jks` (RSA 4096, alias `overlayrics`, PKCS12, valide 10 000 jours), avec `android/keystore.properties` et `android/keystore.b64` (base64 pour `ANDROID_KEYSTORE_BASE64`) — fichiers ignorés par git, à sauvegarder hors du dépôt. Empreinte SHA-256 du certificat : `29:DB:96:85:BC:43:CD:6F:8A:BA:B8:1C:AA:51:D4:54:8C:88:6E:07:62:1F:15:2B:EE:FC:A0:96:46:7F:EC:58`. Les quatre secrets GitHub Actions sont configurés dans le dépôt.

### Workflow de release unifié

`.github/workflows/release.yml` (déclencheurs : push de tag `v*`, push de branche `v*`, `workflow_dispatch`) :

- **`linux`** : vérifie que le tag/la branche correspond à la version de `Cargo.toml`, `cargo test --workspace --locked`, `cargo build --release --locked -p overlayrics`, puis fabrique `overlayrics-vX.Y.Z-x86_64-linux.tar.gz` (binaire, README, licence, `.desktop`, service, PKGBUILD) et dépose l'artefact `linux-dist` ;
- **`android`** : vérifie `versionName` et exige `ANDROID_KEYSTORE_BASE64` sur `v*`, déchiffre la clé, `testDebugUnitTest`, `assembleDebug`, `assembleRelease bundleRelease`, nomme `overlayrics-android-vX.Y.Z.apk` et `.aab`, vérifie les signatures (`apksigner verify --print-certs`, `aapt2 dump badging` avec contrôle de `versionName`, `keytool -printcert -jarfile` sur l'AAB) et dépose l'artefact `android-dist` (plus, sur les autres références, `overlayrics-android-debug` et `overlayrics-android-release`) ;
- **`publish`** (si `refs/tags/v*` ou `refs/heads/v*`, après `linux` et `android`) : télécharge les deux artefacts, calcule `SHA256SUMS` sur `*.tar.gz *.apk *.aab`, utilise `docs/RELEASE_NOTES_v<version>.md` comme corps, publie la release avec `softprops/action-gh-release@v2` (tag `vX.Y.Z`, nom « Overlayrics X.Y.Z », notes générées en plus), supprime la release et le tag `android-v1.0.0` s'ils existent encore, puis supprime la branche `vX.Y.Z`.

Secrets dans GitHub (Settings → Secrets and variables → Actions) — les quatre sont configurés dans le dépôt :

| Secret | Contenu |
| --- | --- |
| `ANDROID_KEYSTORE_BASE64` | Fichier de clés PKCS12 encodé en base64 (`base64 -w0 keystore.jks`) |
| `ANDROID_KEYSTORE_PASSWORD` | Mot de passe du magasin |
| `ANDROID_KEY_ALIAS` | Alias de la clé |
| `ANDROID_KEY_PASSWORD` | Mot de passe de la clé |

Les mêmes valeurs peuvent être fournies localement via `android/keystore.properties` (`storeFile`, `storePassword`, `keyAlias`, `keyPassword`, ignoré par git) ou les variables `OVERLAYRICS_KEYSTORE`, `OVERLAYRICS_KEYSTORE_PASSWORD`, `OVERLAYRICS_KEY_ALIAS`, `OVERLAYRICS_KEY_PASSWORD` ; sans clé, `assembleRelease` produit un APK non signé.

Publication :

```bash
git push origin HEAD:v1.0.0    # branche -> release unifiée, puis branche supprimée automatiquement
# ou : git tag v1.0.0 && git push origin v1.0.0
```

Pour vérifier une release : télécharger les quatre fichiers, lancer `sha256sum -c SHA256SUMS`, contrôler la signature avec `apksigner verify --print-certs overlayrics-android-v1.0.0.apk` (empreinte ci-dessus) et installer l'APK (section 7).

### F-Droid et Google Play

- **F-Droid** : métadonnées dans `fastlane/metadata/android/fr-FR/` et `en-US/` (fiche et `changelogs/2.txt` pour le `versionCode 2`) ; F-Droid compile depuis `android/` (Gradle 8.11.1, JDK 17, SDK 35) et signe lui-même l'APK. Le réseau se limite aux cinq sources de paroles, à iTunes et à MusicBrainz/Cover Art Archive (à refléter dans la fiche si besoin).
- **Google Play** : `./gradlew bundleRelease` produit l'Android App Bundle signé (`android/app/build/outputs/bundle/release/app-release.aab`), publié avec la release. La publication Play demande un compte Play Console et une fiche ; rien n'est configuré dans le dépôt.

### À chaque nouvelle version

Mettre à jour `Cargo.toml`/`Cargo.lock` et `versionName`/`versionCode` dans `android/app/build.gradle.kts` avec la **même** version, créer `docs/RELEASE_NOTES_v<version>.md`, ajouter `fastlane/metadata/android/*/changelogs/<versionCode>.txt`, puis pousser le tag (ou la branche) `v<version>`. Un seul workflow publie les deux plateformes.

---

## 9. Suite

- Embarquer le moteur Braccato (`braccato-core-rs`, `wgpu`/Vulkan via JNI et `ANativeWindow`) pour un rendu strictement identique au bureau, si nécessaire.
- Retours d'usage réels sur la batterie, le rendu des animations (flou, halo) et la compatibilité des lecteurs.
- Couverture d'images et captures d'écran réelles pour la fiche F-Droid / Play.
