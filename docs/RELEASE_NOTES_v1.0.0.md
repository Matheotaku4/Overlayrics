# Overlayrics 1.0.0 — bureau Linux et Android dans la même release

**Une seule release GitHub pour les deux plateformes.** La release `v1.0.0` remplace la release Android séparée `android-v1.0.0` et contient :

- `overlayrics-v1.0.0-x86_64-linux.tar.gz` — le bureau Linux (archive autonome avec binaire, README, licence, `.desktop`, service et `PKGBUILD`), comme avant ;
- `overlayrics-android-v1.0.0.apk` — l'application Android signée (`versionCode 2`, `versionName 1.0.0`, Android 8.0 ou plus récent) ;
- `overlayrics-android-v1.0.0.aab` — le paquet Android App Bundle signé avec la même clé, pour Google Play ;
- `SHA256SUMS` — un seul fichier d'empreintes couvrant les quatre fichiers, vérifiable par `sha256sum -c SHA256SUMS`.

L'empreinte SHA-256 du certificat de signature Android reste `29:DB:96:85:BC:43:CD:6F:8A:BA:B8:1C:AA:51:D4:54:8C:88:6E:07:62:1F:15:2B:EE:FC:A0:96:46:7F:EC:58` : l'APK 1.0.0 se met à jour par-dessus l'ancien sans désinstallation.

## Android : les fonctions et les animations du bureau

La version Android passe de deux styles et deux sources à la parité fonctionnelle avec le bureau, avec le même modèle d'animation Better Lyrics.

**Limites connues** (écarts restants, détaillés dans [docs/ANDROID.md](ANDROID.md) §1) : le moteur Rust Braccato n'est pas embarqué (rendu Kotlin/Canvas avec les mêmes constantes, formules et géométrie logique, donc de petits écarts de flou et d'arrondis de police) ; le « décalage automatique » est l'apprentissage par lecteur et non la latence de sortie PipeWire/Bluetooth ; pas de mises à jour intégrées (release GitHub, F-Droid ou Google Play) ; pas de réordonnancement bidi complet pour l'arabe et l'hébreu (le CJK est pris en charge).

### Animations Better Lyrics

Le modèle d'animation du bureau (`site/app.js` / Braccato, thème Better Lyrics) est porté sur Android avec **les mêmes constantes et les mêmes formules** (`overlay/Motion.kt`, testé sur JVM) et dessiné en Canvas dans l'overlay, à l'échelle exacte du bureau (largeurs logiques 920 Karaoké / 760 Défilement / 660 Panneau, texte 44 px, interligne 1,25, marges 36 / 72, rayon 22, contour 1,5) :

- **balayage doux par mot et par syllabe** (bord 10 %, durée 1,6 × le mot, dégradé souple) au lieu d'une coupure nette ;
- **halo blanc** du mot chanté (rayon 0,8 rem → 0, alpha 50 %, sur max(1,2 s, 1,2 × durée)) ;
- **oscillation du mot actif** (translation 0,05 em, échelle X 1,025, 1 s) et **vague de lettres** en cascade (0,9 s, soulèvement 6 %, retombée 5 %, note longue > 1,5 s grossie × 1,08) ;
- **focus des lignes voisines** : opacités 1 / 0,9 / 0,73 / 0,48 / 0,25 (1 / 0,78 / 0,45 / 0,21 pour les lignes chantées), flou (référence 40 px, max 6,25 px), échelle 0,95 ↔ 1 en 166 ms, transitions 360 ms ;
- **défilement chronométré par ligne** : horloge = position + 500 ms, commit au début de la nouvelle ligne de tête, ≈ 825 ms pour la ligne active et étagement différentiel des lignes voisines (`planLineScroll` + `ScrollCurves`), ease `cubic-bezier(0.86, 0, 0.2, 1)`, cible à 37 % de la zone (40 % en Panneau), 0,54 s d'anticipation, seuil de fin 500 ms, bande morte 2 px ; **fondu de sortie 500 ms** du surlignage de la ligne précédente ;
- **scène Karaoké** : translation 380 ms (`cubic-bezier(0.2, 0, 0, 1)`), fondu entrant 300 ms + 70 ms, sortie 220 ms, ligne suivante à 0,6 em, 0,32 em de marge de scène ;
- **points instrumentaux** : trois points pulsants (période 1100 ms, échelle 0,72 à 1,10, décalage 0,55 rad) pendant les silences d'au moins 2 à 60 s (6 s par défaut) ;
- **états vides animés** : « En attente de musique… », « Lancez une lecture pour afficher les paroles », « Lecture en pause », « Recherche des paroles… », « Aucune parole trouvée », « Paroles indisponibles pour le moment » ;
- **mouvement réduit** : tout devient instantané, points fixes ;
- **limite d'images** réglable de 5 à 144 i/s (60 par défaut) ; aucune image demandée hors lecture ou transition.

### Trois styles, préréglages et réglages complets

