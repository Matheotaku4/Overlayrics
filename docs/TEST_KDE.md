# Tester Overlayrics sur KDE Plasma 6

Guide pas à pas pour valider l'application sur une vraie session KDE Plasma 6 (Wayland).
Fais les étapes dans l'ordre. Note ce que tu observes à chaque étape. Si quelque chose ne correspond pas, garde les journaux (dernière section) et envoie-les.

Toutes les commandes se lancent dans un terminal **Konsole ouvert dans ta session Plasma** (pour hériter de `WAYLAND_DISPLAY`, `XDG_RUNTIME_DIR` et `DBUS_SESSION_BUS_ADDRESS`).

---

## Étape 0 — Compiler et installer

```bash
cd ~/Overlayrics            # adapte le chemin de ton clone
git pull
rustc --version             # 1.89 ou plus récent requis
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
  - `paroles : <source> · <format> · N lignes` (par exemple `LRCLIB · LRC enrichi`, `Unison · TTML`, `Better Lyrics API · TTML`) ;
  - ou `paroles : recherche en cours…`, puis `Aucune source n'a trouvé de paroles…` / une erreur réseau par source.
- Terminal 1 : `nouveau morceau`, `recherche automatique des paroles`, puis `paroles chargées` et/ou `paroles trouvées dans le cache`, `pochette récupérée`.
- Écran : l'overlay affiche titre + artiste en en-tête, les paroles se remplacent aux lignes « En attente… ». Pendant la lecture :
  - la ligne active est dans la couleur d'accent (blanc par défaut) : les mots pas encore chantés restent à 40 % d'opacité et chaque mot passe à pleine opacité avec un balayage progressif à bord doux (0,5 em de la police) ; le mot chanté monte doucement de 0,05 em et garde sa hauteur ;
  - un mot tenu (au moins 1 s, 2 à 7 lettres, ou toute longueur en japonais, coréen ou chinois) reçoit l'emphase : chaque lettre s'élève et grossit en cascade (jusqu'à +12 %) avec un halo, puis retombe ; le dernier mot de la ligne a un effet renforcé ;
  - si la source est synchronisée ligne (LRC simple, comme « Let's Dance »), les instants des mots sont estimés par le nombre de syllabes sur la durée de la ligne : le balayage est le même que pour une source mot à mot ;
  - dans les styles Défilement et Panneau latéral, la ligne qui cesse d'être active s'éteint en fondu sur 400 ms pendant que le défilement, par ressort amorti, amène la suivante et la place à 35 % de la hauteur en Défilement (40 % en Panneau latéral) ;
  - les autres lignes sont atténuées de part et d'autre (60 % au plus proche, puis 42, 30, 20, 14 %), floutées de 1 à 5 px (à l'échelle de la police) et à 97 % d'échelle ; au changement de ligne, l'opacité, le flou et l'échelle glissent vers leur nouvelle valeur en 400 ms ;
  - les lignes inactives sont plus discrètes ; le crédit de la source apparaît en bas ;
  - des points animés apparaissent pendant les passages instrumentaux (trous de plusieurs secondes).
- Pause → l'affichage se fige. Reprise → il continue. Avance/retour rapide dans le lecteur → les paroles se recalent (saut direct pour un grand déplacement, ajustement doux pour un petit écart).
- Morceau suivant → nouvelles paroles automatiquement, nouvelle pochette.

Réglages de décalage du morceau :

```bash
overlayrics track-offset +50
overlayrics track-offset -50
overlayrics set-track-offset -100
overlayrics reset-track-offset
```

**À observer** : les paroles avancent/retardent de la valeur demandée pour ce morceau uniquement ; `reset-track-offset` remet à 0 ; la valeur persiste si tu changes de morceau puis reviens.

**Si aucune parole n'est trouvée** : continue vers l'étape 8 (onglet **Sources & paroles**) pour chercher manuellement, et note les messages d'erreur par source affichés par `overlayrics status`.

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
| `scroll` | 760 × 440 | 3 à 5 lignes, la ligne active reste au centre et les autres défilent avec un ressort amorti (style Apple Music) |
| `panel` | 660 × 580 | panneau latéral : pochette en haut, titre, artiste, puis les paroles |

En style `panel`, vérifie que la pochette s'affiche (celle du lecteur, sinon récupérée en ligne en quelques secondes — ligne `pochette récupérée` dans le journal). Vérifie aussi que les couleurs d'accent (texte chanté, texte non chanté, chœurs, halo) suivent la pochette en mode automatique ; le fond, lui, reste la couleur sombre configurée (`colors.background`).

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
   - `Choisir des paroles…` : ouvre la fenêtre de réglages sur l'onglet **Sources & paroles**.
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

**Si un raccourci ne réagit pas** : vérifie d'abord que `~/.local/share/applications/io.github.matheotaku4.Overlayrics.desktop` existe (étape 0), puis note le message d'erreur éventuel dans `diagnostics` (`shortcuts[].error`) et si KDE a affiché une fenêtre de confirmation. En attendant, les commandes CLI (`overlayrics toggle`, `overlayrics edit`, `overlayrics offset +50`, `overlayrics next`, `overlayrics style`) remplissent les mêmes fonctions.

---

## Étape 8 — Fenêtre de réglages et aperçu immédiat

```bash
overlayrics settings
```

**À observer** : une fenêtre `Overlayrics — Réglages` s'ouvre (thème sombre). En-tête : `● démon connecté`, le morceau en cours, les boutons `Masquer / Afficher l'overlay` et `Mode édition`. Les modifications doivent s'appliquer **immédiatement** à l'overlay, sans bouton « Appliquer ».

- **Général** : change le style → l'overlay change de forme tout de suite. Teste position (préréglages), marges, taille personnalisée, police, taille du texte, interligne, opacité, limite d'images par seconde, masquer en pause / sans paroles, décalage global ±50, décalage du morceau ±50, lecteur préféré (la liste des lecteurs détectés doit apparaître ; choisis « Automatique » pour revenir).
- **Apparence** : fond, opacité du fond, rayon des coins, contour et épaisseur, afficher ou masquer titre, crédit, points instrumentaux, pochette. Chaque case doit se voir tout de suite sur l'overlay.
- **Couleurs** : mode Automatique (palette de la pochette) / Personnalisé. Passe en Personnalisé, change l'accent et la couleur du texte chanté : l'overlay suit immédiatement. `Couleurs par défaut` restaure les réglages.
- **Sources & paroles** :
  - active/désactive une source, réordonne avec ▲ ▼ ;
  - champ « Clé API Better Lyrics » (facultatif) ;
  - **Recherche manuelle** : tape `titre artiste` puis `Rechercher` → une liste de candidats apparaît avec source, format de synchronisation, durée, score et un extrait. `Aperçu` affiche un extrait ; `Choisir` applique le candidat à l'overlay ; `Alternative suivante` passe au candidat suivant ;
  - **Import** : crée un petit fichier de test puis importe-le :
    ```bash
    printf '[00:00.00]Première ligne importée\n[00:02.50]Deuxième ligne importée\n' > /tmp/test-overlayrics.lrc
    ```
    Saisis `/tmp/test-overlayrics.lrc` dans le champ puis `Importer`. **Attendu** : l'overlay affiche ces deux lignes et la source `Fichier local`.
  - `Pas de paroles pour ce morceau` : l'overlay affiche `Pas de paroles pour ce morceau` (ou se masque si l'option « masquer sans paroles » est cochée).
  - `Oublier le choix manuel` : l'overlay reprend la recherche automatique.
- **Raccourcis** : décoche « Activer les raccourcis globaux » → les raccourcis ne réagissent plus et l'onglet affiche `désactivé` ; recoche → ils se relient à nouveau. Change un déclencheur (ex. `LOGO+SHIFT+F6` pour `toggle`), puis appuie sur `Entrée` ou clique ailleurs dans la fenêtre → l'état `lié : …` se met à jour et la nouvelle combinaison fonctionne.
- **Mises à jour** : l'onglet affiche la version installée (`0.3.0`), la dernière version publiée et la date de la dernière vérification (la vérification automatique a lieu au démarrage). `Vérifier maintenant` interroge GitHub sans rien installer : le message doit indiquer soit `Overlayrics est à jour (version 0.3.0)`, soit `Mise à jour X.Y.Z disponible`. Si une version plus récente est publiée (après le tag `vX.Y.Z` et la fin du workflow de release), `Installer la mise à jour` télécharge l'archive, vérifie `SHA256SUMS`, remplace l'exécutable puis active `Redémarrer Overlayrics` ; le redémarrage relance le démon avec la nouvelle version (vérifie `overlayrics --version`). En CLI : `overlayrics update --check`, puis `overlayrics update` et `overlayrics restart` si une version est disponible. Décoche « Rechercher les nouvelles versions automatiquement » → `overlayrics show-config | grep -A1 '\[update\]'` montre `auto = false` et aucune vérification automatique ne part au démarrage suivant.
- **Cache & diagnostic** : statistiques du cache, `Vider le cache des paroles` (les choix manuels et décalages sont conservés), GPU, état de l'overlay, liste des lecteurs détectés.
- Ferme la fenêtre : l'overlay continue de fonctionner. Rouvre-la : les valeurs sont toujours là. Puis :
  ```bash
  overlayrics quit
  overlayrics --debug run 2>&1 | tee /tmp/overlayrics-debug.log
  ```
  **Attendu** : après redémarrage, les réglages (style, position, couleurs…) sont conservés.

---

## Étape 9 — Robustesse (optionnel mais utile)

- **Sans réseau** : active le mode avion, lance un morceau qui n'est pas en cache → l'application ne doit pas planter ; l'overlay affiche un message d'erreur ou `Aucune parole trouvée` ; rétablis le réseau puis `Overlayrics` doit pouvoir retrouver les paroles au morceau suivant (ou via `Alternative suivante` / `Réglages → Rechercher`).
- **Arrêt du lecteur** en pleine lecture → l'overlay revient à `En attente de musique…` sans plantage.
- **Écran** : `overlayrics show-config | grep output`. Si tu as plusieurs écrans, mets le nom de la sortie voulue dans **Général → Écran** (par exemple `DP-1`, `HDMI-A-1` ; `kscreen-doctor -o` les liste) et vérifie que l'overlay se place sur cet écran.
- **Démarrage automatique** : `overlayrics autostart on`, puis vérifie la présence de `~/.config/autostart/overlayrics.desktop`. Tu peux aussi tester le service utilisateur fourni :
  ```bash
  install -Dm644 packaging/overlayrics.service ~/.config/systemd/user/overlayrics.service
  systemctl --user daemon-reload && systemctl --user enable --now overlayrics.service
  systemctl --user status overlayrics.service --no-pager
  ```

---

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
