# Référence d'animation Better Lyrics (Overlayrics 0.9.1)

Depuis la 0.9.0, Overlayrics ne réimplémente plus l'animation : il embarque le
moteur Rust de Better Lyrics, `braccato-core-rs` (MIT), avec le thème par
défaut compilé de l'extension (`Default.rics`). Le portage DOM/WAAPI
`@braccato/core` 1.22.0 de la 0.6.0 (`overlayrics-core::anim`) et le dessin des
paroles dans `scene.rs` sont supprimés.

Depuis la 0.9.1, l'adaptateur transmet aussi l'interligne et le contour des
glyphes au thème, et désactive l'anticipation de défilement du moteur qui
causait un aller-retour à chaque changement de ligne (voir section 2).

Correction : la version 2.0 de Braccato n'est **pas** un WASM fermé. Ses sources
sont sur la branche `next` de `github.com/better-lyrics/braccato`
(`packages/core-rs`), et l'extension Better Lyrics 3.2.0.3 dépend de
`@braccato/core` 2.0 bêta.

## 1. Sources épinglées

| Élément | Source | Révision |
| --- | --- | --- |
| Moteur `braccato-core-rs` (MIT) | `github.com/better-lyrics/braccato`, branche `next`, paquet `packages/core-rs` | `b717f9328015572f1c9ad5ad36153a77984b9103` |
| Thème `Default.rics` de l'extension | compilé avec `@braccato/theme-compiler` 0.1.0-beta.6, copié dans `crates/render/src/default-theme.json` | — |
| Extension Better Lyrics (référence du thème) | `github.com/better-lyrics/better-lyrics` 3.2.0.3 | `76e6475addd763ec7834ba63b13d483b908a0705` |

La dépendance est déclarée dans `crates/render/Cargo.toml` :

```toml
braccato-core-rs = { git = "https://github.com/better-lyrics/braccato.git", rev = "b717f9328015572f1c9ad5ad36153a77984b9103" }
serde_json.workspace = true
```

`rust-version` vaut **1.96** (exigé par `parley`). `Cargo.lock` épingle la même
révision.

## 2. Adaptateur (`crates/render/src/bl.rs`)

