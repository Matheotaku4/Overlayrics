# Référence d'animation Better Lyrics (Overlayrics 0.6.0)

Ce document fixe la référence portée par le module `overlayrics-core::anim` et le
rendu `overlayrics-render`. Chaque valeur du code est copiée d'une source épinglée,
avec son fichier et sa ligne. Les écarts volontaires sont listés à la fin.

## 1. Sources épinglées

| Rôle | Dépôt / paquet | Version | Commit |
|---|---|---|---|
| Extension Better Lyrics (thème par défaut, `MaterialPulse.rics`) | `github.com/better-lyrics/better-lyrics` | `3.2.0.3` (le tag `v3.2.0.3` n'existe pas ; tag `v3.2.0.3-canary`) | `76e6475addd763ec7834ba63b13d483b908a0705` |
| Moteur DOM / Web Animations (**référence portée**) | `@braccato/core`, paquet `packages/core` de `github.com/better-lyrics/braccato` | `1.22.0` | `b5b9571e7d8a8d72f705a38e18c285175c30b3ed` |

Le paquet npm `@braccato/core` `2.0.0-beta.39` est un moteur natif WebGPU/RICS
fermé (WASM) : il n'est **pas** utilisé. Le portage suit uniquement le moteur
**DOM / WAAPI de Braccato** (`packages/core` `1.22.0`) et le thème de l'extension
Better Lyrics. Les constantes des deux générations ne sont jamais mélangées :

| Effet | Moteur DOM porté (`animationConfig.ts` / `variables.css`) | Renderer natif RICS (non porté) |
|---|---|---|
| Vague de lettres | pic `translateY(-0.06em)`, settle `translateY(-0.05em)`, emphasis `scale(1.08)`, rise/fall `ease-in-out` | lift `-0.05em` / settle `-0.02em`, `× 1.11` |

Les chemins cités ci-dessous sont relatifs à la racine de `braccato`
(`packages/core/src/…`) ou de `better-lyrics` (`tooling/fixtures/themes/…`).

## 2. Constantes et formules

### 2.1 Échelle de ligne, fondus, couleurs

| Valeur | Constante Rust (`anim/constants.rs`) | Source |
|---|---|---|
| Ligne inactive `scale(0.95)`, active `1.0` | `BL_REST_SCALE`, `BL_ACTIVE_SCALE` | `styles/variables.css:150-151` ; `engine/animationConfig.ts:117-123` |
| Transition d'échelle **166 ms** `ease` (entrée et sortie) | `LINE_SCALE_MS`, `LINE_EASING` | `styles/variables.css:79-88` ; `engine/animationConfig.ts:117` ; `engine/lineAnimations.ts:41-59` |
| `transform-origin` : `left center` ; RTL, agents v2/v3 : `right center` ; agent v1000 : `center center` | `line_origin_x` (`scene.rs`) | `styles/lyrics.css:29-36, 359-375` |
| Fondu du highlight : entrée **330 ms** `ease`, sortie **500 ms** `ease` | `HIGHLIGHT_FADE_IN_MS`, `HIGHLIGHT_FADE_OUT_MS`, `HIGHLIGHT_FADE_EASING` | `styles/variables.css:90-99` ; `engine/animationConfig.ts:126-127` |
| Stagger ligne-synchro : **50 ms** par mot | `LINE_SYNCED_WORD_DELAY_MS` | `engine/wordAnimations.ts` (`LINE_SYNCED_WORD_DELAY_MS`) ; `engine/animationConfig.ts` |
| Actif : blanc α 1 ; inactif : blanc α **0.3** (`--blyrics-inactive-opacity`) | `0.3` dans `scene.rs` (`draw_line_blyrics`, `emit_*`) | `styles/variables.css:23-30` |
| Blanc pur pour texte, surlignage et halo | `Palette::better_lyrics()` | `styles/variables.css:6-30` |

### 2.2 Balayage par mot

| Valeur | Constante Rust | Source |
|---|---|---|
| Easing `linear` | `SWIPE_*` (évaluation linéaire) | `styles/variables.css:100` ; `engine/animationConfig.ts:130` |
| Bord avant `-0.2 → 1.4`, bord arrière `-0.1 → 1.5` (fractions de la largeur du mot) | `SWIPE_START_FROM`, `SWIPE_END_FROM`, `SWIPE_START_TO`, `SWIPE_END_TO` | `styles/variables.css:101-104` ; `engine/animationConfig.ts:131-134` |
| Bord doux = `1.5 − 1.4 = 0.1` (10 % de la largeur) | `SWIPE_FEATHER` | `engine/sweepPlans.ts` ; `engine/letterPlans.ts:25-35` |
| Départ du balayage **10 %** de la durée du mot avant son début | `SWIPE_LEAD_RATIO` | `engine/wordAnimations.ts:20` |
| Durée du balayage **1.6 ×** la durée du mot | `SWIPE_DURATION_RATIO` | `engine/wordAnimations.ts:21` |
| Décalage de lecture du moteur : `0.150 s` (mot à mot), `0.115 s` (ligne) ; retiré côté harnais par `richsyncOffsetTrim` / `lineOffsetTrim` | non applicable (Overlayrics utilise les temps TTML tels quels) | `styles/variables.css:32-33` ; `engine/clock.ts:99-110` |
| Masque au repos : `SWEEP_REST = 1.5` largeurs de cellule | `SWEEP_REST` | `engine/sweepPlans.ts:32` |
| RTL : le bord du masque est inversé (miroir horizontal) | `Paint::sweep` / `rtl` | `engine/contextSweep.ts`, `engine/sweepPlans.ts` |
| Mots coupés sur plusieurs lignes : une cellule de balayage par fragment | `emit_part_sweep_text` (`scene.rs`) | `engine/contextSweep.ts`, `engine/sweepPlans.ts` |

### 2.3 Halo, oscillation, vague de lettres

| Valeur | Constante Rust | Source |
|---|---|---|
| Halo blanc alpha **0.5** | `GLOW_COLOR_ALPHA` | `styles/variables.css:11-14` ; `engine/glow.ts:9-23` |
| Rayon **0.8rem → 0** sur une police de `3rem`, soit `0.8/3 em` | `GLOW_RADIUS_FROM_EM`, `GLOW_RADIUS_TO_EM` | `styles/variables.css:48, 105-106` ; `engine/glow.ts` |
| Durée `max(1.2 s, 1.2 × durée_mot)`, easing `ease` | `GLOW_MIN_MS`, `GLOW_DURATION_RATIO`, `GLOW_EASING` | `styles/variables.css:107-109` ; `engine/animationConfig.ts:138-139` |
| Wobble : `scaleX(1)` → pic `translateX(0.05em) scaleX(1.025)` (offset **0.125**) → settle `translateX(0) scaleX(1)` (**0.75**) → `scaleX(1)` ; easings `ease`, `ease-in-out`, `ease-out` ; durée 1 s | `WOBBLE_MS`, `WOBBLE_EASING`, `WOBBLE_PEAK_EASING`, `WOBBLE_PEAK_OFFSET`, `WOBBLE_SETTLE_OFFSET`, `WOBBLE_TRANSLATE_EM`, `WOBBLE_SCALE_X` | `styles/variables.css:111-120` ; `engine/animationConfig.ts:144-153` |
| Vague : pic `translateY(-0.06em)` à **40 %**, settle `translateY(-0.05em)`, emphase `scale(1.08)` (deux axes, autour du centre de chaque lettre `inline-block`) sur un mot tenu, durée **0.9 s**, rise/fall `ease-in-out`, fill forwards | `LETTER_WAVE_DURATION_MS`, `LETTER_WAVE_CREST_OFFSET`, `LETTER_LIFT_EM`, `LETTER_LIFT_SETTLE_EM`, `LETTER_WAVE_EMPHASIS`, `LETTER_WAVE_RISE_EASING`, `LETTER_WAVE_FALL_EASING` | `engine/letterPlans.ts:19, 90-110` ; `engine/animationConfig.ts:155-162` ; `engine/wordAnimations.ts:233-274` ; `styles/lyrics.css:135-137, 141-143` |
| Mot tenu (`data-long-word`) : durée > **1500 ms** | `LONG_NOTE_MS` | `inject.ts:54, 454` |
| Mots lettrés par défaut (`letterWave` actif) : le wobble s'applique au groupe-mot, la vague à chaque lettre | `wobble()`, `letter_wave()` | `inject.ts:496, 529` ; `engine/wordAnimations.ts:215, 273-283` |
| Instrumental : période des points **1100 ms** (conservé d'Overlayrics) | `INSTRUMENTAL_PERIOD_MS` | rendu Overlayrics existant |

Le halo est un `drop-shadow(0 0 r …)` CSS : rayon de flou `r` = écart-type
gaussien `r/2` (voir §4).

### 2.4 Défilement (scroll)

| Valeur | Constante Rust | Source |
|---|---|---|
| Courbe de départ `cubic-bezier(0.86, 0, 0.2, 1)`, fin `linear` | `SCROLL_EASE` | `styles/variables.css:158-161` ; `engine/lineScrollStyle.ts` |
| Commit du défilement quand l'horloge de scroll atteint le début de la ligne d'ancre (`scrollTime >= line.time`, soit 0.5 s avant le début) | `commit` (`scene.rs`) | `engine/tick.ts:167, 208` ; `engine/scrollViewport.ts:9` |
| Durée ligne active : `750 + ln(2)·80 + 20 ≈ 825,45 ms` | `SCROLL_BASE_MS`, `SCROLL_BELOW_LOG_MS`, `SCROLL_BELOW_PER_LINE_MS` | `engine/lineScrollStyle.ts:32-41` |
| Ligne au-dessus (distance `i`) : `750 + min(i, 6)·20 ms` | `SCROLL_ABOVE_PER_LINE_MS`, `SCROLL_ABOVE_MAX_LINES` | `engine/lineScrollStyle.ts:43-45` |
| Ligne en dessous (distance `i`) : `750 + ln(i+2)·80 + (i+1)·20 ms` | `SCROLL_BELOW_*` | `engine/lineScrollStyle.ts:34, 47` |
| Stagger : `staggerScale` comprime le différentiel quand les lignes sont proches ; `continuesEngineScroll` → 1 | `stagger_scale` (`anim/scroll.rs`) | `engine/lineScroll.ts:182-193` |
| Courbes **additives** par ligne, jamais un `translateY` global | `ScrollCurves`, `MotionCurve` | `engine/motionCurves.ts`, `engine/elementMotion.ts` |
| Lookahead focus **0.54 s** | `EARLY_SCROLL_CONSIDER_MS` | `engine/animationConfig.ts:8` ; `engine/tick.ts:149, 202-203` |
| Seuil de fin de ligne **0.5 s** | `LYRIC_ENDING_THRESHOLD_MS` | `engine/autoScroll.ts:20, 70-72` |
| Deadband **2 px** | `SCROLL_DEADBAND_PX` | `engine/autoScroll.ts:21, 106` |
| Préparation **120 ms** avant la ligne suivante | `SCROLL_PREPARE_LEAD_MS` | `engine/lineScroll.ts`, `engine/autoScroll.ts:122-123` |
| Avance du focus de scroll **0.5 s** (`scrollTime = lyricTime + 0.5 s`) | `SCROLL_TIMING_OFFSET_MS` | `styles/variables.css:35` ; `engine/tick.ts:131-133` |
| Ratio cible **0.37** (Défilement), **0.40** (Panneau latéral) | `SCROLL_TARGET_RATIO`, `PANEL_TARGET_RATIO` | `engine/scrollViewport.ts:9, 35-38` |
| Focus `.blyrics--active` : `focusLines(engine, scrollTime, 0.54 s)` ; une ligne reste focus jusqu'au début de la suivante ou sa fin ; la classe peut être sur deux lignes à la fois | `focused_lines`, `focus_idx` (`scene.rs`) | `engine/tick.ts:192-217` |
| Hôte : opacité/flou centrés sur la **première** ligne `.blyrics--active` ; échelle et surlignage sur la ligne réellement chantée | `focus_idx`, `active_row` (`scene.rs`) | hôte de référence (`tools/ab/reference.js`) ; `engine/lineAnimations.ts:41-63` |
| Ancre = dernière ligne en cours, sinon dernière ligne commencée, sinon première | `find_scroll_anchor` | `engine/scrollViewport.ts:66-69` |
| `scrollTop` borné à `[0, scrollHeight − viewport]` + marge basse pour atteindre le ratio cible sur la dernière ligne | `draw_scrolling_blyrics` (`scene.rs`) | `engine/autoScroll.ts:83` ; `engine/scrollViewport.ts:112-163` |
| Saut (> 0.5 s) ou retour arrière : recale le scroll et le focus | `time_jumped` (`scene.rs`) | `engine/clock.ts:56` |

### 2.5 Focus des lignes voisines

Les listes de focus viennent du thème par défaut de l'extension,
`tooling/fixtures/themes/MaterialPulse.rics:58-66` :

| Valeur | Constante Rust | Source |
|---|---|---|
| Opacité (ligne active puis 1, 2, 3, 4… lignes) : `1 0.9 0.73 0.48 0.25` | `FOCUS_OPACITY` | `MaterialPulse.rics:61` |
| Flou (unités px à la police de référence 40 px) : `0 0 0 0.4px 1px` | `FOCUS_BLUR`, `FOCUS_BLUR_REF_FONT_PX` | `MaterialPulse.rics:62` |
| Côté déjà chanté : `1 0.78 0.45 0.21` | `FOCUS_OPACITY_BEFORE` | `MaterialPulse.rics:65` |
| Easing d'interpolation : `ease-in-out` | `FOCUS_EASING` | `MaterialPulse.rics:63` |
| Transition de focus **360 ms** | `FOCUS_TRANSITION_MS` | `MaterialPulse.rics:55` (`transition: 360ms`) |
| Flou plafonné à **6.25 px** | `FOCUS_BLUR_MAX_PX` | garde-fou de lisibilité Overlayrics |
| Échelle de focus `scale-x: 1 1 0.79 0.74` | **non portée** | `MaterialPulse.rics:60` — voir §4 |

Les valeurs du thème `Default.rics` ne contiennent que les keyframes de lift/swell ;
les listes d'opacité/flou sont celles de `MaterialPulse.rics`.

### 2.6 Easings

Le module `anim/easing.rs` résout les `cubic-bezier` CSS par Newton + bissection
(sémantique Blink/Gecko) avec les préréglages CSS standards : `linear`,
`ease = (0.25, 0.1, 0.25, 1)`, `ease-in = (0.42, 0, 1, 1)`,
`ease-out = (0, 0, 0.58, 1)`, `ease-in-out = (0.42, 0, 0.58, 1)`.

## 3. Module pur `overlayrics-core::anim`

- `easing.rs` : solveur cubic-bezier, préréglages, tests aux points 0, .25, .5, .75, 1.
- `clock.rs` : recalage du temps, seuil de saut 0.5 s, correction de dérive.
- `transition.rs` : transitions interruptibles (valeur courante → nouvelle cible).
- `focus.rs` : listes de focus, interpolation par distance entière et fractionnaire.
- `word.rs` : progression du balayage, bords du masque, halo, wobble, vague de lettres.
- `scroll.rs` : focus anticipé, groupement (`sung`), ancre, cible `scrollTop`, durée par
  rôle, stagger, courbes additives.
- `constants.rs` : toutes les constantes ci-dessus, chacune commentée avec sa source.

## 4. Écarts et choix documentés

1. **Génération de référence** : le paquet `@braccato/core` 2.0.0-beta.39 est un
   binaire natif WebGPU/RICS fermé ; le portage suit le moteur DOM/WAAPI public
   `packages/core` 1.22.0, seule référence complète et lisible. Les valeurs RICS
   (lift `-0.05/-0.02`, `× 1.11`) ne sont jamais utilisées.
2. **Focus côté hôte** : `@braccato/core` 1.22.0 ne consomme pas les variables
   `--blyrics-line-opacity`, `--blyrics-line-blur`, etc. (aucun module de focus dans
   `dist/engine` ; le compilateur de thème émet seulement les déclarations). La page
   de référence (`tools/ab/reference.js`) applique donc ces listes côté hôte, avec
   sa propre transition de 360 ms `ease-in-out` sur l'horloge scriptée (même modèle
   interruptible que `FocusTrans` côté Rust) ; c'est un écart assumé du harnais, pas
   une valeur inventée pour le rendu Rust. L'opacité de focus multiplie toute la
   ligne, surlignage et halo compris, comme le fait le CSS de l'extension (le
   surlignage est un enfant de la ligne). La classe `.blyrics--active` vient de
   `focusLines` : deux lignes peuvent être focus en même temps (la ligne chantée
   reste focus jusqu'au début de la suivante) ; l'hôte centre son focus sur la
   première ligne focus, tandis que l'échelle 0.95 ↔ 1.0 et le surlignage restent
   sur la ligne dont le temps est commencé (`lineLifecycle.ts`). Le commit du scroll,
   lui, se fait quand `scrollTime >= line.time` (0.5 s avant la ligne), pas à l'entrée
   dans le focus.
   `MaterialPulse.rics` ajoute `focus.scale-x: 1 1 0.79 0.74` : cette liste n'est ni
   citée par le prompt de mission ni consommée par le moteur ; seule l'échelle de
   ligne 0.95 ↔ 1.0 est appliquée.
3. **Halo** : CSS `drop-shadow(0 0 r …)` n'a pas de flou gaussien exact ; Overlayrics
   utilise un flou gaussien séparable d'écart-type `sigma = r / 2` (rayon de flou CSS
   usuel), composé en additif, au lieu d'une ombre répliquée par le moteur. Le halo
   porte l'alpha de focus de la ligne (comme le `filter` CSS de l'hôte).
   **Lettres** : le moteur anime chaque lettre `inline-block` autour de son centre
   (emphase `scale(1.08)` sur les deux axes). Overlayrics applique le même facteur
   aux deux axes autour du centre de la boîte du glyphe ; le wobble de groupe
   (`scaleX(1.025)`, `translateX(0.05em)`) partage cette origine (écart < 1 px sur
   l'espacement des lettres) et les glyphes agrandis sont des quads d'atlas mis à
   l'échelle, sans ré-rastérisation vectorielle.
4. **Géométrie du harnais** : la page de référence force la même géométrie que
   l'overlay : viewport 760 × 440, marge 26 px, zone 708 × 388, police Satoshi 48 px
   poids 700, interligne 1.333, pas de padding horizontal, écart de ligne `0.42em`.
   Pour la décision de scroll, le moteur DOM mesure la boîte d'une ligne via
   `max(offsetHeight, scrollHeight)` : le débordement du masque de balayage ajoute
   `0.25em` sous le texte, d'où une hauteur de boîte `texte + 0.67em` (96 px pour une
   ligne, 160 px pour la ligne coupée) et une marge basse de conteneur calculée comme
   `computeScrollPadding` (`engine/scrollViewport.ts:110-133`). Le rendu Rust
   reproduit ces deux points pour que le scroll tombe au même endroit.
