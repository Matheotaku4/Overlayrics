# Tester Overlayrics sur KDE Plasma 6

Guide pas à pas pour valider l'application sur une vraie session KDE Plasma 6 (Wayland).
Fais les étapes dans l'ordre. Note ce que tu observes à chaque étape. Si quelque chose ne correspond pas, garde les journaux (dernière section) et envoie-les.

Toutes les commandes se lancent dans un terminal **Konsole ouvert dans ta session Plasma** (pour hériter de `WAYLAND_DISPLAY`, `XDG_RUNTIME_DIR` et `DBUS_SESSION_BUS_ADDRESS`).

---

## Étape 0 — Compiler et installer

```bash
cd ~/Overlayrics            # adapte le chemin de ton clone
git pull
rustc --version             # 1.96 ou plus récent requis
cargo build --release --locked -p overlayrics
mkdir -p ~/.local/bin ~/.local/share/applications
install -Dm755 target/release/overlayrics ~/.local/bin/overlayrics
install -Dm644 packaging/io.github.matheotaku4.Overlayrics.desktop ~/.local/share/applications/io.github.matheotaku4.Overlayrics.desktop
export PATH="$HOME/.local/bin:$PATH"
overlayrics --version
```

Le fichier `.desktop` est indispensable aux raccourcis globaux : il donne l'identifiant d'application `io.github.matheotaku4.Overlayrics` exigé par le portail KDE (sans lui : `An app id is required`). Si tu avais déjà installé l'ancien `~/.local/share/applications/overlayrics.desktop`, supprime-le.

Vérifie l'environnement de session :

```bash
echo "$XDG_SESSION_TYPE | $WAYLAND_DISPLAY | $XDG_CURRENT_DESKTOP"
```

**À observer** : `wayland | wayland-0 | KDE`. Si `XDG_SESSION_TYPE` n'est pas `wayland`, tu n'es pas dans la bonne session pour ce test.

Libère un éventuel ancien démon : `overlayrics quit 2>/dev/null`.

---

## Étape 1 — Premier lancement : overlay vide et icône tray

