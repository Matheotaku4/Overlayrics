# Overlayrics 0.7.0 — synchronisation automatique

## Ce qui change

### Correction automatique de l'horloge

- **Rythme de lecture lu sur le lecteur** : la propriété MPRIS `Rate` (1,0 =
  vitesse normale) est lue à chaque relevé et transmise à l'horloge de
  synchronisation. La position est extrapolée entre deux relevés à ce rythme
  (0,25× à 4× ; valeur absente, nulle ou invalide = 1,0×). Un changement de
  rythme (par exemple 1,5×) recale l'horloge sur sa position courante sans saut
  et conserve la correction en cours.
- **Positions figées ignorées** : quand un lecteur renvoie exactement la même
  position que lors du relevé précédent alors qu'il se dit en lecture
  (lecteurs Bluetooth, lecteurs qui renvoient toujours 0), ce relevé est
  ignoré et l'horloge continue d'extrapoler au rythme de lecture. Un vrai
  changement de position (avance, retour, saut) reste appliqué ; un grand écart
  ou un recul trop important pour être rattrapé sans reculer déclenche un
  recalage immédiat.
- **Fluidité garantie** : la correction douce exponentielle existante est
  conservée (constante 1,6 s, zone morte 20 ms, seuil de saut 1,2 s). À vitesse
  lente, le ralentissement de correction est plafonné pour que l'horloge ne
  recule jamais. Le nombre de relevés figés (`stale_reports`) et le rythme
  (`rate`) apparaissent dans `overlayrics diagnostics`.

### Décalage automatique par sortie audio

- **Délai BlueZ via D-Bus** : lecture de la propriété `Delay` (en 1/10 ms) du
  transport `org.bluez.MediaTransport1` actif sur le bus système (et session),
  avec le nom de l'appareil (`org.bluez.Device1`). Les transports inactifs
  (`idle`, `pending`) sont ignorés, un délai absent ou nul aussi.
- **Latence PipeWire** : la latence du puits de sortie audio par défaut est lue
  dans le graphe PipeWire avec l'outil officiel `pw-dump` (fourni par
  PipeWire) : métadonnées `default.audio.sink` (repli
  `default.configured.audio.sink`, puis puits actif), paramètre `Latency` en
  direction `Input` (`maxNs`, repli `minNs`). Interrogation toutes les 10 s
  pendant la lecture et toutes les 60 s au repos, envoyée au démon uniquement
  quand la valeur change. Sans `pw-dump` ou sans PipeWire, la lecture échoue
  proprement et les autres sources restent utilisées. Aucune nouvelle
  dépendance Rust et aucun linkage contre `libpipewire`.
- **Choix de la valeur** : pour un lecteur MPRIS (musique jouée sur ce PC), la
  latence du puits PipeWire par défaut est utilisée car elle inclut déjà le
  trajet Bluetooth d'un casque ou d'une enceinte ; le délai BlueZ sert de
  repli quand PipeWire n'est pas lisible. Pour un lecteur BlueZ (téléphone qui
  diffuse vers ce PC), la plus grande des deux mesures est retenue, jamais la
  somme. La valeur est plafonnée à 2 s.
- **Application sans à-coup** : le décalage automatique est figé au démarrage
  d'un morceau, à la pause et à la reprise, au changement de sortie (par
  exemple passage des enceintes au casque) et à l'activation de l'option. Une
  fluctuation de quelques millisecondes en cours de lecture ne déplace pas les
  paroles au milieu d'une ligne. Il s'ajoute au décalage global et au décalage
  par morceau, qui restent des réglages manuels inchangés.
- **Réglage et diagnostic** : nouvelle option `auto_offset = true` dans
  `[overlay]` (activée par défaut, y compris pour les anciennes
  configurations), case « Décalage automatique selon la sortie audio » dans
  Réglages → Overlay avec la valeur appliquée, ligne `sortie auto +X ms` dans
  `overlayrics status`, objet `auto_offset` dans `overlayrics diagnostics`
  (`enabled`, `applied_ms`, `target_ms`, `source`, `bluez`, `pipewire`).

### Compatibilité

- **Aucune rupture** : les configurations 0.6.x et antérieures se chargent sans
  intervention ; les décalages global et par morceau, l'IPC (nouveau champ
  `auto_offset_ms` avec valeur par défaut), le cache, les fournisseurs, le
  rendu et les animations ne changent pas.
- Aucune nouvelle dépendance de production : `serde_json` était déjà utilisé
  et `pw-dump` est un outil fourni par PipeWire, appelé seulement s'il existe.

## Vérifications

- **168 tests** passent avec `cargo test --workspace --locked` (117 dans
  `overlayrics-core`, 18 dans `overlayrics-render`, 33 dans `overlayrics`),
  dont 15 nouveaux : 7 sur l'horloge (extrapolation au rythme, changement de
  rythme avec correction en cours, positions figées ignorées, position
  toujours nulle, recalage après figement, vitesse lente sans recul,
  simulation de 60 s à 1,25× avec ±10 ms de gigue et un relevé figé sur trois :
  horloge monotone, aucun pas d'image au-delà de 35 ms pour 20,8 ms attendus à
  60 images/s, écart final inférieur à 40 ms), 5 sur la sortie (analyse de
  `pw-dump` avec puits par défaut, puits Bluetooth, replis et rejets, choix
  BlueZ/PipeWire et plafond), 2 sur les médias (normalisation du `Rate`,
  sélection du transport BlueZ actif au plus grand délai) et 1 sur la
  configuration (valeur par défaut pour une ancienne configuration et
  aller-retour TOML).
- **Démon réel sans Wayland avec un faux `pw-dump`** : `overlayrics
  diagnostics` a renvoyé `auto_offset.pipewire.latency_ms = 48`,
  `target_ms = 48`, `source = ""` sans morceau ; `overlayrics status` a
  affiché `décalage : global 0 ms · morceau 0 ms · sortie auto +0 ms` ; le
  journal a enregistré `latence de la sortie PipeWire sink=alsa_output.test_sink
  latency_ms=48`.
- `cargo fmt --all --check` et `cargo clippy --workspace --all-targets
  --locked -- -D warnings` sont propres ; la compilation release produit
  `overlayrics 0.7.0`.

## Reste à valider sur une vraie session KDE Plasma 6 (Wayland)

- **Rythme et positions figées réels** : lecture à 1,25× ou 1,5× dans un
  lecteur MPRIS (paroles synchrones), et lecteur Bluetooth ou lecteur qui ne
  rafraîchit pas `Position` (`stale_reports` augmente dans `diagnostics` sans
  recul ni saut des paroles).
- **Délai BlueZ réel** : `busctl --system get-property org.bluez
  /org/bluez/hci0/dev_XX org.bluez.MediaTransport1 Delay` puis comparaison avec
  `auto_offset.bluez.delay_ms` ; casque A2DP actif.
- **Latence PipeWire réelle** : `pw-dump` présent, `auto_offset.pipewire`
  renseigné pour la sortie par défaut (et pour un casque Bluetooth), valeur
  cohérente avec `pw-top`/`pactl` ; comportement sans `pw-dump`.
- Création de la surface `wlr-layer-shell`, rendu GPU réel (Vulkan/EGL) et
  fluidité 60–144 fps, polices système, détection MPRIS/BlueZ réelle, tray,
  portail GlobalShortcuts (`xdg-desktop-portal-kde`), fenêtre de réglages
  `egui` (case du décalage automatique), `overlayrics update` depuis une 0.6.0.
  La méthode de test est dans `docs/TEST_KDE.md`.