5. **RTL** : le moteur DOM pose `data-direction="rtl"` d'après la langue/direction de
   la ligne ; Overlayrics détecte les lignes RTL par la proportion de caractères des
   écritures droite-gauche (`is_rtl_text` dans `scene.rs`) et aligne à droite, avec
   origine `right center` et balayage inversé.
6. **Mots coupés** : `contextSweep.ts` du moteur crée une cellule de balayage par
   fragment de mot coupé par le retour à la ligne ; Overlayrics approche cela par
   fragment de glyphes par ligne (même largeur locale, même bord doux).
7. **Mouvement réduit** : `prefers-reduced-motion` du navigateur est remplacé par
   `OVERLAYRICKS_REDUCED_MOTION` (`1/true/yes/on` ou `0/false/no/off`) sinon
   `[KDE] AnimationDurationFactor <= 0` dans `~/.config/kdeglobals`. Effets : échelle
   des lignes = 1, wobble, vague de lettres et points instrumentaux coupés ; le
   balayage, le halo, les fondus et le scroll restent actifs, et le différentiel de
   scroll par côté est supprimé (`animationConfig.ts:185`). Le harnais A/B ne règle
   pas le mouvement réduit (mode normal).
8. **Polices** : Satoshi est extraite de l'extension Better Lyrics uniquement pour
   les tests locaux (`tools/ab/fonts/`, ignoré par Git) et installée dans
   `~/.local/share/fonts/`. Sa licence ITF Free Font License interdit la
   redistribution et la conversion de format : aucun fichier de police n'est commité.
   Le rendu Rust retombe sur Noto Sans si Satoshi est absente.
