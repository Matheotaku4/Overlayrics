# Overlayrics 0.9.0 — le vrai moteur de Better Lyrics et des images plus fluides

## Ce qui change

### Animation : moteur Braccato embarqué

- **Fini le portage.** Overlayrics n'implémente plus l'animation des paroles :
  il embarque le moteur Rust de Better Lyrics, `braccato-core-rs` (MIT, branche
  `next` de `github.com/better-lyrics/braccato`, révision
  `b717f9328015572f1c9ad5ad36153a77984b9103`), avec le thème par défaut compilé
  de l'extension 3.2.0.3 (`Default.rics`, dans
  `crates/render/src/default-theme.json`). Balayage par mot, halo, vague de
  lettres, défilement et transitions viennent désormais du code de Better
  Lyrics lui-même, mis à jour avec lui.
- **Correction** : la version 2.0 de Braccato n'est pas un WASM fermé — ses
  sources Rust sont publiques sur la branche `next`, et l'extension 3.2.0.3
  dépend de cette 2.0 bêta. La documentation a été corrigée.
- **Styles** : Défilement et Panneau latéral utilisent la disposition `Scroll`
  du moteur ; Karaoké utilise la disposition `Stage`. La taille de police est
  `font_size × échelle` (× 0,86 pour le Panneau latéral), la racine CSS vaut
  `10 × échelle`.
- **Polices** : Satoshi (ou Satoshi Variable) puis les replis Noto (latin, CJK
  japonais / chinois simplifié / chinois traditionnel / coréen, hébreu, arabe,
  thaï, devanagari), DejaVu Sans, Liberation Sans et FreeSans sont lus dans les
  polices système ; les fichiers identiques ne sont chargés qu'une fois (cas
  des collections `.ttc`).
- **Mêmes repères, rien d'ajouté** : le temps transmis est
  `lyric_time_ms() / 1000` ; le moteur applique lui-même ses avances (+150 ms
  mot à mot, +115 ms par ligne, +500 ms pour le défilement).
- **Silences instrumentaux** : les silences d'au moins `instrumental_gap_ms`
  (intro, interlude, outro) sont insérés comme lignes instrumentales Braccato
  (note ♪ pulsante du thème) quand « Points instrumentaux » est actif ; le mode
  instrumental seul garde ses points et son libellé. Le Panneau latéral utilise
  la même taille de police que les autres styles (`font_size × échelle`).
- **Code retiré** : `crates/core/src/anim/` (portage du moteur DOM/WAAPI
  1.22.0) et tout le dessin des paroles dans `crates/render/src/scene.rs` sont
  supprimés. `scene.rs` ne garde que le fond, la pochette, l'en-tête, le crédit,
  les états vides, les points du mode instrumental seul et le mode édition. Les
  paroles du moteur Braccato sont composées par-dessus, dans leur zone.
- **Dépendance** : `braccato-core-rs` (git épinglé) et `serde_json` dans
  `crates/render/Cargo.toml` ; version minimale de Rust 1.96.

### Fluidité

- **Fil de rendu dédié** : le moteur Braccato (non `Send`) vit dans le fil
  `overlayrics-lyrics`. La boucle Wayland lui envoie le document, la taille et
  le temps ; si plusieurs demandes s'accumulent, la plus récente gagne.
- **Cadence pilotée par l'écran** : l'image suivante est demandée depuis le
  callback `frame` du compositeur, plus par un minuteur `1/fps` qui dérivait.
  Une seule image est en vol à la fois : la suivante n'est demandée qu'après le
  callback qui suit la présentation.
- **`fps_limit` sous la fréquence de l'écran** : Overlayrics estime l'intervalle
  de rafraîchissement et redemande un callback sans redessiner entre deux
  images (par exemple une image sur deux sur un écran 120 Hz à 60 fps).
- **Minuteur garde-fou** : un minuteur d'une seconde ne sert plus qu'à relancer
  le rendu après une erreur ou si un callback s'est perdu ; il ne dessine jamais
  à la place du callback du compositeur. Après une erreur, il retente avec un
  délai croissant (0,25 s → 5 s) au lieu de marteler le moteur.
- **Fil de paroles robuste** : si le fil de rendu s'arrête (panique du moteur,
  canal fermé), l'erreur est signalée et un nouveau fil est lancé après 1 s ;
  les callbacks `frame` surnuméraires sont comptés pour ne jamais rendre la main
  trop tôt.
- **Préchauffage** : le moteur est construit et préchauffé par un rendu avant
  la première image affichée ; la première image n'est plus lente.
- **Mesures journalisées** : temps de rendu moyen (`debug`, toutes les 10 s,
  champ `avg_render_ms`), et avertissement dès qu'un intervalle entre deux
  images présentées dépasse 1,5 rafraîchissement.
- **Pause, saut, changement de morceau, taille** : la pause passe
  `set_playing(false)` et fige le temps ; un saut de position pendant la pause
  redessine l'image figée à la nouvelle position ; un changement de taille
  appelle `resize` ; un changement de morceau recrée le moteur.

### Vérifications

- Comparaison A/B contre l'exemple `render` de `braccato-core-rs` (mêmes
  paroles, thème, polices, taille, temps, sur llvmpipe) : canaux RVB identiques
  au pixel près en Défilement (708 × 388) et en Karaoké `Stage` (868 × 132) ;
  seul l'alpha diffère, de ≤ 8/255 (247 au lieu de 255), parce que la
  composition applique l'opacité globale par défaut de l'overlay (0,97) — à
  opacité 1,0, les images seraient identiques. Méthode et chiffres dans
  `docs/ANIMATION_REFERENCE.md`.
- `overlayrics render` vérifié dans les trois styles (dont un LRC à long
  silence : note ♪ instrumentale), et contrôle du moteur seul : pause, saut,
  redimensionnement, changement de morceau, disposition `Stage`, mouvement
  réduit.
- La boucle Wayland réelle (callback `frame`, `fps_limit`, intervalles entre
  images sur une minute, pause, saut, changement de morceau et de taille à
  l'écran) reste à valider sur une session KDE Plasma 6 : elle n'a pas pu
  tourner dans la machine de développement (ni compositeur Wayland ni GPU
  matériel). La méthode est dans `docs/TEST_KDE.md`.
