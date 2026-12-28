# Overlayrics 0.8.0 — la bonne sortie, le bon décalage

## Ce qui change

### Sortie audio réelle du lecteur (PipeWire)

- **Graphe PipeWire complet** : `pw-dump` (outil officiel de PipeWire, sans
  nouvelle dépendance Rust ni linkage contre `libpipewire`) n'est plus lu
  seulement pour le puits par défaut. Le démon lit aussi les puits audio
  (`Audio/Sink`, avec leur latence), les flux de lecture
  (`Stream/Output/Audio` : `application.name`, `application.process.binary`,
  `node.name`, état) et les liens entre nœuds (`PipeWire:Interface:Link` :
  nœud de sortie, nœud d'entrée, état).
- **Routage du lecteur vers son vrai puits** : le nom de bus MPRIS
  (`org.mpris.MediaPlayer2.<nom>`) est rapproché du flux dont le nom
  d'application, le binaire ou le nom de nœud correspond (insensible à la
  casse, suffixe d'instance ignoré). Le lien actif du flux vers un puits est
  suivi en priorité (un lien non actif ne sert que de repli) pour trouver le
  puits réellement utilisé et sa latence. Exemple : Firefox ou Spotify dirigé
  vers un casque USB alors que la sortie par défaut est différente → c'est la
  latence du casque qui est appliquée.
- **Repli sûr** : si aucun flux ne correspond, si le flux n'est lié à aucun
  puits connu ou si le graphe PipeWire est illisible, la sortie par défaut
  reste utilisée comme avant. Si le puits configuré par défaut n'a pas de
  latence exploitable, le graphe est conservé et un puits actif sert de
  repli, pour ne pas perdre le routage des flux. Les lecteurs BlueZ
  (téléphone qui diffuse vers ce PC) gardent la règle existante : plus grande
  valeur entre le délai BlueZ et la latence du puits par défaut, jamais la
  somme.
- **Recalage au bon moment** : la source retenue devient
  `pipewire:<puits réel>` ; elle change quand le lecteur change de sortie ou
  quand on change de lecteur, ce qui déclenche le recalage du décalage
  automatique comme pour un changement de sortie. Une fluctuation de latence
  sur le même puits ne déplace toujours pas les paroles en cours de ligne.
- **Diagnostic** : `overlayrics diagnostics` expose `auto_offset.routed`
  (puits réel du lecteur : `sink`, `label`, `latency_ms`, `bluetooth`) et
  `auto_offset.streams` (`node`, `app`, `binary`, `state`, `sink`) ;
  `auto_offset.source` indique `pipewire:<puits>` ou `bluez:<appareil>`. Le
  journal trace `sortie réelle du lecteur` quand un flux est routé.

### Apprentissage du décalage manuel par sortie

- **Valeur retenue par morceau** : chaque changement manuel du décalage global
  pendant un morceau (commandes `overlayrics offset` / `set-offset`, boutons
  ±50 ms, champ et `SetConfig` des réglages) enregistre la **valeur résultante
  du décalage global** comme échantillon de ce morceau pour la sortie
  réellement utilisée (`pipewire:<puits>` ou `bluez:<appareil>`). Un nouveau
  changement sur le même morceau remplace son échantillon au lieu de
  s'additionner.
- **Décalages par morceau ignorés** : l'apprentissage ne concerne que le
  décalage global. Tant qu'un décalage par morceau est présent sur le morceau
  en cours, les changements du décalage global ne sont pas enregistrés ; si un
  décalage par morceau est posé sur un morceau qui avait déjà un échantillon,
  cet échantillon est retiré. Rien n'est appris sans morceau en cours, sans
  sortie connue ou si le décalage automatique est désactivé.
- **Médiane de 3 à 5 morceaux cohérents** : les 5 derniers morceaux distincts
  de chaque sortie sont conservés (le plus ancien est évincé au-delà). La
  valeur apprise est la médiane de ces valeurs, à condition qu'au moins
  3 échantillons soient à ±150 ms de la médiane. Une médiane inférieure à
  10 ms en valeur absolue est ramenée à zéro (bruit), tout en restant une
  valeur apprise active. La valeur retenue est plafonnée à ±500 ms.
- **Reportée dans le décalage global, jamais ajoutée en plus** : au recalage,
  la valeur apprise de la sortie est **écrite dans le décalage global**
  (`offset_ms`) : elle remplace la valeur globale courante au lieu de s'y
  ajouter, et s'ajoute au seul décalage automatique. Le décalage total reste
  donc `auto + global (+ morceau)`, sans double comptage. Le report a lieu au
  début d'un morceau, au changement de sortie ou de lecteur et à l'activation
  de l'option. Un réglage manuel fait pendant un morceau n'est pas annulé par
  une pause ou une reprise ; la pause/reprise ne recalcule que si la sortie a
  changé. Au morceau suivant, la médiane à jour est reportée.
- **Stockage et oubli** : nouveau fichier
  `$XDG_CACHE_HOME/overlayrics/output-offsets.json` (les décalages par
  morceau restent dans `track-offsets.json` ; vider le cache de paroles
  n'efface ni l'un ni l'autre). `overlayrics reset-learned-offset` oublie la
  sortie courante, `overlayrics reset-learned-offset --all` oublie toutes les
  sorties ; le bouton « Oublier le décalage appris » de Réglages → Overlay
  fait de même, y compris à l'arrêt (la sortie courante est alors celle qui
  serait utilisée). L'oubli retire la valeur apprise et conserve le décalage
  global courant, sans saut des paroles.
- **Affichage** : `overlayrics status` ajoute `appris +X ms` à la ligne
  `décalage` (valeur apprise en vigueur pour la sortie) ; les réglages
  affichent `auto +X ms · appris +Y ms · N morceaux` avec le bouton d'oubli ;
  `overlayrics diagnostics` contient l'objet `learned` (`output`,
  `applied_ms`, `ms`, `active`, `tracks`, `samples` avec `value_ms`, et une
  note rappelant le report dans le décalage global). L'IPC ajoute
  `learned_offset_ms` et `learned_tracks` à l'état, et la commande
  `reset_learned_offset` (`all` vrai ou faux).