9. **Rastérisation** : la référence est rendue par Chrome/Skia, l'overlay par
   cosmic-text + wgpu (llvmpipe dans la VM). Les métriques A/B mesurent donc aussi
   l'écart d'anticrénelage et de substitution de glyphes.

## 5. Harnais A/B (`tools/ab/`)

- `fixture.ttml` / `fixture.js` : même TTML fixe (11 lignes) — mot à mot, ligne
  coupée (« this line is deliberately long enough to wrap »), hébreu RTL, chœurs
  (agent `v2`, alignés à droite côté Overlayrics) et note longue « started »
  (15500–17100 ms, 1600 ms > 1500 ms) pour l'emphase `scale(1.08)`.
- `reference.js` : `@braccato/core` 1.22.0 dans Chrome headless. Horloge scriptée :
  `performance.now`, `Date.now` et `document.timeline.currentTime` renvoient le temps
  de parole (ms). Le moteur est avancé depuis 0 en pas de 20 ms puis au timestamp
  exact pour les captures isolées (même pas que `--preroll` Rust) ; en mode vidéo,
  `__renderAt` est appelé à chaque instant d'image (pas de 20 ms puis instant exact,
  soit 8,33 ms entre images). Chaque animation WAAPI est suivie, mise en pause et
  positionnée à l'instant de parole capturé (`currentTime = T − startTime`). Le
  `startTime` réel écrit dans le navigateur est une sentinelle lointaine : sans
  cela, une animation `fill: none` créée tard dans une longue capture (par exemple
  le défilement commité à 16 900 ms après ~35 s réelles) serait déjà terminée sur
  la chronologie réelle de Chrome et supprimée avant la capture ; le moteur, lui,
  lit et écrit toujours le temps scripté. Les décalages de lecture du thème
  (0.150 s / 0.115 s) sont retirés avec `richsyncOffsetTrim` / `lineOffsetTrim` ;
  le focus hôte et ses transitions sont calculés en JS sur la même horloge.
