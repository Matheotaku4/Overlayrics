# Overlayrics 0.9.1 — interligne, contour et défilement corrigés

## Corrections

- **Interligne** : le réglage « Interligne » est désormais transmis au moteur
  Braccato (`--blyrics-line-height`). Depuis la 0.9.0, il était ignoré et les
  paroles gardaient l'interligne par défaut du thème (1,333). La valeur par
  défaut d'Overlayrics (1,25) s'applique donc aussi aux paroles, et chaque
  changement du curseur replace les lignes.
- **Épaisseur du contour** : le réglage « Contour du texte » (activation et
  épaisseur) est transmis au moteur Braccato sous forme de quatre ombres
  nettes (`--blyrics-word-text-shadow`), une de chaque côté de chaque glyphe,
  avec la même couleur et la même épaisseur que le contour de l'en-tête et du
  crédit (noir sur texte clair, blanc sur texte sombre, opacité 0,5). Il était
  ignoré depuis la 0.9.0. Un contour décoché ou une épaisseur nulle n'ajoute
  aucune ombre.
- **Défilement en aller-retour** : en style Défilement et Panneau latéral, à
  la fin de chaque phrase, la vue sautait vers la phrase suivante, revenait à
  la position précédente au début de cette phrase, puis glissait de nouveau.
  Le rendu hors écran de Braccato recalcule la cible de défilement sans état :
  avec l'anticipation par défaut (0,54 s) et le seuil de fin de ligne (0,5 s),
  la cible changeait 0,5 s avant le début de la phrase suivante, puis le
  changement de ligne faisait repartir le glissement de l'ancienne position.
  L'anticipation est désactivée dans l'adaptateur
  (`early_scroll_consider_s = 0`) : la cible ne change plus qu'au début d'une
  ligne, le défilement reste anticipé de 0,5 s
  (`--blyrics-scroll-timing-offset`) et glisse en douceur, sans retour en
  arrière. Le défilement démarre donc 0,5 s avant le début de la phrase
  suivante et se pose juste après ce début (environ 0,1 à 0,2 s), au lieu de
  sauter en avant puis en arrière. Le style Karaoké (disposition `Stage`)
  n'était pas touché.

## Vérifications

- `cargo test --workspace` : tests unitaires, dont les nouveaux contrôles de
  transmission de l'interligne, du contour et de l'anticipation de défilement.
- `overlayrics render` sur llvmpipe (Vulkan logiciel) : séquences Défilement,
  Panneau latéral et Karaoké avec un LRC par ligne et un LRC mot à mot —
  défilement sans retour en arrière, interligne et contour visibles.
- Nouvelle option de test : `overlayrics render --outline-width <px>`.

Non vérifié sur cette machine : session KDE Plasma 6 réelle (curseurs dans les
réglages, overlay Wayland). Méthode de test : [TEST_KDE.md](TEST_KDE.md).