### Compatibilité

- **Aucune rupture** : le fichier de configuration ne change pas (aucune
  nouvelle clé, `auto_offset = true` reste la valeur par défaut), les
  anciennes configurations et les anciens états IPC sans les nouveaux champs
  se chargent sans intervention. Les commandes, le cache, les fournisseurs,
  le rendu et les animations sont inchangés.
- Aucune nouvelle dépendance de production : l'analyse du graphe PipeWire
  utilise `serde_json` (déjà présent) et `pw-dump`, appelé seulement s'il
  existe.

## Vérifications

- **177 tests** passent avec `cargo test --workspace --locked` (120 dans
  `overlayrics-core`, 18 dans `overlayrics-render`, 39 dans `overlayrics`),
  dont 9 nouveaux :
  - 3 sur l'apprentissage (médiane après 3 morceaux cohérents, remplacement
    de l'échantillon d'un même morceau, valeur zéro valide, sorties
    indépendantes ; rejet des séries incohérentes, bruit ramené à zéro,
    plafond ±500 ms, fenêtre de 5 morceaux, retrait d'un morceau ; persistance,
    champs dérivés recalculés au chargement et fichier corrompu) ;
  - 3 sur la sortie audio (analyse du graphe avec puits, flux et liens, lien
    actif prioritaire, lien vers une source ignoré ; routage d'un lecteur
    MPRIS vers son vrai puits avec repli sur la sortie par défaut et cas
    BlueZ ; graphe conservé et routage assuré quand le puits par défaut n'a
    pas de latence) ;
  - 3 sur le démon (routage réel et repli ; apprentissage par les vraies
    commandes `SetOffset`, `apply_edit_config` et `SetConfig` sur 3 morceaux :
    au 4e morceau `offset_ms` passe de 60 à 50 et le décalage total vaut
    `auto 24 + global 50 = 74 ms`, jamais `24 + 60 + 50` ; pause/reprise sans
    annulation d'un réglage manuel ; décalage par morceau ignoré et
    échantillon retiré ; oubli à l'arrêt ; changement de lecteur/sortie avec
    application de la valeur apprise propre à la sortie et rechargement de la
    configuration).
- **Démon réel sans Wayland avec un faux `pw-dump`** (deux puits, un flux
  Firefox lié à un casque de test) : `overlayrics diagnostics` a renvoyé
  `auto_offset.pipewire.latency_ms = 48` pour la sortie par défaut,
  `auto_offset.streams = [{node: "firefox", app: "Firefox", binary:
  "firefox", state: "running", sink: "alsa_output.headset_test"}]`,
  `learned = {ms: 0, active: false, tracks: 0, samples: []}` ; `overlayrics
  status` a affiché `décalage : global 0 ms · morceau 0 ms · sortie auto
  +0 ms · appris +0 ms` ; `overlayrics reset-learned-offset --all` et
  `overlayrics reset-learned-offset` ont répondu sans erreur.
- `cargo fmt --all --check` et `cargo clippy --workspace --all-targets
  --locked -- -D warnings` sont propres ; la compilation release produit
  `overlayrics 0.8.0`.

## Reste à valider sur une vraie session KDE Plasma 6 (Wayland)

- **Routage réel** : lire dans un lecteur MPRIS (Firefox, Spotify, VLC…) tout
  en dirigeant ce flux vers un puits qui n'est pas la sortie par défaut
  (pavucontrol ou `pw-link`) → `auto_offset.routed.sink` doit être ce puits
  et `auto_offset.source` valoir `pipewire:<ce puits>` ; changer la sortie du
  flux en cours de lecture → le décalage suit au prochain recalage (pause,
  reprise ou changement de morceau).
- **Apprentissage réel** : sur 3 à 5 morceaux joués par un vrai lecteur MPRIS,
  régler le décalage global avec `overlayrics offset ±50`, `set-offset` ou
  les réglages → `overlayrics diagnostics` montre `learned.samples`,
  `learned.ms` et `learned.active` ; au morceau suivant,
  `overlayrics status` affiche `appris +X ms`, le décalage global affiché
  vaut cette valeur apprise (et non son cumul) et les paroles restent calées ;
  `overlayrics reset-learned-offset` ramène `learned.active` à faux et
  `appris` à 0 sans changer le global courant.
- **Délai BlueZ réel et latence PipeWire réelle** : comme pour la 0.7.0
  (`busctl --system get-property org.bluez /org/bluez/hci0/dev_XX
  org.bluez.MediaTransport1 Delay`, comparaison avec `pw-top`/`pactl`).
- Création de la surface `wlr-layer-shell`, rendu GPU réel (Vulkan/EGL) et
  fluidité 60–144 fps, polices système, détection MPRIS/BlueZ réelle, tray,
  portail GlobalShortcuts (`xdg-desktop-portal-kde`), fenêtre de réglages
  `egui` (ligne du décalage appris et bouton d'oubli), `overlayrics update`
  depuis une 0.7.0. La méthode de test est dans `docs/TEST_KDE.md`.