- `reference.html` : viewport 760 × 440, marge 26 px, zone 708 × 388, Satoshi 48 px
  700, interligne 1.333, pas de padding horizontal, écart de ligne 0.42em, fond
  transparent, ratio de scroll 0.37.
- `capture.mjs` : pilote CDP (Chrome for Testing 159 headless, 760 × 440, fond
  transparent) ; renvoie le temps, `scrollTop`, l'index actif et le nombre de lignes.
- `overlayrics render` : rendu hors écran (`--time`, `--preroll`, `--sequence`) ;
  `--preroll` rejoue 2,5 s en pas de 20 ms pour retrouver l'état de lecture (le premier
  rendu à froid recale au lieu d'animer) ; `--sequence` rejoue 3 s puis écrit les
  images aux instants `round(from + i·1000/fps)`.
- `crates/render/examples/ab_diff.rs` : composition sur fond `#101016`, MAE RVB
  (0–255), SSIM sur fenêtres de luminance 8 × 8 (stride 4), image d'écart.
- `run.sh` : grille de 13 timestamps (1560 → 31800 ms : balayage, scroll, chœurs,
  ligne coupée, note longue, RTL, fin), vidéo 120 fps 13 000–17 150 ms (17 900 /
  20 800 ms : scroll, balayages, note longue complète), métriques et assemblage mp4.

### Résultats mesurés

Voir `docs/AB_REPORT.md` (mesures de la VM, llvmpipe) : les valeurs sont reportées
telles quelles, sans arrondi favorable, avec les limites de la VM.
