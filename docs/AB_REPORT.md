# Rapport A/B — rendu Rust contre `@braccato/core` 1.22.0

Ce rapport donne les mesures réelles obtenues dans la machine de développement
(2026-12-28, Overlayrics 0.6.0) et ce qui reste à valider sur une session KDE
Plasma 6 réelle. Le protocole est dans [`ANIMATION_REFERENCE.md`](ANIMATION_REFERENCE.md).

## Environnement

- Machine virtuelle Linux x86_64, **sans compositeur Wayland, sans D-Bus de
  session, sans GPU matériel** ; Vulkan logiciel **Mesa llvmpipe (LLVM 20.1.2,
  256 bits)**.
- Référence : `@braccato/core` **1.22.0** (commit
  `b5b9571e7d8a8d72f705a38e18c285175c30b3ed`, MIT) dans **Chrome for Testing
  159.0.8154.112** (`chrome-headless-shell`, `--headless --disable-gpu
  --disable-lcd-text --font-render-hinting=none --force-device-scale-factor=1`),
  pilote CDP Node **v24.22.1** (`tools/ab/capture.mjs`).
- Côté Rust : `target/release/overlayrics render` (wgpu, même llvmpipe),
  compilation `rustc 1.101.0`.
- Police : **Satoshi** (fichier local `tools/ab/fonts/Satoshi-Variable.woff2`,
  ignoré par Git, non redistribué), 48 px poids 700, interligne 1,333. Noto
  Sans est installée comme repli ; **aucune police hébraïque n'est présente**
  dans la VM.
- Géométrie : 760 × 440, marge 26 px (zone de 708 × 388), fond transparent,
  ratio de cible 0,37, style Défilement, sans contour, sans crédit, sans
  pochette.

## Méthode

1. **Même fixture** : `tools/ab/fixture.ttml` (11 lignes) et sa copie
   `tools/ab/fixture.js` pour le moteur DOM : première ligne mot à mot, ligne
   coupée sur deux lignes visuelles (« this line is deliberately long enough to
   wrap »), ligne hébraïque RTL (`שלום עולם`), deux chœurs avec `agent = "v2"`,
   note longue de 1600 ms (« started », 15 500–17 100 ms).
2. **Horloge scriptée côté référence** : `performance.now()`, `Date.now()` et
   `document.timeline.currentTime` renvoient le temps de parole demandé ; le
   moteur est avancé depuis 0 par pas de 20 ms, puis au timestamp exact. Toutes
   les animations WAAPI sont suivies (`Element.prototype.animate`,
   `Animation.prototype.startTime`), mises en pause et positionnées à
   `temps − début` au moment de la capture. Le `startTime` réel transmis au
   navigateur est placé très loin dans le futur (sentinelle) pour qu'aucune
   animation `fill: none` ne soit terminée puis supprimée par la chronologie
   réelle de Chrome avant la capture ; le moteur, lui, lit et écrit le temps
   scripté.
3. **Mêmes réglages de lecture** : le thème Better Lyrics décale la lecture
   (`--blyrics-richsync-timing-offset: 0.150s`,
   `--blyrics-timing-offset: 0.115s`). Overlayrics anime au temps TTML direct :
   la référence retire ces deux décalages par les options d'hôte
   `richsyncOffsetTrim` / `lineOffsetTrim`, pour que les deux côtés animent au
   même temps de parole.
4. **Focus côté hôte** : `@braccato/core` 1.22.0 ne dessine pas le focus
   (opacité, flou) ; le harnais applique en JavaScript les listes MaterialPulse
   de Better Lyrics 3.2.0.3 (opacités avant 0,78 / 0,45 / 0,21, après 0,9 /
   0,73 / 0,48 / 0,25, flou 0 / 0 / 0,4 / 1 px à 40 px, plafonné à 6,25 px,
   transitions 360 ms `ease-in-out` interruptibles), comme `FocusTrans` côté
   Rust.
5. **Rendu Rust** : `overlayrics render` avec les mêmes paramètres. Captures
   isolées : `--preroll 2500` (rejoue 2500 ms avant le timestamp par pas de
   20 ms). Vidéo : `--sequence 13000:17150:120` (pré-roulement de 3000 ms avant
   13 000 ms, 499 images à 120 fps, horodatage arrondi à la milliseconde comme
   `capture.mjs`). Côté référence, chaque timestamp isolé rejoue depuis 0
   (`--reset-each`), et la vidéo avance image par image depuis 13 000 ms.
6. **Comparaison** : chaque PNG transparent est composé sur fond `#101016`
   (`crates/render/examples/ab_diff.rs`), puis la MAE est calculée sur les trois
   canaux RVB (0–255) et le SSIM sur la luminance (fenêtres 8 × 8, pas 4,
   `C1 = (0.01·255)²`, `C2 = (0.03·255)²`) ; l'outil écrit aussi une image
   d'écart.

