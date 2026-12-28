# Overlayrics 0.6.0 — fidélité Better Lyrics

## Ce qui change

- **Moteur d'animation porté depuis Better Lyrics** : le module pur
  `overlayrics-core::anim` reproduit le moteur DOM/Web Animations
  `@braccato/core` 1.22.0 (commit `b5b9571e7d8a8d72f705a38e18c285175c30b3ed`)
  et le thème par défaut de Better Lyrics 3.2.0.3 (commit
  `76e6475addd763ec7834ba63b13d483b908a0705`, listes de focus MaterialPulse).
  Chaque constante et chaque formule sont citées avec fichier et ligne dans
  [`docs/ANIMATION_REFERENCE.md`](ANIMATION_REFERENCE.md).
- **Défilement additif par ligne** : les courbes de translation de chaque ligne
  s'additionnent (jamais de translation globale), avec les durées du moteur
  (≈ 825 ms pour la ligne active, formules distinctes au-dessus et en dessous,
  écartement `min(1, pas / distance)`), la cible calculée à l'horloge de scroll
  (temps + 0,5 s, lookahead 0,54 s, seuil de fin 0,5 s, deadband 2 px), le commit
  0,5 s avant le début de la ligne et la marge basse du moteur. Un scroll
  interrompu repart de la position courante sans à-coup.
- **Balayage continu par shader** : masque à dégradé doux (bord de 10 %), bords
  −0,2 → 1,4 et −0,1 → 1,5, départ 10 % avant le mot, durée 1,6 × celle du mot,
  par fragment de mot coupé et en miroir pour le RTL.
- **Halo GPU** : `drop-shadow` blanc α 0,5 approché par un flou gaussien séparable
  (σ = rayon / 2) de rayon 0,8rem → 0 (0,8/3 em) sur `max(1,2 s, 1,2 × durée)`,
  en mode additif sur la couverture éclairée.
- **Vague de lettres et oscillation** : vague par lettre (pic `-0.06em` à 40 %,
  retombée `-0.05em`, 0,9 s, `ease-in-out`, fill avant), emphase `scale(1.08)`
  sur les deux axes pour les notes de plus de 1,5 s, oscillation du mot actif
  `scaleX(1.025)` + `translateX(0.05em)` (pic à 12,5 %, retour à 75 %, 1 s).
- **Transitions interruptibles** : échelle de ligne 0,95 ↔ 1 en 166 ms `ease`
  (origine `left center`, à droite pour RTL et agents v2/v3, au centre pour
  v1000) et focus des lignes voisines (opacités 1 / 0,9 / 0,73 / 0,48 / 0,25,
  avant 0,78 / 0,45 / 0,21, flou 0 / 0 / 0 / 0,4 / 1 px à 40 px, plafonné à
  6,25 px, transitions 360 ms `ease-in-out`). L'opacité de focus multiplie toute
  la ligne, surlignage et halo compris.
- **Mouvement réduit** : `OVERLAYRICKS_REDUCED_MOTION=1` (ou `0` pour forcer)
  sinon `[KDE] AnimationDurationFactor <= 0` dans `~/.config/kdeglobals` coupe
  l'échelle des lignes, l'oscillation, la vague et les points instrumentaux ;
  balayage, halo, fondus et défilement restent actifs.
- **Rendu réécrit en wgpu** : scène CPU (cosmic-text, atlas de glyphes) + passe
  de flou de focus et passe de halo dans `crates/render/src/shaders.wgsl`.

## Harnais A/B

- `tools/ab/` compare, à géométrie, police (Satoshi 48 px poids 700, interligne
  1,333) et horloge scriptée identiques, le rendu hors écran
  `overlayrics render` (wgpu) et le moteur `@braccato/core` 1.22.0 dans Chrome
  headless 159, sur un TTML fixe (mot à mot, ligne coupée, RTL, chœurs v2, note
  longue de 1600 ms).
- 13 timestamps : MAE moyenne 1,56 / 255, SSIM moyenne 0,960 (min 0,936, max
  0,980). Vidéo 120 fps de 13,000 à 17,150 s (499 images) : MAE moyenne 1,95,
  SSIM moyenne 0,952, minimum 0,872 à 13,750 s (décalage vertical de 2 à 4 px
  pendant environ 0,28 s au premier défilement ; 35 images sous 0,94). Mesures
  détaillées dans [`docs/AB_REPORT.md`](AB_REPORT.md), avec les limites
  (rastérisation Skia vs atlas cosmic-text, absence de police hébraïque dans la
  VM, halo gaussien, focus côté hôte, décalages de lecture du thème retirés par
  `richsyncOffsetTrim` / `lineOffsetTrim`).
- Outils ajoutés : `overlayrics render --preroll` et `--sequence`,
  `crates/render/examples/ab_diff.rs` (MAE, SSIM 8 × 8, image d'écart).

## Compatibilité et configurations

- **Aucune rupture de configuration** : les fichiers 0.5.x (et antérieurs) se
  chargent sans intervention ; la migration des sources et le schéma `schema = 1`
  sont inchangés ; les fournisseurs, l'horloge, l'IPC, le tray, les raccourcis,
  les préréglages et le cache ne changent pas.
- Aucune nouvelle dépendance de production : le harnais A/B vit dans
  `tools/ab/` (Node, Chrome, paquet de développement `@braccato/core` 1.22.0
  épinglé, police Satoshi non redistribuée et ignorée par Git).

## Performances et budgets

- Budgets visés : 60–144 fps sans drop, < 2 % d'un cœur au repos, < 150 Mo de
  RAM. **Non mesurés sur GPU réel / compositeur KDE** dans cette VM (pas de
  GPU, pas de Wayland, pas de D-Bus) : le rendu hors écran tourne sur Mesa
  llvmpipe (logiciel), où une image 760 × 440 coûte environ 221 ms (121 images
  en 26,78 s, écriture PNG incluse), valeur sans rapport avec un GPU. La
  méthode de mesure sur la machine cible est décrite dans `docs/TEST_KDE.md`
  (`overlayrics diagnostics`, `ps`, capture 120 fps et `ffprobe`).

## Reste à valider sur une vraie session KDE Plasma 6 (Wayland)

- Création de la surface `wlr-layer-shell`, transparence, position, clics
  traversants, mode édition (glisser, redimensionner, molette, Échap).
- Rendu GPU réel (pilote Vulkan/EGL de la machine), fluidité 60–144 fps,
  consommation CPU/RAM, impact sur les FPS d'un jeu en plein écran.
- Polices système (Satoshi installée par l'utilisateur ou repli Noto Sans,
  CJK, RTL/hébreu), rendu des glyphes et flou de focus à l'écran.
- Détection MPRIS/BlueZ réelle, icône tray, portail GlobalShortcuts
  (`xdg-desktop-portal-kde`), fenêtre de réglages `egui` et onglet Mises à jour.
- `overlayrics update --check` / `update` depuis une 0.5.x installée.