- **Karaoké**, **Défilement** et **Panneau latéral** (pochette, titre, artiste, paroles, crédit).
- **Dix positions** : 9 préréglages (haut / milieu / bas × gauche / centre / droite) et position personnalisée ; marges réglables.
- **Huit préréglages** identiques au bureau : Better Lyrics (par défaut), Petit / Normal / Grand, Normale / Légère / Sans fond, Minimal (jeu).
- Réglages : taille du texte (12 à 120 px, 44 par défaut), police (sans-serif, serif, monospace, condensée, medium), interligne, opacité de l'overlay, fond activable et son opacité, arrondi, contour activable et épaisseur, pochette, titre et artiste, crédit, notes pendant les silences et seuil, masquer en pause, **masquer sans paroles**, décalage automatique (apprentissage par lecteur), décalage global, décalage par morceau, mouvement réduit, limite d'images, lecteur préféré.
- **Mode édition tactile** : glisser pour déplacer, poignée en bas à droite pour redimensionner, pincer pour la taille du texte ; bandeau d'aide, anneau et poignée comme sur le bureau ; notification avec action **Édition / Terminer l'édition** en plus de **Paroles** et **Masquer**.
- **Aperçu animé** dans les réglages, à la taille réelle du style.

### Cinq sources de paroles, TTML et KPoe

- **Better Lyrics API** (TTML syllabique, clé `X-API-Key` facultative), **Unison** (TTML / LRC / texte, crédit et contributeur), **LRCLIB**, **YouLyPlus** (LyricsPlus, KPoe mot à mot, miroirs), **lrc.red** (TTML prioritaire puis LRC enrichi, crédit obligatoire).
- Activation et ordre des sources configurables ; le meilleur résultat est choisi par précision de synchronisation (syllabes > mots > lignes > texte), puis score de correspondance, puis priorité.
- **Analyse TTML** complète (syllabes, mots, lignes, rôles `x-bg` / chœurs, agents et duos, RTL, durées, codes temporels) et **KPoe** (syllabus fusionnés en mots, chœurs, agents).
- **Duos** : le chanteur secondaire est aligné à droite ; les chœurs s'affichent en plus petit entre parenthèses.
- **Choix manuel** : recherche sur toutes les sources activées, candidats avec source, synchronisation, format et aperçu, sélection mémorisée ; **import de fichier** LRC, LRC enrichi, TTML ou texte ; option **Pas de paroles** ; retour à la recherche automatique.
- **Pochettes** : lecteur (octets ou URI de la MediaSession), sinon iTunes Search API (`600x600bb`), sinon MusicBrainz + Cover Art Archive ; cache disque par morceau.
- **Décalage appris par lecteur** (mêmes règles que le bureau) : chaque changement manuel du décalage global pendant un morceau est retenu comme échantillon pour le lecteur courant ; médiane des 3 à 5 derniers morceaux, cohérence ±150 ms, seuil 10 ms, plafond ±500 ms, retrait de l'échantillon quand un décalage par morceau est posé, application au morceau suivant (la valeur apprise remplace le décalage global), bouton « Oublier » par lecteur.
- **Lecteur préféré** configurable parmi les lecteurs actifs.
- Cache des paroles (automatique et manuel) vidable depuis les réglages.

### Bureau Linux

Le bureau passe en 1.0.0 sans changement fonctionnel par rapport à 0.9.1 ; il est construit, testé et publié avec Android par le même workflow.

## Publication

Le workflow `.github/workflows/release.yml` déclenche la release sur un tag `v*` ou une branche `vX.Y.Z` :

1. `linux` vérifie la version de `Cargo.toml`, teste et construit le binaire, fabrique `overlayrics-vX.Y.Z-x86_64-linux.tar.gz` ;
2. `android` vérifie `versionName`, teste, construit l'APK et l'AAB signés (clé des secrets GitHub), contrôle `apksigner` / `aapt2` / `keytool` et nomme `overlayrics-android-vX.Y.Z.apk` et `.aab` ;
3. `publish` assemble les deux artefacts, un seul `SHA256SUMS`, publie la release `vX.Y.Z`, supprime l'ancienne release et le tag `android-v1.0.0`, puis supprime la branche de version.

Le workflow `.github/workflows/android.yml` devient la CI Android seule (tests, APK debug, APK/AAB release en artefacts) et ne publie plus de release séparée.

## Vérifications faites et limites

- Côté Android : **188 tests JVM, 0 échec** (fournisseurs, dépôt, TTML, formats, cinématique Better Lyrics, `LyricsDoc`, cache, apprentissage du décalage, géométrie, préréglages, pochettes, lecteur préféré…) ; `testDebugUnitTest`, `assembleDebug`, `assembleRelease` et `bundleRelease` réussis avec la clé de release ; `apksigner verify` (certificat `CN=Overlayrics, O=Matheotaku4`, SHA-256 `29:DB:…:EC:58`), `aapt2 dump badging` (`io.github.matheotaku4.overlayrics`, `versionCode 2`, `versionName 1.0.0`, `minSdk 26`, `targetSdk 35`), `keytool -printcert -jarfile` sur l'AAB.
- Côté bureau : le code Rust n'a pas changé pour la 1.0.0 ; le workflow vérifie la version et lance `cargo test --workspace --locked` avant de construire l'archive.
- **Non vérifié** : exécution réelle sur un appareil ou un émulateur Android (aucun appareil dans la machine de développement) — voir la liste de contrôle dans [docs/ANDROID.md](ANDROID.md) §7 ; la release GitHub elle-même est vérifiée après publication (assets, `SHA256SUMS`, signatures).