## Résultats — 13 timestamps

Commande : `tools/ab/run.sh --snapshots-only` (sortie `out/ab/snapshots.tsv`).
SSIM et MAE sont calculés entre l'image Rust `rust_<t>.png` et l'image de
référence `ref_<t>.png` (760 × 440).

| t (ms) | Passage | MAE / 255 | SSIM |
|---:|---|---:|---:|
| 1 560 | première ligne, balayage mot à mot, vague de lettres | 0,7675 | 0,9798 |
| 4 200 | fin de ligne, fondu de sortie, recentrage | 0,8808 | 0,9791 |
| 5 460 | ligne suivante, vague + halo | 1,2596 | 0,9595 |
| 9 000 | ligne RTL (hébreu, boîtes manquantes) | 1,9320 | 0,9474 |
| 11 300 | ligne longue courante, balayage | 1,0979 | 0,9661 |
| 12 500 | deux lignes en focus, flou voisin | 1,5442 | 0,9627 |
| 15 900 | note longue (emphase × 1,08) au milieu du mot | 2,0207 | 0,9555 |
| 16 850 | fin de note longue, focus sur la ligne suivante | 2,5110 | 0,9539 |
| 17 600 | ligne suivante chantée, milieu du défilement | 1,2782 | 0,9687 |
| 20 600 | chœurs `v2`, alignement à droite | 1,7930 | 0,9593 |
| 25 400 | ligne coupée sur deux lignes visuelles | 2,4962 | 0,9363 |
| 28 700 | ligne hébraïque RTL | 1,6171 | 0,9543 |
| 31 800 | dernière ligne, bas de contenu | 1,0956 | 0,9617 |

**Synthèse** : MAE min 0,7675, moyenne **1,5611**, max 2,5110 ;
SSIM min **0,9363**, moyenne **0,9603**, max **0,9798** (sur 13 timestamps).

## Résultats — vidéo 120 fps (13 000–17 150 ms, 499 images)

Commande : `tools/ab/run.sh --video-only` (sortie `out/ab/video/frames.tsv`,
vidéos `out/ab/video/rust.mp4` et `out/ab/video/ref.mp4` — fichiers non
versionnés). La séquence couvre la montée en échelle de la ligne, le balayage,
le halo, la vague de lettres, l'emphase de la note longue de 1600 ms et le
commit de défilement à 16 900 ms.

- **499 images** comparées (toutes les images de 13 000 à 17 150 ms).
- **MAE** : min 1,1412, moyenne **1,9528**, max 4,5420 / 255.
- **SSIM** : min **0,8721**, moyenne **0,9520**, max **0,9621**.

Répartition :

| Fenêtre | SSIM moyen | SSIM min | MAE max |
|---|---:|---:|---:|
| 13 000–13 500 | 0,9584 | 0,9466 | 2,22 |
| 13 500–14 000 | 0,9288 | **0,8721** | 4,54 |
| 14 000–14 500 | 0,9585 | 0,9518 | 1,37 |
| 14 500–15 000 | 0,9574 | 0,9563 | 1,51 |
| 15 000–15 500 | 0,9556 | 0,9544 | 1,86 |
| 15 500–16 000 | 0,9544 | 0,9541 | 2,11 |
| 16 000–16 500 | 0,9535 | 0,9530 | 2,39 |
| 16 500–17 000 | 0,9516 | 0,9438 | 2,87 |
| 17 000–17 150 | 0,9461 | 0,9396 | 2,82 |

Le minimum (**0,8721**, MAE 4,34) est à l'image 90 (13 750 ms) et la MAE
maximale (4,542) à l'image 86 (13 717 ms), pendant le premier défilement (commit
à 13 300 ms, courbe de 825 ms). Trente-cinq images sont sous 0,94 : les images
75–106 (13 625–13 883 ms) et 108–109 (13 900–13 908 ms), soit 34 images
consécutives sur environ 0,28 s, plus l'image 487 (17 058 ms, 0,9396). Hors de
cette fenêtre de 13 625 à 13 908 ms, le SSIM va de 0,9396 à 0,9621 ; au total
84 images sur 499 sont sous 0,95. Pendant la fenêtre principale, l'écart est un
**décalage vertical de 2 à 4 px** sur les lignes en mouvement : la référence
avance par images de 8,33 ms (et par pas de 20 ms pour les captures isolées)
contre des pas de 20 ms côté Rust, et l'échantillonnage de la courbe
d'accélération diffère légèrement ; l'écart se résorbe à la fin de la courbe.

## Analyse des écarts résiduels

Les images ne sont **pas identiques au pixel** ; les écarts mesurés viennent
surtout de :