Dans un **premier terminal** (laisser tourner, les journaux s'affichent ici) :

```bash
overlayrics --debug run 2>&1 | tee /tmp/overlayrics-debug.log
```

Dans un **second terminal** :

```bash
overlayrics status
overlayrics diagnostics
```

**À observer**

- Journaux attendus dans le terminal 1 (l'ordre peut varier légèrement) :
  - `protocole relative-pointer disponible` (sinon un avertissement explique le repli)
  - `Wayland connecté (layer-shell disponible)`
  - `calque overlay créé width=920 height=200 x=… y=… scale=…`
  - `rendu GPU prêt : <nom de ta carte>` (ou une erreur explicite `rendu GPU indisponible : …`)
  - `icône de la zone de notification enregistrée` (ou `zone de notification indisponible`)
  - `raccourcis globaux liés` (ou un message clair si le portail est indisponible ; il ne doit plus y avoir `An app id is required`)
- Écran : un panneau arrondi sombre et translucide, **en bas au centre**, avec :
  - `En attente de musique…`
  - `Lancez une lecture pour afficher les paroles`
- Zone de notification (à droite ou dans le menu déroulant des icônes) : une icône `Overlayrics`. Clic droit → menu avec `Afficher / masquer l'overlay`, `Mode édition`, `Choisir des paroles…`, `Réglages…`, `Quitter`.
- `overlayrics status` : `aucun morceau · arrêt · paroles : aucunes · visible`, `style : Karaoké`, `décalage : global 0 ms · morceau 0 ms`. Aucune ligne `alerte`.
- `overlayrics diagnostics` : renseigne `gpu`, `config_file`, `cache_dir`, `socket`, et un tableau `shortcuts`.

**Si ça ne va pas** : note la ligne `alerte` de `status`, la valeur `overlay_error`/`gpu` de `diagnostics`, et les lignes du terminal 1.

---

## Étape 2 — Commandes de base et clics traversants

```bash
overlayrics hide
overlayrics show
overlayrics toggle
overlayrics toggle
```

**À observer** : l'overlay disparaît puis revient à chaque commande (`overlayrics status` indique `masqué` puis `visible`).

Test des clics traversants :

1. Place une fenêtre (Konsole, Dolphin, navigateur…) **derrière** la zone de l'overlay, par exemple une fenêtre dont le contenu passe sous le panneau.
2. Clique dans cette zone et essaie de sélectionner du texte ou d'activer un bouton situé sous l'overlay.

**À observer** : le clic atteint la fenêtre du dessous. Le curseur ne change pas au passage sur l'overlay, aucun élément de l'overlay ne réagit, le menu contextuel qui s'ouvre est celui de la fenêtre du dessous.

Décalage global :

```bash
overlayrics offset +50
overlayrics offset -50
overlayrics set-offset 0
overlayrics show-config | grep offset_ms
```

**À observer** : chaque commande affiche `Décalage global : +50 ms`, `-50 ms`, etc. ; la valeur est enregistrée dans la configuration (`offset_ms = 0` après `set-offset 0`).

Décalage automatique de la sortie :

```bash
overlayrics show-config | grep auto_offset
overlayrics diagnostics | grep -A 14 '"auto_offset"'
```

**À observer** : `auto_offset = true` par défaut ; `diagnostics` montre `auto_offset` avec `enabled`, `applied_ms`, `target_ms`, `source`, et `bluez`/`pipewire` (`null` si la source n'est pas disponible ; `pipewire.latency_ms` doit être renseigné si `pw-dump` et PipeWire fonctionnent). Sans morceau, `applied_ms` vaut 0 et `target_ms` reflète la sortie détectée.

---

## Étape 3 — Musique, paroles et synchronisation

Lance une lecture : téléphone connecté en Bluetooth (KDE affiche le titre), ou Elisa, Spotify, Firefox/YouTube, etc. sur le PC.

```bash
overlayrics players
overlayrics status
```

**À observer**

- `overlayrics players` liste au moins un lecteur ; celui qui est utilisé par l'overlay commence par `* ` et se termine par `← sélectionné` (ex. `* Spotify (préféré)  playing [mpris]  ← sélectionné  mpris:org.mpris.MediaPlayer2.spotify`, ou une ligne `[bluez]` pour le téléphone).
- `overlayrics status` affiche le morceau (`titre — artiste`, `lecteur`) puis, après quelques secondes :
  - `paroles : <source> · <format> · N lignes` (par exemple `LRCLIB · LRC enrichi`, `Unison · TTML`, `Better Lyrics API · TTML`, `YouLyPlus · KPoe`, `lrc.red · TTML`) ;
  - ou `paroles : recherche en cours…`, puis `Aucune source n'a trouvé de paroles…` / une erreur réseau par source.
- Terminal 1 : `nouveau morceau`, `recherche automatique des paroles`, puis `paroles chargées` et/ou `paroles trouvées dans le cache`, `pochette récupérée`.
- Écran : l'overlay affiche titre + artiste en en-tête, les paroles se remplacent aux lignes « En attente… ». L'animation par défaut est celle du moteur Braccato de Better Lyrics (0.9.0 ; détail et tests dans « Animation Braccato et fluidité (0.9.0) » plus bas) : la ligne chantée est en blanc avec balayage par mot, halo et vague de lettres, les lignes voisines sont atténuées et le défilement amène la ligne suivante en douceur (disposition `Scroll` ; Karaoké : disposition `Stage`, une ligne active centrée en bas). Le texte reste blanc (aucune couleur extraite de la pochette).
- Les silences d'au moins `instrumental_gap_ms` (6 s par défaut) affichent la ligne instrumentale du thème (note ♪ pulsante) quand « Points instrumentaux » est actif ; un morceau signalé instrumental par la source garde ses points et son libellé.
- Avec `OVERLAYRICS_REDUCED_MOTION=1` (ou si KDE a `AnimationDurationFactor=0` dans `~/.config/kdeglobals`), l'échelle des lignes, l'oscillation, la vague de lettres et les points instrumentaux disparaissent ; le balayage, le halo et le défilement restent.
- Pause → l'affichage se fige. Reprise → il continue. Avance/retour rapide dans le lecteur → les paroles se recalent (saut direct pour un grand déplacement, ajustement doux pour un petit écart).
- **Rythme et positions figées (0.7.0)** : mets la lecture à 1,25× ou 1,5× dans un lecteur MPRIS → les paroles restent synchronisées ; `overlayrics diagnostics` montre `clock.rate` à cette valeur et `clock.stale_reports` augmenter si le lecteur répète une position figée, sans recul ni saut des paroles.
- **Décalage automatique (0.7.0)** : pendant la lecture, `overlayrics status` affiche `sortie auto +X ms` (X = latence de la sortie) et les paroles sont avancées d'autant ; `overlayrics diagnostics` montre la source (`pipewire` ou `bluez`) et la valeur appliquée ; branche un casque Bluetooth → au changement de sortie ou à la pause suivante, la valeur suit le délai BlueZ/la latence PipeWire.
- **Vraie sortie du lecteur (0.8.0)** : envoie le flux du lecteur vers un puits qui n'est pas la sortie par défaut (pavucontrol ou `pw-link`) → `overlayrics diagnostics` montre `auto_offset.routed.sink` égal à ce puits et `auto_offset.source` vaut `pipewire:<puits>` ; `auto_offset.streams` liste le flux du lecteur avec son `sink`. Change la sortie du flux en cours de lecture → le décalage suit à la pause/reprise ou au morceau suivant.
- **Apprentissage (0.8.0)** : sur 3 morceaux joués par un lecteur MPRIS, règle le décalage global à une valeur proche (par exemple 40, 50 puis 60 ms avec `overlayrics set-offset`) → `overlayrics diagnostics` montre `learned.samples` (valeur du global par morceau) et `learned.ms` (médiane, ici 50) une fois 3 morceaux cohérents ; la valeur n'est pas appliquée au milieu du morceau. Au morceau suivant, `overlayrics status` affiche `appris +50 ms`, le `décalage : global` affiché vaut 50 ms (la valeur apprise remplace le global, elle ne s'y ajoute pas) et les paroles ne sont avancées que de `auto + global`. Pendant un morceau, une pause/reprise ne doit pas annuler un réglage manuel ; le morceau suivant reporte la médiane à jour. Avec un décalage par morceau non nul, les corrections globales ne sont pas enregistrées et un échantillon déjà posé sur ce morceau est retiré. `overlayrics reset-learned-offset` remet `learned.ms` et `appris` à 0 sans changer le global courant (y compris à l'arrêt) ; `overlayrics reset-learned-offset --all` efface toutes les sorties.
- Morceau suivant → nouvelles paroles automatiquement, nouvelle pochette.

Réglages de décalage du morceau :

```bash
overlayrics track-offset +50
overlayrics track-offset -50
overlayrics set-track-offset -100
overlayrics reset-track-offset
```

**À observer** : les paroles avancent/retardent de la valeur demandée pour ce morceau uniquement ; `reset-track-offset` remet à 0 ; la valeur persiste si tu changes de morceau puis reviens.

**Si aucune parole n'est trouvée** : continue vers l'étape 8 (onglet **Paroles**) pour chercher manuellement, et note les messages d'erreur par source affichés par `overlayrics status`.

---

## Étape 3 bis — Préréglages : Better Lyrics par défaut, tailles, opacités, Minimal (jeu)

```bash
overlayrics preset                                  # liste les préréglages par groupe
overlayrics preset minimal                          # petites paroles sans fond pour un jeu
overlayrics preset size_large
overlayrics preset opacity_light
overlayrics preset opacity_none                     # overlay opaque, aucun fond
overlayrics preset opacity_normal
overlayrics preset size_normal
overlayrics preset better_lyrics                    # retour au préréglage par défaut
overlayrics status
overlayrics show-config | grep -E "font_size|background|show_track_info|show_cover|outline_width|animation|colors"
```

**À observer**

- `overlayrics preset` liste 8 préréglages en quatre groupes (Par défaut : `better_lyrics` ; Taille : `size_small`, `size_normal`, `size_large` ; Opacité : `opacity_normal`, `opacity_light`, `opacity_none` ; Jeu : `minimal`) et rappelle que **Better Lyrics (par défaut)** est le préréglage d'usine. `overlayrics preset apple_music` est refusé (« préréglage inconnu ») et un nom inconnu (`overlayrics preset nope`) aussi, avec un message clair et le code de sortie 1.
- Chaque commande répond `Préréglage appliqué : <libellé> (<id>)` et `overlayrics status` affiche la ligne `texte : … px · fond …`.
- **Minimal (jeu)** : les paroles passent à 26 px avec un interligne serré, **aucun fond** (ni panneau, ni coins arrondis), un contour renforcé (2,5 px) pour rester lisibles sur l'image du jeu, plus de titre ni de pochette (crédit et points instrumentaux conservés). `show-config` montre `background = false`, `background_opacity = 0.0`, `radius = 0.0`, `outline_width = 2.5`, `show_track_info = false`, `show_cover = false`. Pour voir la liste en JSON : `overlayrics --json preset`.
- Lance un jeu en plein écran (ou une vidéo) avec le préréglage Minimal : les petites paroles blanches contourées restent lisibles en bas de l'écran sans masquer l'image par un panneau sombre, et les clics passent à travers.
- `size_small` / `size_normal` / `size_large` changent la taille du texte (30 / 44 / 60 px) ; `opacity_normal` / `opacity_light` / `opacity_none` changent l'opacité de l'overlay et du fond (97 % / 42 %, 90 % / 22 %, 100 % / 0 %).
- `better_lyrics` remet le look Better Lyrics d'usine (texte blanc, 44 px, fond translucide 42 %) sans toucher à la position, à la police ni au style.
- Après `overlayrics quit` puis `overlayrics run`, le dernier préréglage appliqué est toujours là (les préréglages modifient la configuration enregistrée ; aucun état caché).

---

## Étape 4 — Les trois styles

```bash
overlayrics style panel
overlayrics style scroll
overlayrics style karaoke
overlayrics style          # style suivant (sans argument)
```

**À observer**

| Style | Taille par défaut | Aspect attendu |
| --- | --- | --- |
| `karaoke` | 920 × 200 | 1 à 2 lignes, discret, en bas au centre |
| `scroll` | 760 × 440 | 3 à 5 lignes, la ligne active reste vers le haut (37 %) et les autres défilent avec l'animation Better Lyrics |
| `panel` | 660 × 580 | panneau latéral : pochette en haut, titre, artiste, puis les paroles |

En style `panel`, vérifie que la pochette s'affiche (celle du lecteur, sinon récupérée en ligne en quelques secondes — ligne `pochette récupérée` dans le journal). Le texte reste blanc quelle que soit la pochette : aucune couleur n'en est extraite ; le fond reste la teinte sombre fixe (`#0b0b10`).

---

## Étape 5 — Mode édition (déplacer, redimensionner, molette, Échap)

```bash
overlayrics edit
```

**À observer juste après** : l'overlay garde son contenu mais affiche une bordure colorée, une poignée carrée en bas à droite, et un bandeau d'aide :
`Mode édition · glisser : déplacer · bord : redimensionner · molette : taille · Échap : terminer`.

1. **Déplacer** : clique dans le panneau (hors poignée), garde le bouton enfoncé et déplace la souris.
   **Attendu** : le panneau suit la souris pendant le déplacement, reste dans l'écran et s'arrête à la position relâchée. Si le panneau ne bouge qu'au moment où tu relâches le bouton, c'est le repli sans `relative-pointer` : note-le, c'est un point à corriger.
2. **Redimensionner** : clique sur la poignée en bas à droite et déplace la souris.
   **Attendu** : le panneau grandit ou rétrécit en continu (minimum 160 × 80).
3. **Molette** : place la souris sur le panneau et tourne la molette.
   **Attendu** : la taille du texte change (≈ 2 px par cran, de 12 à 160 px), visible immédiatement.
4. **Quitter** : appuie sur `Échap`.
   **Attendu** : la bordure, la poignée et le bandeau disparaissent.
5. **Clics traversants à nouveau** : refais le test de sélection de l'étape 2 dans la zone de l'overlay.
   **Attendu** : les clics passent à nouveau à travers.
6. **Sortie de secours** : si `Échap` ne fait rien, lance `overlayrics edit` : le mode édition doit se terminer aussi. Note-le dans ton retour.
7. **Persistance** :

```bash
overlayrics show-config | grep -E "^position|^x =|^y =|^width|^height|^font_size"
```

**Attendu** : `position = "custom"` (si tu as déplacé), les coordonnées et la taille choisies, et la nouvelle `font_size`. Après `overlayrics quit` puis `overlayrics run`, l'overlay revient au même endroit et à la même taille.

---

## Étape 6 — Icône de la zone de notification (tray)

1. **Clic gauche** sur l'icône : l'overlay s'affiche ou se masque (selon KDE, le clic gauche peut ouvrir le menu : teste alors l'entrée correspondante).
2. **Clic droit** → menu. Teste chaque entrée :
   - `Afficher / masquer l'overlay` : bascule la visibilité.
   - `Mode édition` : active le mode édition (bordure + poignée).
   - `Choisir des paroles…` : ouvre la fenêtre de réglages sur l'onglet **Paroles**.
   - `Réglages…` : ouvre la fenêtre de réglages.
   - `Quitter` : le démon s'arrête, l'overlay et l'icône disparaissent (`overlayrics status` affiche alors `Erreur : impossible de joindre le démon Overlayrics (socket …)`). Relance ensuite `overlayrics --debug run 2>&1 | tee /tmp/overlayrics-debug.log`.

**À observer** : chaque action fonctionne sans délai notable, et le menu reste utilisable après chaque clic.

---

## Étape 7 — Raccourcis globaux

```bash
overlayrics diagnostics | grep -A 60 '"shortcuts"'
```

**À observer** : pour chacun des 6 identifiants (`toggle`, `edit`, `offset_plus`, `offset_minus`, `next_style`, `next_lyrics`), `"bound": true` et le déclencheur associé. Tu peux aussi voir l'état dans les réglages, onglet **Raccourcis** (`lié : …`). KDE peut demander une confirmation lors de la première liaison : accepte-la.

Teste ensuite chaque raccourci :

| Raccourci | Action attendue |
| --- | --- |
| `LOGO+SHIFT+F9` | affiche / masque l'overlay |
| `LOGO+SHIFT+F10` | entre / sort du mode édition |
| `LOGO+SHIFT+F11` | avance les paroles de 50 ms (`status` : décalage global +50) |
| `LOGO+SHIFT+F12` | retarde les paroles de 50 ms |
| `LOGO+SHIFT+F7` | style suivant (Karaoké → Défilement → Panneau → Karaoké) |
| `LOGO+SHIFT+F8` | paroles suivantes (change de candidat parmi les alternatives) |

**Reprise automatique** : si le portail refuse la liaison (par exemple une fenêtre de confirmation KDE annulée) ou ferme le flux, le journal affiche l'erreur puis une nouvelle tentative toutes les 5 s ; `diagnostics` et l'onglet **Raccourcis** montrent l'état à jour. Laisse tourner quelques secondes après avoir accepté la confirmation KDE : la liaison doit se rétablir sans relancer le démon.

**Changement de déclencheur** : dans l'onglet **Raccourcis** des réglages, remplace `LOGO+SHIFT+F9` par `LOGO+SHIFT+F6` puis valide. Le démon relie aussitôt la nouvelle combinaison (l'ancienne est abandonnée, même si elle apparaît encore un instant dans les réglages système KDE) ; teste `LOGO+SHIFT+F6`, puis remets `LOGO+SHIFT+F9`.

**Si un raccourci ne réagit pas** : vérifie d'abord que `~/.local/share/applications/io.github.matheotaku4.Overlayrics.desktop` existe (étape 0), puis note le message d'erreur éventuel dans `diagnostics` (`shortcuts[].error`) et si KDE a affiché une fenêtre de confirmation. En attendant, les commandes CLI (`overlayrics toggle`, `overlayrics edit`, `overlayrics offset +50`, `overlayrics next`, `overlayrics style`) remplissent les mêmes fonctions.

---

## Étape 8 — Fenêtre de réglages et aperçu immédiat

```bash
overlayrics settings
```

**À observer** : une fenêtre `Overlayrics — Réglages` s'ouvre (thème sombre). En-tête : `● démon connecté`, le morceau en cours, les boutons `Masquer / Afficher l'overlay` et `Mode édition`. Les modifications doivent s'appliquer **immédiatement** à l'overlay, sans bouton « Appliquer ».

- **Apparence** (onglet par défaut) : la section **Préréglages** propose des boutons pour chaque groupe (Par défaut : `Better Lyrics (par défaut)` ; Taille : `Petit (30 px)`, `Normal (44 px)`, `Grand (60 px)` ; Opacité : `Normale (fond 42 %)`, `Légère (fond 22 %)`, `Sans fond (0 %)` ; Jeu : `Minimal (jeu)`). Clique `Minimal (jeu)` → le fond disparaît, le texte devient petit, le titre et la pochette s'effacent ; clique `Better Lyrics (par défaut)` → tout revient au réglage d'usine (texte blanc, 44 px, fond translucide 42 %). Plus bas : **Texte** (police, taille, interligne, opacité de l'overlay), **Fond** (fond arrondi, opacité, rayon des coins), **Contour du texte** (activation, épaisseur) et **Éléments affichés** (titre et artiste, source des paroles, points instrumentaux, pochette). Chaque réglage doit se voir tout de suite sur l'overlay. Il n'y a plus d'onglet ni de couleurs automatiques : le texte reste blanc.
- **Overlay** : change le style → l'overlay change de forme tout de suite. Teste position (préréglages), marges, taille personnalisée, limite d'images par seconde, seuil des points instrumentaux, masquer en pause / sans paroles, lancement au démarrage, décalage global ±50, décalage du morceau ±50, case « Décalage automatique selon la sortie audio » (valeur appliquée affichée), lecteur préféré (la liste des lecteurs détectés doit apparaître ; choisis « Automatique » pour revenir).
- **Paroles** :
  - active/désactive une source, réordonne avec ▲ ▼ (les cinq sources sont listées : Better Lyrics, Unison, LRCLIB, YouLyPlus, lrc.red) ;
  - champ « Clé API Better Lyrics » (facultatif) ;
  - **Recherche manuelle** : tape `titre artiste` puis `Rechercher` → une liste de candidats apparaît avec source, format de synchronisation, durée, score et un extrait (les candidats YouLyPlus affichent `KPoe` et leur ISRC, ceux de lrc.red `lrc.red` et leur ISRC). `Aperçu` affiche un extrait ; `Choisir` applique le candidat à l'overlay ; `Alternative suivante` passe au candidat suivant ;
  - **Import** : crée un petit fichier de test puis importe-le :
    ```bash
    printf '[00:00.00]Première ligne importée\n[00:02.50]Deuxième ligne importée\n' > /tmp/test-overlayrics.lrc
    ```
    Saisis `/tmp/test-overlayrics.lrc` dans le champ puis `Importer`. **Attendu** : l'overlay affiche ces deux lignes et la source `Fichier local`.
  - `Pas de paroles pour ce morceau` : l'overlay affiche `Pas de paroles pour ce morceau` (ou se masque si l'option « masquer sans paroles » est cochée).
  - `Oublier le choix manuel` : l'overlay reprend la recherche automatique.
  - Avec une source Unison, lrc.red ou YouLyPlus, le crédit (« Lyrics from Unison … », « Lyrics from lrc.red », « Lyrics from YouLyPlus ») reste affiché en bas de l'overlay même si « Source des paroles » est décoché dans l'onglet **Apparence**.
- **Raccourcis** : décoche « Activer les raccourcis globaux » → les raccourcis ne réagissent plus et l'onglet affiche `désactivé` ; recoche → ils se relient à nouveau. Change un déclencheur (ex. `LOGO+SHIFT+F6` pour `toggle`), puis appuie sur `Entrée` ou clique ailleurs dans la fenêtre → l'état `lié : …` se met à jour et la nouvelle combinaison fonctionne.
- **Mises à jour** : l'onglet affiche la version installée (`0.9.1`), la dernière version publiée et la date de la dernière vérification (la vérification automatique a lieu au démarrage). `Vérifier maintenant` interroge GitHub sans rien installer : le message doit indiquer soit `Overlayrics est à jour (version 0.9.1)`, soit `Mise à jour X.Y.Z disponible` (ou une version plus récente si elle est publiée). Si une version plus récente est publiée (après le tag `vX.Y.Z` et la fin du workflow de release), `Installer la mise à jour` télécharge l'archive, vérifie `SHA256SUMS`, remplace l'exécutable puis active `Redémarrer Overlayrics` ; le redémarrage relance le démon avec la nouvelle version (vérifie `overlayrics --version`). En CLI : `overlayrics update --check`, puis `overlayrics update` et `overlayrics restart` si une version est disponible. Décoche « Rechercher les nouvelles versions automatiquement » → `overlayrics show-config | grep -A1 '\[update\]'` montre `auto = false` et aucune vérification automatique ne part au démarrage suivant.
- **Système** : statistiques du cache (paroles, pochettes, taille), bouton `Vider le cache des paroles` (les choix manuels et décalages sont conservés), diagnostic (version `0.9.1`, GPU, état de l'overlay, mode édition, lancement au démarrage, statut, position, alerte éventuelle) et liste des lecteurs détectés avec leur bus.
- Ferme la fenêtre : l'overlay continue de fonctionner. Rouvre-la : les valeurs sont toujours là. Puis :
  ```bash
  overlayrics quit
  overlayrics --debug run 2>&1 | tee /tmp/overlayrics-debug.log
  ```
  **Attendu** : après redémarrage, les réglages (style, position, préréglages, sources…) sont conservés.

---

## Étape 9 — Robustesse (optionnel mais utile)

- **Sans réseau** : active le mode avion, lance un morceau qui n'est pas en cache → l'application ne doit pas planter ; l'overlay affiche un message d'erreur ou `Aucune parole trouvée` ; rétablis le réseau puis `Overlayrics` doit pouvoir retrouver les paroles au morceau suivant (ou via `Alternative suivante` / `Réglages → Rechercher`).
- **Arrêt du lecteur** en pleine lecture → l'overlay revient à `En attente de musique…` sans plantage.
- **Écran** : `overlayrics show-config | grep output`. Si tu as plusieurs écrans, mets le nom de la sortie voulue dans **Overlay → Écran** (par exemple `DP-1`, `HDMI-A-1` ; `kscreen-doctor -o` les liste) et vérifie que l'overlay se place sur cet écran.
- **Démarrage automatique** : `overlayrics autostart on`, puis vérifie la présence de `~/.config/autostart/overlayrics.desktop`. Tu peux aussi tester le service utilisateur fourni :
  ```bash
  install -Dm644 packaging/overlayrics.service ~/.config/systemd/user/overlayrics.service
  systemctl --user daemon-reload && systemctl --user enable --now overlayrics.service
  systemctl --user status overlayrics.service --no-pager
  ```

---

## Synchronisation automatique, sortie réelle et apprentissage (0.7.0 → 0.8.0)

```bash
command -v pw-dump && pw-dump | head -c 400
overlayrics diagnostics | grep -A 40 '"auto_offset"'
overlayrics diagnostics | grep -A 7 '"clock"'
command -v pavucontrol   # ou pw-link -o -i pour diriger un flux vers un autre puits
```

- **MPRIS** : lance un morceau avec paroles synchronisées, puis règle la vitesse à 1,25× ou 1,5× dans le lecteur : les paroles doivent rester calées (`clock.rate` = 1,25 ou 1,5) ; reviens à 1,0× sans décalage. Un lecteur qui fige `Position` (ou renvoie 0) fait monter `clock.stale_reports` sans que l'affichage recule.
- **BlueZ** : casque ou enceinte A2DP actif pendant la lecture ; `busctl --system get-property org.bluez /org/bluez/hci0/dev_XX org.bluez.MediaTransport1 Delay` (chemin donné par `busctl --system tree org.bluez`) indique un délai en 1/10 ms ; `auto_offset.bluez.delay_ms` doit correspondre (valeur / 10). La valeur appliquée n'est reprise qu'au morceau suivant, à une pause/reprise ou à un changement de sortie.
- **PipeWire** : `auto_offset.pipewire` donne `sink`, `label`, `latency_ms` et `bluetooth` pour le puits par défaut ; compare l'ordre de grandeur avec `pw-top`. Coupe le son vers un autre puits (casque Bluetooth puis haut-parleurs) : `source` et `applied_ms` suivent au changement de sortie.
- **Réglage** : onglet **Overlay**, décoche « Décalage automatique selon la sortie audio » → `applied_ms` revient à 0 et `status` affiche `sortie auto +0 ms` ; recoche → la valeur revient. Le décalage global et le décalage du morceau s'ajoutent toujours.
- **Routage réel (0.8.0)** : `auto_offset.routed` donne le puits réellement lié au flux du lecteur (`sink`, `latency_ms`), `auto_offset.streams` la liste des flux ; `applied_ms` utilise la latence de ce puits au lieu de celle de la sortie par défaut. Sans flux correspondant ou sans lien, `routed` vaut `null` et la sortie par défaut sert de repli.
- **Apprentissage (0.8.0)** : `learned` contient `output`, `applied_ms` (valeur de la sortie en vigueur pour le morceau en cours), `ms` (médiane retenue), `active` (vrai dès qu'une valeur existe, même 0), `tracks` et `samples` (`value_ms` = valeur du décalage global réglée par morceau). La valeur apprise est écrite dans le décalage global au recalage (début de morceau, changement de sortie ou de lecteur, activation de l'option) : elle remplace le global, jamais ne s'y ajoute. Le bouton « Oublier le décalage appris » de l'onglet **Overlay** et `overlayrics reset-learned-offset [--all]` l'effacent sans changer le global courant.

---

## Performances et animations (0.6.0)

Les budgets visés sont **60–144 fps sans image sautée**, **moins de 2 % d'un cœur CPU au repos** et **moins de 150 Mo de RAM**. Ils n'ont pas pu être mesurés sur GPU réel dans la machine de développement (Mesa llvmpipe logiciel seulement) : voici la méthode de mesure à appliquer sur la session KDE.

```bash
# 1. GPU et version réellement utilisés
overlayrics diagnostics | grep -E '"version"|"gpu"'

# 2. CPU et RAM : lancer une chanson avec paroles pendant 2 min, puis
#    relever trois échantillons espacés de 20 s (au repos et pendant la chanson)
ps -o pid,%cpu,rss,etime,cmd -C overlayrics

# 3. Fluidité : enregistrer 10 s de l'écran à 120 fps avec l'overlay visible
#    pendant un passage rapide (OBS, ou wf-recorder -r 120), puis vérifier
#    les horodatages des images :
wf-recorder -r 120 -c libx264 -f /tmp/overlayrics-120fps.mp4
ffprobe -v error -select_streams v:0 -show_entries frame=pts_time \
  -of csv=p=0 /tmp/overlayrics-120fps.mp4 | \
  python3 -c 'import sys; t=[float(x) for x in sys.stdin]; d=[b-a for a,b in zip(t,t[1:])]; print("images", len(t), "écart max ms", round(max(d)*1000,2), "images > 12 ms", sum(x>0.012 for x in d))'
```

- **CPU** : `%CPU` de `ps` est exprimé pour un cœur (100 = un cœur plein). L'objectif « < 2 % d'un cœur » correspond donc à `%CPU` < 2 au repos (overlay visible, sans animation) ; pendant une chanson, noter la valeur sans juger d'objectif.
- **RAM** : colonne `rss` en Kio ; l'objectif est < 150 000 Kio (≈ 150 Mo).
- **FPS** : l'écart entre deux images d'une capture 120 fps doit rester ≤ 12 ms (au plus 1 image sautée isolée) ; `overlayrics render --sequence` reste la référence de comparaison hors écran.
- **Animations** : refaire l'étape 3 (Défilement, Panneau latéral, Karaoké) et vérifier aussi `OVERLAYRICS_REDUCED_MOTION=1 overlayrics restart` (ou `AnimationDurationFactor=0` dans `[KDE]` de `~/.config/kdeglobals`) : l'échelle des lignes, l'oscillation, la vague de lettres et les points instrumentaux doivent disparaître, le balayage, le halo, les fondus et le défilement rester (transmis au moteur Braccato en 0.9.0).
- **Référence A/B (0.9.0)** : la référence n'est plus Chrome ni `@braccato/core` 1.22.0 mais l'exemple `render` de `braccato-core-rs` (révision épinglée) ; commandes, thème et chiffres attendus dans `docs/ANIMATION_REFERENCE.md`.
- **Rendu hors écran** : `overlayrics render --lyrics fichier.ttml --time 15900 --out frame.png` (ou `--sequence 13000:17150:120 --out dossier`) permet de comparer une image ou une séquence sans compositeur.

## Animation Braccato et fluidité (0.9.0)

Depuis la 0.9.0, les paroles sont dessinées par le moteur Rust de Better Lyrics (`braccato-core-rs`) dans un fil dédié, et la cadence vient des callbacks `frame` du compositeur. Lancer le démon avec journal détaillé :

```bash
overlayrics --debug run 2>&1 | tee /tmp/overlayrics-debug.log
# ou, si le démon tourne déjà : overlayrics quit puis la commande ci-dessus
```

- **Rendu** : joue un morceau synchronisé mot à mot. Défilement : 3 à 5 lignes, la ligne active en blanc avec balayage, halo et vague de lettres, les voisines atténuées. Panneau latéral : pochette, titre, artiste en haut, paroles dans la zone sous le titre ; sur une ligne qui sort en haut de la zone, elle est coupée net (le moteur ne met pas de fondu en bord de zone). Karaoké : une ligne active centrée en bas de la zone, la suivante arrive par le bas, la précédente part. Vérifie aussi une synchronisation par ligne (LRC simple) : la ligne est balayée d'un bloc.
- **Journal** : toutes les 10 s, une ligne `rendu des paroles Braccato` (`debug`) donne `avg_render_ms` et `builds`. En lecture continue, `builds` reste constant (un seul moteur) ; il augmente au changement de morceau, de style, de taille de police, d'échelle ou de mouvement réduit. Un `warn` `intervalle entre images au-delà de 1,5 rafraîchissement` ne doit pas apparaître pendant une minute de lecture (sinon noter la ligne et l'heure).
- **Pause** : mets en pause en pleine ligne → l'image se fige (plus de balayage ni de défilement), le CPU du démon redescend. Reprends → ça repart de la position exacte. En pause, avance ou recule dans le lecteur (barre de position) → l'image figée doit se redessiner à la nouvelle position, sans lancer la lecture.
- **Saut en lecture** : clique à un autre endroit de la barre de position → l'overlay rejoint la nouvelle ligne en un rafraîchissement environ, sans passer par les lignes intermédiaires à l'écran.
- **Changement de morceau** : morceau suivant → nouvel ensemble de lignes, pas de résidu du morceau précédent, pas de gel prolongé (le moteur est recréé et préchauffé dans le fil de paroles) ; le journal montre `builds` qui augmente.
- **Changement de taille** : mode édition, redimensionne l'overlay (poignée en bas à droite) et change la taille du texte à la molette → les lignes se replacent dans la nouvelle zone et à la nouvelle taille ; le journal montre `builds` qui augmente quand la taille de police change, pas quand seule la taille de la fenêtre change. Passe aussi d'un style à l'autre (`overlayrics style karaoke`, `scroll`, `panel`).
- **Limite d'images** : règle `[general] fps_limit` sur 30 (par exemple `overlayrics show-config`, édite `~/.config/overlayrics/config.toml`, puis `overlayrics restart`), sur un écran 60 Hz : le mouvement est visiblement à 30 images par seconde environ, sans à-coups ni image en double, et sans avertissement dans le journal. Remets 60 après le test. Sur un écran 120 Hz à 60 fps, une image est présentée un callback sur deux.
- **Mouvement réduit** : `OVERLAYRICS_REDUCED_MOTION=1 overlayrics restart` (ou `AnimationDurationFactor=0` dans `[KDE]` de `~/.config/kdeglobals`) → plus d'échelle des lignes, d'oscillation, de vague de lettres ni de points animés ; balayage, halo et défilement restent.
- **Interligne et contour (0.9.1)** : onglet Apparence, section **Texte**, déplace le curseur « Interligne » (plage 0,9 à 2,0 ; par exemple 1,0 puis 1,8) → l'espacement entre les lignes des paroles change tout de suite sur l'overlay, sans redémarrage ; le journal montre `builds` qui augmente. Section **Contour du texte** : coche « Contour pour la lisibilité sur les fonds clairs » puis règle « Épaisseur du contour » (plage 0,5 à 6 px ; par exemple 1,5 puis 4) → le contour noir autour des glyphes s'épaissit visiblement ; décoche la case → il disparaît ; recoche → il revient. L'en-tête et le crédit gardent le même contour.
- **Défilement sans retour (0.9.1)** : en Défilement et en Panneau latéral, regarde passer plusieurs phrases d'affilée → la vue glisse une seule fois vers la phrase suivante, en douceur, et ne saute plus vers l'avant puis ne revient plus à la position précédente au début de la phrase. En Karaoké, le passage d'une ligne à l'autre est inchangé.
- **Sans compositeur / hors écran** : `overlayrics render --lyrics fichier.lrc --time 27526 --out frame.png --style scroll` (ou `karaoke`, `panel`) vérifie le même rendu que l'overlay (chrome Overlayrics + couche Braccato composée) sans lancer de session Wayland ; `--outline-width 4` règle l'épaisseur du contour et `--no-outline` le désactive.

## Ce qu'il faut m'envoyer si quelque chose ne marche pas

À la fin des tests (ou dès qu'un problème apparaît) :

```bash
overlayrics diagnostics > /tmp/overlayrics-diag.json
overlayrics status > /tmp/overlayrics-status.txt
{
  echo "SESSION=$XDG_SESSION_TYPE WAYLAND=$WAYLAND_DISPLAY DESKTOP=$XDG_CURRENT_DESKTOP"
  echo "--- kscreen ---"
  kscreen-doctor -o 2>&1 | head -40
  echo "--- version ---"
  overlayrics --version
  echo "--- config ---"
  overlayrics show-config
} > /tmp/overlayrics-env.txt
ls -l /tmp/overlayrics-diag.json /tmp/overlayrics-status.txt /tmp/overlayrics-env.txt /tmp/overlayrics-debug.log
```

Envoie ces quatre fichiers (ou colle leur contenu), avec pour chaque étape :

- le numéro de l'étape et ce que tu as vu à l'écran (une capture d'écran aide beaucoup) ;
- le message d'erreur exact du terminal, s'il y en a un ;
- pour l'étape 5 : `Échap` fonctionne ou non, et si le déplacement suit bien la souris ;
- pour l'étape 7 : la sortie de `overlayrics diagnostics | grep -A 60 '"shortcuts"'`.

Pour arrêter proprement à la fin : `overlayrics quit` (ou Ctrl+C dans le terminal du démon).