- `to_braccato(&LyricsDoc) -> Vec<Lyric>` : une `Lyric` Braccato par ligne.
  - Synchronisation mot à mot ou syllabe à syllabe (`SyncLevel::Word` /
    `Syllable`) : `parts` reprend les `LyricPart` de chaque mot (temps de la
    partie s'il est daté, temps du mot sinon), avec une espace ajoutée après
    chaque mot sauf le dernier ; les chœurs (`background`) suivent avec
    `is_background = true`. Une ligne sans partie garde son texte brut.
  - Synchronisation par ligne ou texte simple : `parts = None`, le moteur anime
    la ligne d'un bloc.
  - `is_instrumental` reprend `LyricLine::is_instrumental()`, `agent` est
    conservé.
- `new_renderer_with(doc, fonts, size, host, gaps, tweaks)` : construit le
  `Renderer` Braccato (repris du document de consignes, étendu).
  - `ThemeSource` = `include_str!("default-theme.json")`, puis
    `select_for_display(sync, playing, fullscreen, taille_logique, false)`.
  - `apply_tweaks(&mut program, tweaks)` : `--blyrics-font-size = "<font_px>px"`,
    `--blyrics-line-height = "<line_height>"`, `--blyrics-word-text-shadow`
    (contour) et `settings.early_scroll_consider_s = 0` (voir ci-dessous).
  - `build_song(&lyrics, &[], &Default::default(), &program.settings, Decorations { translations: true, romanizations: true })`.
  - `Typesetter::new(fonts)` (ou `Typesetter::bundled()` sans police), puis
    `Renderer::from_program(song, program, host, typesetter, size, false)`.
  - `Host` : `mode = LayoutMode::Stage` pour le style Karaoké, `Scroll` pour
    Défilement et Panneau latéral ; `root = 10 × échelle` ; `reduced_motion` ;
    `playing` (mis à jour par `set_playing` à chaque image). `stage_scale` reste
    à 1 : la taille de police est celle d'Overlayrics.
- `font_stack(primary)` : famille choisie, puis Satoshi, Satoshi Variable,
  Noto Sans, Noto Sans CJK JP/SC/TC/KR, Noto Sans Hebrew, Noto Sans Arabic,
  Noto Sans Thai, Noto Sans Devanagari, DejaVu Sans, Liberation Sans, FreeSans.
  `system_fonts` interroge `fontdb` (graisse demi-gras) pour chaque famille et
  **déduplique les octets identiques** : un même fichier, ou une collection
  `.ttc` (enregistrée en entier et lue via fontique), n'est transmis qu'une
  fois même si plusieurs familles demandées y vivent. Aucun `.ttc` n'était
  installé dans la machine de développement : ce cas n'a pas été exercé.
- `insert_instrumental_gaps(&mut lyrics, doc, gaps)` : les silences d'au moins
  `min_gap_ms` (intro, interlude, outro — `LyricsDoc::instrumental_gaps`,
  durée du lecteur ou du document pour la fin) deviennent des `Lyric`
  `is_instrumental: true` insérées dans l'ordre chronologique ; Braccato les
  dessine avec l'icône instrumentale du thème (note ♪ pulsante). Désactivé
  quand `show_instrumental` est faux ; rien n'est ajouté pour un document non
  synchronisé, en mode instrumental seul, ou à côté de lignes déjà
  instrumentales. `LayerSpec` porte `instrumental`, `gap_ms` et `duration_ms`.
- **Réglages transmis au thème (0.9.1)** : `new_renderer_with` applique
  `ThemeTweaks` au programme Braccato résolu : `--blyrics-font-size` (px
  physiques), `--blyrics-line-height` (interligne sans unité ; 1,25 par défaut
  au lieu du 1,333 du thème) et `--blyrics-word-text-shadow` (contour : quatre
  copies nettes décalées de `±d` sur chaque axe, `d = outline_width × échelle
  × 1,25`, alpha 0,5, noires sur texte clair ou blanches sur texte sombre,
  comme le contour du chrome ; aucune ombre sans contour ou à épaisseur
  nulle). `LayerSpec` porte `line_height` et `outline` (`OutlineStyle`),
  remplis par `layer_spec` depuis `req.line_height` et `scene::outline_style`.
  - **Défilement (correctif 0.9.1)** : le rendu hors écran de Braccato
    (`offscreen.rs`) calcule la cible de défilement avec un `AutoScroll` sans
    état. Avec l'anticipation par défaut (0,54 s) et le seuil de fin de ligne
    (0,5 s), la cible saute vers la ligne suivante 0,5 s avant son début,
    puis, au début de cette ligne, `previous = target(start)` fait repartir le
    glissement de l'ancienne position : aller-retour à chaque phrase.
    L'adaptateur remet `settings.early_scroll_consider_s` à 0 ; la cible reste
    alors constante entre deux débuts de ligne, et le défilement anticipé de
    0,5 s (`--blyrics-scroll-timing-offset`) et son glissement restent ceux du
    moteur. La disposition `Stage` (Karaoké) n'est pas concernée.
- `LyricsLayer` : détient le seul `Renderer` Braccato (non `Send`), recréé
  quand le document (`Arc<LyricsDoc>`), la taille de police, la racine, le mode
  (`Stage`), le mouvement réduit, les silences instrumentaux (activation,
  seuil, durée), l'interligne, le contour ou la famille changent ("`BuildKey`") ;
  `resize(spec.size)` sur un simple changement de taille ; `set_playing(playing)`
  à chaque image.
  - **Préchauffage** : un premier `render(time_s)` est fait à la construction
    (shaders, atlas de glyphes, mise en page) ; la première image affichée est
    ensuite une image courante ordinaire.
  - `builds()` compte les constructions du moteur.
- `song_fingerprint(doc)` : empreinte peu coûteuse (titre, artiste, niveau de
  synchronisation, durée, lignes, textes, genre instrumental, temps des mots
  et des parties, chœurs) ; `overlay.rs` garde le dernier `Arc<LyricsDoc>`
  tant que l'empreinte
  ne change pas, sinon la couche est reconstruite.
- `compose(frame, frame_size, zone, layer, opacity)` : composition « over » en
  RGBA8 **prémultiplié** (identique à ce qu'attend `present()`), dans la zone
  `zone`, avec l'opacité globale de l'overlay.

## 3. Intégration

- `crates/render/src/scene.rs` ne dessine plus les paroles : fond arrondi,
  pochette, en-tête (titre, artiste), crédit, états vides et d'erreur, points
  animés du mode instrumental seul, mode édition. `SceneBuilder::lyrics_zone`
  retourne la zone où Braccato dessine (en pixels physiques), ou `None` quand
  Overlayrics dessine tout (pas de paroles, document vide, instrumental seul) :
  - **Défilement** : contenu (marge 26 px × échelle) moins l'en-tête (si le
    morceau est affiché) et le crédit ;
  - **Karaoké** : contenu moins le crédit (toujours réservé quand il y a des
    paroles) ; le mode instrumental seul n'affiche ses points et son libellé
    que si `show_instrumental` est actif.
  - **Panneau latéral** : sous la pochette, le titre et l'artiste (marge
    22 px × échelle), moins le crédit.