1. **Rastérisation des glyphes** : Skia (Chrome) et l'atlas `cosmic-text` +
   wgpu d'Overlayrics produisent des contours et des niveaux de gris
   légèrement différents, surtout pour les grandes tailles (48 px) et les
   transformations d'échelle (0,95, 1,08, onde des lettres). C'est la cause
   principale de la MAE de fond (≈ 1–2,5 / 255) et des contours doubles dans
   les images `diff_*.png`.
2. **Ligne hébraïque** : la VM n'a aucune police hébraïque. Les deux moteurs
   dessinent donc des boîtes de glyphe manquant, mais avec des métriques et un
   rendu différents (visible vers 9 000 et 28 700 ms) ; cette ligne pèse sur
   les minima SSIM.
3. **Halo** : `drop-shadow(0 0 0.8rem …)` est approché par un flou gaussien
   séparable (σ = rayon / 2) en mode additif ; le profil exact de Skia diffère
   au bord du halo.
4. **Flou de focus** : le flou CSS (`filter: blur(0.4px | 1px)`) est calculé
   par Skia ; Overlayrics fait une passe de flou dans le shader (rayon en
   pixels de la scène), avec un noyau discret différent.
5. **Focus côté hôte** : la référence applique le focus en JavaScript (mêmes
   listes et mêmes transitions 360 ms que `FocusTrans`), pas par le moteur
   1.22.0 lui-même, qui ne fournit pas cette partie.
6. **Grille temporelle** : la référence avance par pas de 20 ms pour les
   captures isolées et par images de 8,33 ms pour la vidéo ; Rust avance par
   pas de 20 ms dans les deux cas. Les commits de défilement tombent sur des
   instants légèrement différents quand le seuil est franchi entre deux pas,
   d'où le pic transitoire de 13,7 s.
7. **Version du moteur** : le portage suit `@braccato/core` 1.22.0 (MIT),
   dernière version source ouverte disponible, et non le paquet WASM fermé
   `2.0.0-beta.39` de Better Lyrics.
8. **Décalages de lecture** : les décalages 0,150 s / 0,115 s du thème sont
   retirés côté référence (voir Méthode) ; Overlayrics n'a pas de décalage
   supplémentaire.

## Performances et budgets

- **Mesure llvmpipe** : `overlayrics render --sequence 16000:17000:120`
  (121 images 760 × 440, sans fond, sortie PNG) prend **26,78 s** sur llvmpipe,
  soit ≈ **221 ms par image** (≈ 4,5 images/s), avec écriture PNG incluse.
  Cette valeur mesure un rastériseur logiciel sur CPU partagé, **pas** un GPU :
  elle ne permet pas de conclure sur le budget 60–144 fps.
- **Budgets non mesurés** dans cette VM : aucun compositeur Wayland ni GPU
  matériel n'est disponible. La méthode de mesure sur KDE Plasma 6 (CPU/RAM via
  `ps`, fluidité par capture 120 fps et `ffprobe`, `overlayrics diagnostics`)
  est décrite dans [`TEST_KDE.md`](TEST_KDE.md#performances-et-animations-060).
- Mémoire de l'outil hors écran : un seul moteur wgpu et un atlas de glyphes
  par processus `overlayrics render` ; aucune mesure du démon n'est possible
  ici.

## Ce qui reste à valider sur une vraie session KDE Plasma 6

- Surface `wlr-layer-shell`, transparence, position, clics traversants, mode
  édition (glisser, redimensionner, molette, Échap).
- Rendu GPU réel (pilote Vulkan/EGL de la machine), fluidité 60–144 fps sans
  image sautée, CPU < 2 % d'un cœur au repos, RAM < 150 Mo, impact sur les FPS
  d'un jeu en plein écran.
- Polices système : Satoshi installée ou repli Noto Sans, CJK, hébreu/RTL ;
  rendu réel du flou de focus et du halo à l'écran.
- `overlayrics update --check` / `update` depuis une 0.5.x installée.
- Mêmes mesures A/B sur un GPU matériel (les écarts de rastérisation Skia vs
  wgpu peuvent varier selon le pilote).

## Reproduire

```bash
export LD_LIBRARY_PATH=/tmp/sysroot/root/usr/lib/x86_64-linux-gnu
export VK_ICD_FILENAMES=/tmp/sysroot/lvp_icd.json VK_DRIVER_FILES=/tmp/sysroot/lvp_icd.json
export FONTCONFIG_FILE=/tmp/sysroot/root/etc/fonts/fonts.conf
tools/ab/run.sh --snapshots-only   # grille de 13 timestamps, ~2–3 min
tools/ab/run.sh --video-only       # 499 images + MP4, ~2–4 min
```

Prérequis : `target/release/overlayrics` et
`target/release/examples/ab_diff` construits, `tools/ab/node_modules`
(`npm ci` dans `tools/ab`), Chrome/Chromium (variable `CHROME`) et
`tools/ab/fonts/Satoshi-Variable.woff2` extrait localement de Better Lyrics.