- `crates/render/src/lib.rs` :
  - `Renderer::lyrics_zone(&req)` ;
  - `layer_spec(&req, zone)` : `font_px = font_size × échelle` (même taille
    pour les trois styles), `root = 10 × échelle`, `stage = style Karaoké`,
    `reduced_motion`, `instrumental = show_instrumental`, `gap_ms`,
    `duration_ms = track_duration_ms ou durée du document`, `line_height =
    req.line_height`, `outline = scene::outline_style(req)` (couleur et
    `outline_width × échelle × 1,25`, `None` si désactivé ou d'épaisseur nulle) ;
  - `compose_lyrics(frame, req, zone, layer)` : composition dans la zone avec
    l'opacité globale de l'overlay (`req.opacity`).
- `crates/core/src/anim/` est supprimé (`overlayrics-core` n'a plus de module
  d'animation).
- `crates/app/src/overlay.rs` :
  - **fil de rendu dédié** `overlayrics-lyrics` (`LyricsWorker`) : il possède
    `LyricsLayer` ; la boucle Wayland envoie `LyricsJob { doc, famille, spec,
    time_s, playing, seq, gen }` par un canal `std::sync::mpsc` et reçoit
    `LyricsReply::{Layer, Failed}` par un canal calloop. Si plusieurs demandes
    attendent, la plus récente gagne (les autres sont jetées).
  - **temps** : `lyric_time_ms() / 1000.0`. Le moteur applique lui-même ses
    avances (+150 ms mot à mot, +115 ms par ligne, +500 ms pour le
    défilement) ; Overlayrics n'ajoute rien.
  - **changements** : `set_playing` à chaque image, `resize` au changement de
    taille, moteur recréé au changement de morceau (document), de taille de
    police, d'échelle, de mode, de mouvement réduit, d'interligne ou de
    contour ; la couche composée
    (fond, en-tête, crédit + paroles Braccato) est présentée en une seule image.
  - **générations** : `lyrics_gen` est incrémenté à chaque changement d'état
    (pause, saut, style, taille, configuration, pochette, changement de piste).
    Une couche en vol ou en attente d'une ancienne génération est jetée ; si la
    zone a changé entre la demande et la réponse, la couche est redemandée.
  - **`overlayrics render`** (`crates/app/src/render_cli.rs`) utilise les deux
    moteurs de la même façon (chrome Overlayrics + couche Braccato composée),
    ce qui rend les images hors écran représentatives de l'overlay.
  - **fil de paroles disparu** : si le fil s'arrête (panique du moteur, canal
    fermé) ou si l'envoi d'une demande échoue, la couche en vol est perdue,
    l'erreur « fil de rendu des paroles arrêté » est signalée, et un nouveau
    fil est lancé après 1 s ; un échec de lancement de thread n'est retenté
    qu'après 5 s. Chaque fil porte un identifiant : les messages et la
    fermeture d'un ancien canal sont ignorés.
- Journalisation : `debug` toutes les 10 s dans le fil de paroles
  (`avg_render_ms`, `builds`), `trace` par couche reçue et par image présentée,
  `warn` dès qu'un intervalle entre deux images présentées dépasse 1,5
  rafraîchissement (jamais pendant une image figée en pause, ni à la reprise).

## 4. Fluidité

- La cadence vient du callback `frame` du compositeur (Wayland) :
  - chaque demande de callback est comptée (`frame_callbacks`) : un callback
    surnuméraire, redemandé par le garde-fou, est ignoré tant que le dernier
    demandé n'est pas arrivé ; un callback sans demande en cours est ignoré ;
  - dans `frame()`, `frame_pending` retombe, l'intervalle de rafraîchissement
    est estimé par moyenne exponentielle (0,85 / 0,15, borné 2–100 ms), puis
    `kick()` pousse le rendu aussi loin que possible : présenter la couche
    prête, sinon demander la suivante ;
  - `kick()` n'ouvre jamais plus d'une demande par callback : présenter une
    image arme le callback `frame` suivant, et aucune nouvelle couche n'est
    demandée avant qu'il ne revienne. Le rendu des paroles (fil dédié) et le
    chrome (thread Wayland) se recouvrent donc le temps d'un rafraîchissement.
- `fps_limit` sous la fréquence de l'écran : dans `frame()`,
  `steps = floor((1 / fps_limit) / intervalle + 0,1)` ; tant que
  `frames_since_present < steps`, un nouveau callback est redemandé **sans
  redessiner**. À 60 Hz avec la limite par défaut (60), `steps = 1` : une image
  par rafraîchissement. Sur un écran 120 Hz, une image toutes les deux
  callbacks.
- Le minuteur calloop n'est qu'un **garde-fou** (1 s) : il ne dessine jamais à
  la place du callback. Il relance `kick()` si rien n'est en vol ou redemande
  un callback `frame` s'il s'est perdu. Après une erreur de rendu, il retente
  avec un délai croissant (0,25 s, doublé à chaque échec jusqu'à 5 s, remis à
  0,25 s après une image réussie) ; le motif d'erreur n'est journalisé qu'une
  fois par 10 s.
- **Pause** : `set_playing(false)` et temps figé ; plus aucune image n'est
  demandée. Un saut de position en pause est détecté en comparant le temps de
  la dernière image présentée (`last_pictured_time`) au temps courant du
  chronomètre : l'image figée est redessinée à la nouvelle position.
- **Saut en lecture** : le temps absolu est passé à chaque image ; le moteur
  place directement l'état correspondant.
- **Changement de morceau** : nouveau document → nouveau moteur (préchauffé),
  l'ancienne couche est jetée par sa génération.

## 5. Référence A/B (exemple Braccato)

La référence est l'exemple `examples/render.rs` de `packages/core-rs`, compilé
à la révision épinglée :

```bash
cargo build --release --example render   # dans packages/core-rs (révision b717f93…)
```

Protocole utilisé pour comparer (VM sans GPU matériel, Vulkan logiciel
llvmpipe) :

1. Paroles JSON : la sortie de `to_braccato` sur le LRC de « Killer Queen »
   (mêmes temps que l'overlay).
2. Thème : `crates/render/src/default-theme.json` avec, en plus, la valeur
   `"values": { "--blyrics-font-size": "44px" }` (l'exemple n'a pas d'option de
   taille de police : sans cette valeur il utilise 3 × root = 30 px à root 10,
   comme le fait `new_renderer`). L'adaptateur insère exactement la même valeur
   dans le programme.
3. Image Overlayrics : `overlayrics render --lyrics killer.lrc --time 27526
   --font-family Satoshi --no-background --no-credit --no-track-info --no-cover`
   (la zone est alors exactement le contenu : `(26, 26, 708 × 388)` pour
   Défilement 760 × 440, `(26, 26, 868 × 132)` pour Karaoké 920 × 200).
4. Référence : `render lyrics.json theme-44.json 27.526 708 388 ref.png
   --mode scroll --root 10 Satoshi-Variable.ttf NotoSans-Regular.ttf`
   (et `--mode stage --stage-scale 1`, taille 868 × 132 pour Karaoké).
5. Découpe de la même zone dans l'image Overlayrics, puis comparaison
   (`crates/render/examples/ab_diff.rs` ou `ffmpeg` + comparaison octet à
   octet ; alpha comparé séparément des couleurs droites).

Résultats mesurés (llvmpipe, 27,526 s, Satoshi Variable + Noto Sans, 44 px,
root 10 ; comparaison canal par canal des images en alpha droit) :

| Style | Zone | Canaux RVB | Alpha (opacité 0,97 de l'overlay) |
| --- | --- | --- | --- |
| Défilement (`Scroll`) | 708 × 388 | identiques (0 pixel différent) | 23 275 / 274 704 pixels diffèrent, ≤ 8 / 255 ; max 247 au lieu de 255 |
| Karaoké (`Stage`, `--stage-scale 1`) | 868 × 132 | identiques (0 pixel différent) | 6 431 / 114 576 pixels diffèrent, ≤ 8 / 255 ; max 247 au lieu de 255 |

Lecture : l'image produite par Braccato est identique au pixel près à celle de
l'exemple de référence (mêmes canaux RVB partout, même couverture). Le seul
écart vient de l'opacité globale par défaut de l'overlay (0,97) que
`compose_lyrics` applique à la couche : l'alpha est multiplié par 0,97 (255 →
247 au maximum, écart ≤ 8/255). À opacité 1,0, les deux images seraient
identiques au pixel près.

Note 0.9.1 : cette comparaison A/B a été faite en 0.9.0, avant que
l'adaptateur ne transmette l'interligne (1,25 par défaut) et le contour. Pour
refaire la comparaison avec la 0.9.1, donner à la référence les mêmes valeurs
de thème (interligne 1,25 ; contour par défaut de 1,5 px à l'échelle 1) :

```json
"values": {
  "--blyrics-font-size": "44px",
  "--blyrics-line-height": "1.25",
  "--blyrics-word-text-shadow": "1.875px 0px 0px rgba(0,0,0,0.500), -1.875px 0px 0px rgba(0,0,0,0.500), 0px 1.875px 0px rgba(0,0,0,0.500), 0px -1.875px 0px rgba(0,0,0,0.500)"
}
```

Limites : ces mesures tournent sur llvmpipe (Vulkan logiciel), pas sur un GPU
matériel ; le Panneau latéral passe par le même `LayoutMode::Scroll` et la même
composition, seule la zone diffère. La référence avec `Host::default()` ne
remplit pas `stage_scale` (l'exemple le calcule à partir de la taille) : c'est
pourquoi l'appel Karaoké passe `--stage-scale 1` pour correspondre à
`Host { stage_scale: 1, .. }` de l'adaptateur.

## 6. Vérifications

Machine de développement (sans compositeur Wayland ni GPU matériel) :

- compilation de tout le workspace ; `cargo clippy --workspace --all-targets
  -- -D warnings` et `cargo fmt --all --check` propres ;
- tests unitaires (`cargo test --workspace --locked`) : 89 dans
  `overlayrics-core`, 18 dans `overlayrics-render` (files `compose`,
  `song_fingerprint`, `font_stack`, conversion `to_braccato` — mots, syllabes,
  chœurs, ligne, instrumental —, insertion des silences instrumentaux,
  `layer_spec` — styles, échelle, silences, interligne, contour —, zones des
  trois styles, mise à l'échelle, absence de zone sans paroles, `apply_tweaks`
  — valeurs CSS relues par le moteur (interligne 1,7 ; quatre ombres nettes
  à ±2,5 px, même couleur) et anticipation de défilement à zéro —, clé de
  reconstruction `engine_key` — document, famille, interligne, contour) et 39
  dans `overlayrics` ; 5 tests de l'outil `ab_diff`
  (`cargo test -p overlayrics-render --examples`) ;
- `overlayrics render` sur llvmpipe avec le LRC de « Killer Queen » :
  Défilement 760 × 440, Karaoké 920 × 200 (plusieurs instants), Panneau
  latéral 660 × 580 ; images vérifiées à l'œil (balayage, halo, vague de
  lettres, lignes voisines atténuées, passage d'une ligne à l'autre en
  Karaoké) ; avec un LRC à long silence (5 s → 25 s), la ligne instrumentale
  Braccato (note ♪ pulsante) apparaît dans les trois styles à la place de
  l'ancien texte ;
- moteur seul (llvmpipe, build debug) : construction + préchauffage ≈ 0,7 s,
  image suivante 2–7 ms ; pause (`playing = false`, même temps) → image
  identique ; saut 27,526 s → 30,19 s → image différente sans reconstruction ;
  redimensionnement 708 × 388 → 600 × 300 → retour → image identique sans
  reconstruction ; nouveau document → reconstruction ; `Stage` et mouvement
  réduit → reconstructions attendues ;
- **0.9.1, défilement** : séquences `overlayrics render --sequence` à 12 i/s
  (Défilement, LRC par ligne et LRC mot à mot, 20 s → 26,5 s ; Panneau latéral
  à 10 i/s) ; suivi de chaque ligne image par image : pendant une transition,
  la ligne sortante monte de façon monotone et la ligne entrante s'approche
  de sa position cible (centre ≈ 165 px sur 440, ≈ 222 px sur 580) sans
  jamais redescendre, puis reste fixe jusqu'au changement de phrase suivant
  (une seule transition par phrase, plus d'aller-retour) ; Karaoké 20 i/s :
  passage de ligne inchangé ;
- **0.9.1, interligne** : image fixe à 21 s, `--line-height 1.05`, 1.25 et
  2.0 → l'écart vertical entre les lignes augmente visiblement (trois lignes
  visibles à 1.05, deux puis une seule à 2.0) ;
- **0.9.1, contour** : image fixe à 21 s, `--outline-width 0`, 1.5 et 4 →
  pixels sombres opaques dans la zone des paroles : 0, 5 154 puis 10 649 ;
  `--no-outline` avec `--outline-width 4` donne exactement l'image sans
  contour ; même effet mesuré en Karaoké et en Panneau latéral ;
- comparaison A/B contre l'exemple Braccato : voir section 5 (faite en 0.9.0,
  avant la transmission de l'interligne et du contour).

Non vérifié dans cette machine (à faire sur une session KDE Plasma 6 réelle,
méthode dans [TEST_KDE.md](TEST_KDE.md)) :

- boucle Wayland réelle : callback `frame`, présentation, `fps_limit`,
  intervalles entre images (aucun au-delà de 1,5 rafraîchissement pendant une
  minute de lecture), pause, saut, changement de morceau et de taille à
  l'écran ;
- temps de rendu sur GPU matériel.

## 7. Crédits

- **Braccato** (MIT, https://github.com/better-lyrics/braccato) : moteur
  `braccato-core-rs` (branche `next`, révision
  `b717f9328015572f1c9ad5ad36153a77984b9103`) et thème `Default.rics` de
  l'extension Better Lyrics 3.2.0.3.
- La police Satoshi, propriété de la fonderie ITF (licence ITF Free Font),
  n'est ni incluse ni redistribuée ; elle est lue dans les polices système
  (`Satoshi` ou `Satoshi Variable`), puis les replis Noto / DejaVu / Liberation
  / FreeSans.
