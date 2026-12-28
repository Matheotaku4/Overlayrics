# Overlayrics

![Bannière Overlayrics](docs/assets/banner.png)

Paroles synchronisées en surimpression pour **KDE Plasma 6 (Wayland)**. Overlayrics affiche les paroles animées du morceau en cours par-dessus toutes les fenêtres, y compris un jeu en plein écran, sans voler le focus clavier, sans intercepter les clics et sans injecter quoi que ce soit dans le jeu.

Application **100 % Rust native** : pas d'Electron, pas de Tauri, pas de webview. Le rendu passe par `wgpu` et `cosmic-text`, la surface par `wlr-layer-shell`, les médias par D-Bus (`zbus`), le tray par StatusNotifierItem (`ksni`) et les réglages par `egui`/`eframe` dans un processus séparé.

Site officiel (en anglais) : [matheotaku4.github.io/Overlayrics](https://matheotaku4.github.io/Overlayrics/). Licence : **GPL-3.0-or-later**. Voir [LICENSE](LICENSE). Notes de version 0.8.0 : [docs/RELEASE_NOTES_v0.8.0.md](docs/RELEASE_NOTES_v0.8.0.md).

---

## Aperçus

![Style Défilement : paroles blanches en surimpression au bas d'un bureau KDE Plasma 6, animation Better Lyrics](docs/assets/overlay-defilement.png)

| Panneau latéral | Réglages — onglet Apparence (préréglages) |
| --- | --- |
| ![Style Panneau latéral : pochette, titre, artiste et paroles blanches](docs/assets/panneau-lateral.png) | ![Onglet Apparence des réglages : préréglages, texte, fond, contour et éléments affichés](docs/assets/reglages-apparence.png) |

| Animation Better Lyrics (par défaut) | Préréglage Minimal (jeu) |
| --- | --- |
| ![Animation Better Lyrics : balayage par mot en blanc, halo, vague de lettres et lignes voisines atténuées](docs/assets/animation-better-lyrics.png) | ![Préréglage Minimal : petites paroles blanches de 26 px sans fond par-dessus un jeu](docs/assets/preset-minimal.png) |

| Réglages — onglet Mises à jour |
| --- |
| ![Onglet Mises à jour des réglages](docs/assets/reglages-mises-a-jour.png) |

Ces images sont des illustrations créées pour le README (maquettes), pas des captures d'écran : le rendu réel dépend de la police, du thème, du lecteur et du morceau. Les paroles, le morceau et l'artiste montrés sont inventés.

---

## Fonctions

- **Détection automatique de la musique** : MPRIS sur le bus de session et `org.bluez.MediaPlayer1` sur les bus système et session (téléphone ou casque connecté en Bluetooth). Plusieurs lecteurs : priorité à celui qui joue, choix manuel possible dans les réglages.
- **Horloge de synchronisation robuste** : horloge interne monotone, extrapolation entre deux mesures au rythme de lecture MPRIS (`Rate`), positions figées ignorées (un lecteur qui répète la même position ou renvoie toujours 0 ne bloque plus l'affichage), recalage progressif sans saccade quand la position Bluetooth arrive, gestion de la pause, du changement de morceau et des sauts.
- **Décalage automatique selon la vraie sortie du lecteur** : PipeWire, lu avec l'outil officiel `pw-dump`, fournit la latence des puits de sortie, les flux de lecture et les liens entre nœuds. Le flux du lecteur MPRIS est rapproché du nom de son application, de son binaire ou de son nœud, puis suivi jusqu'au puits auquel il est réellement lié (repli : la sortie par défaut). Le délai `Delay` du transport BlueZ actif (D-Bus) sert pour le Bluetooth et de repli sans PipeWire ; pour un lecteur BlueZ (téléphone qui diffuse vers ce PC), la plus grande des deux mesures est retenue, jamais la somme. La valeur, plafonnée à 2 s, est figée au début du morceau, à la pause et à la reprise, au changement de sortie ou de lecteur et à l'activation de l'option : une fluctuation de quelques millisecondes ne déplace pas les paroles au milieu d'une ligne.
- **Apprentissage du décalage manuel par sortie** : chaque changement manuel du décalage global pendant un morceau (CLI, boutons ±50 ms, champ des réglages) retient la valeur résultante du décalage global comme échantillon du morceau pour la sortie réellement utilisée (`pipewire:<puits>` ou `bluez:<appareil>`) ; un nouveau changement sur le même morceau remplace son échantillon. Les décalages par morceau ne sont jamais appris (et quand un décalage par morceau est présent, le décalage global n'est pas enregistré ; un échantillon déjà posé sur ce morceau est retiré). La valeur apprise est la médiane des 3 à 5 derniers morceaux distincts, à condition qu'au moins 3 échantillons soient à ±150 ms de la médiane ; une médiane inférieure à 10 ms est ramenée à zéro et le résultat est plafonné à ±500 ms. Au recalage (début d'un morceau, changement de sortie ou de lecteur, activation de l'option), cette valeur est **écrite dans le décalage global** : elle remplace le décalage global au lieu de s'y ajouter, et s'ajoute au seul décalage automatique (total `auto + global + morceau`, sans double comptage). Un réglage manuel fait pendant un morceau n'est pas annulé par une pause ou une reprise. Oubli par sortie (`overlayrics reset-learned-offset`) ou pour toutes les sorties (`--all`), sans changer le décalage global courant.
- **Décalage manuel** : décalage global par pas de 50 ms et décalage mémorisé par morceau en complément. Aucune fonction « cliquer pour avancer ».
- **Trois styles** :
  - **Karaoké** : 1 à 2 lignes, discret.
  - **Défilement** : 3 à 5 lignes qui défilent avec transitions fluides.
  - **Panneau latéral** : pochette, titre, artiste et paroles.
- **Animation des paroles : moteur DOM Better Lyrics** (portage fidèle en Rust pur du moteur DOM/WAAPI `@braccato/core` 1.22.0 et du thème par défaut de Better Lyrics 3.2.0.3 ; constantes, formules et sources épinglées dans [docs/ANIMATION_REFERENCE.md](docs/ANIMATION_REFERENCE.md), mesures A/B dans [docs/AB_REPORT.md](docs/AB_REPORT.md)). Le texte est toujours blanc, sans extraction de couleur automatique :
  - balayage progressif par mot en masque glissant (easing linéaire ; bord avant −0,2 → 1,4 et bord arrière −0,1 → 1,5 en largeurs de mot, soit un bord doux de 10 % ; départ 10 % avant le mot et durée 1,6 × celle du mot) ; halo `drop-shadow` blanc à 50 % d'opacité sur `max(1,2 s, 1,2 × durée du mot)` (`ease`), rayon de 0,8rem à zéro sur une police de 3rem (0,8/3 em) ;
  - vague de lettres en cascade sur chaque mot : soulèvement `translateY(-0,06em)` au pic à 40 %, retombée à `translateY(-0,05em)`, durée 0,9 s, `ease-in-out`, maintenu jusqu'à la fin du mot ; une note longue (plus de 1,5 s) ajoute une emphase `scale(1.08)` sur les deux axes de chaque lettre ; oscillation du mot actif `scaleX(1.025)` + `translateX(0.05em)` (pic à 12,5 %, retour à 75 %, 1 s, easings `ease` / `ease-in-out` / `ease-out`) ;
  - ligne active à l'échelle 1, ligne au repos à 0,95 (transition `ease` de 166 ms : la ligne qui commence grandit de 0,95 à 1, l'ancienne revient à 0,95 quand la suivante commence) ; origine `left center` (à droite pour RTL et agents v2/v3, au centre pour v1000) ;
  - focus des lignes voisines (listes du thème MaterialPulse) : opacité 1 / 0,9 / 0,73 / 0,48 / 0,25 (0,78 / 0,45 / 0,21 pour les lignes déjà chantées), flou 0 / 0 / 0 / 0,4 / 1 px à 40 px de police (plafonné à 6,25 px) ; la classe de focus suit `focusLines` du moteur (0,5 s de décalage de scroll et 0,54 s d'avance) et les transitions d'opacité et de flou durent 360 ms `ease-in-out` ; l'opacité multiplie toute la ligne, halo et surlignage compris ; au repos, le texte est blanc à 30 % d'opacité ;
  - surlignage : fondu d'entrée de 330 ms `ease`, fondu de sortie de 500 ms `ease` ; paroles synchronisées par ligne : un mot toutes les 50 ms, chacun en fondu sur 330 ms avec halo, oscillation et vague de lettres ;
  - défilement à courbes additives par ligne (jamais une translation globale) : durée 750 + ln(2)·80 + 20 ≈ 825 ms pour la ligne active, 750 + min(i, 6)·20 ms pour les lignes au-dessus, 750 + ln(i + 2)·80 + (i + 1)·20 ms en dessous, courbe `cubic-bezier(0.86, 0, 0.2, 1)` puis `linear` en fin, écartement `min(1, pas / distance)` ; cible calculée à l'horloge de scroll (temps + 0,5 s, lookahead 0,54 s, seuil de fin de ligne 0,5 s, deadband 2 px, préparation 120 ms), engagée 0,5 s avant le début de la ligne, ligne d'ancre placée à 37 % de la hauteur en Défilement et 40 % en Panneau latéral, marge basse calculée comme le moteur pour que la dernière ligne atteigne la cible ;
  - mouvement réduit : `OVERLAYRICKS_REDUCED_MOTION=1` (ou `0` pour forcer) sinon `[KDE] AnimationDurationFactor <= 0` dans `~/.config/kdeglobals` coupe l'échelle des lignes, l'oscillation, la vague de lettres et les points instrumentaux ; balayage, halo, fondus et défilement restent actifs ;
- **Préréglages** (onglet **Apparence**, `overlayrics preset`, appliqués immédiatement et enregistrés) :
  - **Par défaut** : `better_lyrics` — **Better Lyrics (par défaut)** : texte blanc, 44 px, interligne 1,25, opacité 97 %, fond translucide à 42 %, coins arrondis 22 px, contour 1,5 px ; c'est le réglage d'usine ;
  - **Taille** : `size_small` Petit (30 px), `size_normal` Normal (44 px), `size_large` Grand (60 px) ;
  - **Opacité** : `opacity_normal` Normale (overlay 97 %, fond 42 %), `opacity_light` Légère (90 % / 22 %), `opacity_none` Sans fond (100 % / 0 %) ;
  - **Jeu** : `minimal` — **Minimal (jeu)** : paroles de 26 px, interligne 1,15, pas de fond (`background = false`, opacité 0), coins carrés, contour renforcé (2,5 px), sans titre, sans pochette ; crédit et points instrumentaux conservés.
- **Sources de paroles modulaires** : Better Lyrics API (clé `X-API-Key` facultative), Unison, LRCLIB, YouLyPlus (LyricsPlus, API KPoe) et lrc.red. Activation et ordre configurables. Les formats TTML (syllabe, mot, chœurs, duos, ruptures), LRC, LRC enrichi, KPoe (YouLyPlus) et texte simple sont convertis vers un modèle interne unique. La synchronisation la plus fine n'est retenue que si la durée et l'artiste correspondent ; aucune synchronisation mot à mot n'est inventée pour du texte brut.
- **Choix manuel** : recherche sur toutes les sources, candidats avec aperçu, sélection, import d'un fichier `.lrc` ou `.ttml`, option « pas de paroles ». Le choix est mémorisé pour le morceau.
- **Pochette** : pochette du lecteur si elle existe, sinon iTunes Search API puis Cover Art Archive. Aucune couleur n'est extraite de la pochette : le texte reste blanc (look Better Lyrics) et le fond garde sa teinte sombre fixe.
- **Contrôle** : icône tray (afficher/masquer, mode édition, choisir les paroles, réglages, quitter), raccourcis globaux par portail XDG `GlobalShortcuts`, sous-commandes CLI à lier soi-même dans KDE, fenêtre de réglages avec aperçu immédiat.
- **Mode édition** : l'overlay accepte la souris pour le déplacer, le redimensionner (poignée en bas à droite) et changer la taille du texte à la molette. `Échap`, le raccourci ou le menu rendent les clics traversants.
- **Sobriété** : aucun rendu quand l'overlay est masqué ou à l'arrêt ; rendu cadencé par les frame callbacks et un minuteur armé uniquement pendant la lecture ; cache disque pour les paroles et les pochettes ; tolérance aux pannes réseau, D-Bus, Wayland et GPU.

---

## Prérequis

- **KDE Plasma 6 sur Wayland** (KWin), avec le protocole `wlr-layer-shell`.
- **Vulkan** ou **OpenGL ES / EGL** fonctionnel pour `wgpu`.
- **D-Bus** de session (MPRIS, tray, portail) et bus système (BlueZ).
- **PipeWire** (facultatif) : l'outil `pw-dump` (fourni par PipeWire) permet de lire la latence de la sortie par défaut, les flux de lecture et leurs liens vers les puits réels. Sans lui, seul le délai BlueZ est utilisé.
- **Portail XDG GlobalShortcuts** (`xdg-desktop-portal-kde`) pour les raccourcis globaux. Facultatif : tout reste utilisable sans lui.
- **Polices système** installées (dont une police couvrant le japonais, le coréen, le chinois et les emojis si nécessaire).
- Pour compiler : Rust **1.89 ou plus récent** (édition 2021), `pkg-config` et `libwayland-dev`.

---

## Installation

### Depuis les sources

```bash
git clone https://github.com/Matheotaku4/Overlayrics.git
cd Overlayrics
cargo build --release --locked -p overlayrics
mkdir -p ~/.local/bin ~/.local/share/applications
install -Dm755 target/release/overlayrics ~/.local/bin/overlayrics
install -Dm644 packaging/io.github.matheotaku4.Overlayrics.desktop ~/.local/share/applications/io.github.matheotaku4.Overlayrics.desktop
```

Le fichier `.desktop` donne l'identifiant d'application `io.github.matheotaku4.Overlayrics`, requis par le portail GlobalShortcuts pour lier les raccourcis globaux. Sans lui, les raccourcis ne peuvent pas être liés (les autres fonctions marchent).

Pour un accès système (et pour le service utilisateur fourni) :

```bash
sudo install -Dm755 target/release/overlayrics /usr/bin/overlayrics
sudo install -Dm644 packaging/io.github.matheotaku4.Overlayrics.desktop /usr/share/applications/io.github.matheotaku4.Overlayrics.desktop
```

### Paquet de release

Le workflow [`.github/workflows/release.yml`](.github/workflows/release.yml) se déclenche sur chaque tag `v*` (par exemple `v0.8.0`). Il vérifie que le tag correspond à la version de `Cargo.toml`, lance les tests, compile en mode release, puis publie une archive `overlayrics-vX.Y.Z-x86_64-linux.tar.gz` avec `SHA256SUMS` :

```bash
git tag v0.8.0 && git push origin v0.8.0   # déclenche la release
```

Le workflow accepte aussi une branche nommée `vX.Y.Z` (par exemple `v0.8.0`) : il vérifie la version de `Cargo.toml`, lance les tests, construit et publie la release, crée le tag `vX.Y.Z` sur le commit poussé s'il manque, puis supprime la branche. C'est utile quand l'outil de développement ne permet pas de pousser de tag.

```bash
tar -xzf overlayrics-v0.8.0-x86_64-linux.tar.gz
cd overlayrics-v0.8.0-x86_64-linux
install -Dm755 overlayrics ~/.local/bin/overlayrics
install -Dm644 io.github.matheotaku4.Overlayrics.desktop ~/.local/share/applications/io.github.matheotaku4.Overlayrics.desktop
```

La mise à jour automatique intégrée (voir plus bas) télécharge cette même archive et vérifie `SHA256SUMS`.

### Arch Linux

Un `PKGBUILD` est fourni dans [`packaging/PKGBUILD`](packaging/PKGBUILD) :

```bash
cd packaging && makepkg -si
```

### Démarrage automatique

- Depuis les réglages (onglet **Overlay**) ou en ligne de commande : `overlayrics autostart on` crée `~/.config/autostart/overlayrics.desktop`.
- Ou avec le service utilisateur fourni :

```bash
install -Dm644 packaging/overlayrics.service ~/.config/systemd/user/overlayrics.service
systemctl --user daemon-reload
systemctl --user enable --now overlayrics.service
```

---

## Utilisation

Lancez le démon, puis l'application vit en arrière-plan avec son icône dans la zone de notification :

```bash
overlayrics run          # démon : overlay, tray, raccourcis globaux, IPC
overlayrics settings     # fenêtre de réglages (processus séparé)
overlayrics status       # état courant
```

- **Clic gauche sur l'icône** : afficher ou masquer l'overlay.
- **Clic droit** : Afficher / masquer, Mode édition, Choisir des paroles…, Réglages…, Quitter.
- Le démon est unique : relancer `overlayrics run` alors qu'il tourne déjà affiche simplement l'overlay.
- Sans session Wayland, le démon reste lancé et répond en IPC ; l'erreur est visible dans `overlayrics status` et `overlayrics diagnostics`.

### Ligne de commande

Options globales : `--debug` (journal détaillé sur stderr), `--json` (sortie JSON).

| Commande | Effet |
| --- | --- |
| `overlayrics toggle` / `show` / `hide` | Affiche ou masque l'overlay |
| `overlayrics edit` | Entre ou sort du mode édition |
| `overlayrics offset +50` / `-100` | Décale les paroles (décalage global, enregistré pour l'apprentissage par sortie) |
| `overlayrics set-offset -150` | Règle le décalage global en ms |
| `overlayrics track-offset +50` | Décale le morceau en cours |
| `overlayrics set-track-offset -100` | Règle le décalage du morceau en ms |
| `overlayrics reset-track-offset` | Annule le décalage du morceau |
| `overlayrics reset-learned-offset` | Oublie le décalage appris pour la sortie audio courante |
| `overlayrics reset-learned-offset --all` | Oublie le décalage appris pour toutes les sorties audio |
| `overlayrics style karaoke\|scroll\|panel` | Change de style (`overlayrics style` seul = style suivant) |
| `overlayrics preset` / `overlayrics preset <nom>` | Liste les préréglages ou applique l'un d'eux (`better_lyrics`, `size_small`, `size_normal`, `size_large`, `opacity_normal`, `opacity_light`, `opacity_none`, `minimal`) |
| `overlayrics lyrics next` (ou `next`) | Alternative de paroles suivante |
| `overlayrics search <titre artiste>` | Recherche manuelle sur toutes les sources actives |
| `overlayrics lyrics import <fichier.lrc\|.ttml>` (ou `import`) | Importe un fichier local pour le morceau en cours |
| `overlayrics no-lyrics` / `clear-lyrics` | Marque « pas de paroles » / oublie le choix manuel |
| `overlayrics status` | Résumé de l'état courant (décalages global, morceau, sortie auto et appris) |
| `overlayrics watch` | Suit les changements d'état (une ligne par événement) |
| `overlayrics players` | Liste les lecteurs média détectés |
| `overlayrics select-player <id>` / `--auto` | Choisit le lecteur prioritaire / revient à l'automatique |
| `overlayrics diagnostics` | Diagnostic complet en JSON (GPU, Wayland, horloge, décalage automatique et sortie réelle du lecteur, apprentissage, cache, raccourcis, mise à jour…) |
| `overlayrics settings [--tab appearance\|overlay\|lyrics\|shortcuts\|updates\|system]` | Ouvre les réglages sur un onglet |
| `overlayrics cache stats` / `cache clear` | Statistiques ou vidage du cache de paroles (les choix, décalages par morceau et décalages appris sont conservés) |
| `overlayrics autostart on\|off\|status` | Lancement au démarrage de la session |
| `overlayrics update --check` | Vérifie la dernière version publiée sur GitHub, sans installer |
| `overlayrics update` | Vérifie puis installe la nouvelle version (archive vérifiée par SHA-256) |
| `overlayrics restart` | Redémarre le démon pour utiliser la version installée |
| `overlayrics config` / `show-config` | Chemin du fichier de configuration / configuration effective en TOML |
| `overlayrics quit` | Arrête le démon |

### Raccourcis globaux

Lorsque le démon démarre, il demande au portail XDG GlobalShortcuts de lier les raccourcis suivants (modifiables dans l'onglet **Raccourcis** et dans les réglages système KDE) :

| Identifiant | Action | Défaut proposé |
| --- | --- | --- |
| `toggle` | Afficher ou masquer l'overlay | `LOGO+SHIFT+F9` |
| `edit` | Activer ou quitter le mode édition | `LOGO+SHIFT+F10` |
| `offset_plus` | Avancer les paroles de 50 ms | `LOGO+SHIFT+F11` |
| `offset_minus` | Retarder les paroles de 50 ms | `LOGO+SHIFT+F12` |
| `next_style` | Style suivant | `LOGO+SHIFT+F7` |
| `next_lyrics` | Paroles suivantes | `LOGO+SHIFT+F8` |

Vous pouvez aussi lier les sous-commandes (`overlayrics toggle`, `overlayrics offset +50`, `overlayrics edit`, etc.) comme raccourcis personnalisés dans les réglages KDE.

Le portail exige un identifiant d'application. Le démon enregistre `io.github.matheotaku4.Overlayrics` au démarrage ; il faut donc que le fichier `io.github.matheotaku4.Overlayrics.desktop` soit installé dans `~/.local/share/applications/` ou `/usr/share/applications/` (voir Installation).

La liaison résiste aux aléas du portail KDE : seules les activations de la session courante déclenchent une action (une session précédente est ignorée), les activations reçues en rafale sont toutes traitées, un changement de déclencheur dans les réglages relie immédiatement la nouvelle combinaison, et si le portail refuse la liaison ou ferme le flux, Overlayrics réessaie toutes les 5 s. L'état (lié, erreur, déclencheur réel) est mis à jour dans `overlayrics status`, `overlayrics diagnostics` et l'onglet **Raccourcis**.

### Mises à jour automatiques

L'onglet **Mises à jour** des réglages (`[update] auto = true` dans la configuration, activé par défaut) lance une vérification au démarrage du démon puis toutes les 6 heures : Overlayrics interroge la dernière release GitHub de `Matheotaku4/Overlayrics` et **signale** la version disponible sans rien installer.

- **Vérifier maintenant** (ou `overlayrics update --check`) : compare la version installée à la dernière version publiée.
- **Installer la mise à jour** (ou `overlayrics update`) : télécharge `overlayrics-vX.Y.Z-x86_64-linux.tar.gz` et `SHA256SUMS`, vérifie l'empreinte SHA-256 de l'archive, extrait le binaire `overlayrics`, puis remplace atomiquement l'exécutable courant (écriture dans un fichier temporaire voisin puis renommage ; un fichier en cours d'exécution peut être remplacé sous Linux).
- **Redémarrer Overlayrics** (ou `overlayrics restart`) : arrête le démon et en relance un avec le nouvel exécutable ; la configuration, le cache et les choix sont conservés.

Si l'exécutable est dans un dossier non inscriptible (par exemple `/usr/bin` avec un paquet système), l'installation s'arrête sur un message clair : utilisez alors le gestionnaire de paquets ou réinstallez dans `~/.local/bin`.

### Mode édition

- Clic gauche et glisser : déplacer l'overlay (la position passe en `custom`).
- Glisser la poignée en bas à droite : redimensionner.
- Molette : taille du texte (±2 px par cran).
- `Échap`, le raccourci `edit`, le menu du tray ou `overlayrics edit` : quitter le mode édition. La surface redevient transparente aux clics.

---

## Réglages

La fenêtre de réglages (`overlayrics settings`) est un processus séparé qui s'abonne au flux IPC du démon : chaque modification est appliquée immédiatement à l'overlay (aperçu instantané).

- **Apparence** (onglet par défaut) : en tête, boutons **Préréglages** (Par défaut : Better Lyrics ; Taille : Petit, Normal, Grand ; Opacité : Normale, Légère, Sans fond ; Jeu : Minimal) ; puis **Texte** (police, taille, interligne, opacité de l'overlay), **Fond** (fond arrondi, opacité du fond, rayon des coins), **Contour du texte** (activation, épaisseur) et **Éléments affichés** (titre et artiste, source des paroles, points instrumentaux, pochette).
- **Overlay** : style, écran (nom de sortie KWin, vide = écran principal), position (préréglages ou personnalisée), marges, taille (celle du style ou personnalisée), comportement (masquer en pause ou sans paroles, limite d'images par seconde, seuil des points instrumentaux, lancement au démarrage), synchronisation (décalage global, décalage par morceau, décalage automatique selon la sortie audio, valeurs `auto +X ms · appris +Y ms · N morceaux` et bouton « Oublier le décalage appris ») et lecteur média prioritaire.
- **Paroles** : ordre et activation des cinq sources, clé API Better Lyrics, recherche manuelle, candidats avec aperçu, choix, alternative suivante, import `.lrc`/`.ttml`, « pas de paroles », oubli du choix manuel.
- **Raccourcis** : activation, déclencheurs, état de liaison renvoyé par le portail.
- **Mises à jour** : recherche automatique, version installée et dernière version publiée, date de la dernière vérification, message d'état ou d'erreur, boutons `Vérifier maintenant`, `Installer la mise à jour`, `Redémarrer Overlayrics`, lien vers la release et notes de version.
- **Système** : statistiques et vidage du cache, diagnostic (version, GPU, état de l'overlay, mode édition, lancement au démarrage, statut, position, alerte éventuelle) et lecteurs détectés.

Les couleurs ne se règlent plus : le texte est blanc en permanence (look Better Lyrics).

---

## Paroles, sources et crédits

Les fournisseurs sont des modules derrière une interface commune (`crates/core/src/providers`), activables, désactivables et réordonnables. Chaque requête utilise un `User-Agent` identifiable (`Overlayrics/<version> (https://github.com/Matheotaku4/Overlayrics)`), respecte un délai minimal entre requêtes et honore `Retry-After` en cas de `429`. Les requêtes lrc.red portent en plus l'en-tête `X-Client-ID` avec l'application, son lien et un contact.

| Ordre par défaut | Source | Clé | Remarques |
| --- | --- | --- | --- |
| 1 | **Better Lyrics API** (`api.betterlyrics.org`) | `X-API-Key` facultative | Résultats en cache accessibles sans clé ; une recherche nouvelle peut répondre `401`, la source suivante est alors essayée. L'API n'a pas de point d'entrée de recherche : le choix manuel ne cible que le morceau en cours pour cette source. |
| 2 | **Unison** (`unison.betterlyrics.org`) | aucune | Base communautaire de Better Lyrics ; recherche par titre et artiste (pas besoin d'identifiant YouTube). Chaque document porte un crédit affiché dans l'overlay. |
| 3 | **LRCLIB** (`lrclib.net`) | aucune | Recherche par titre, artiste, album et durée ; `get`, `get/{id}`, `search`. |
| 4 | **YouLyPlus** (LyricsPlus, `lyricsplus.binimum.org` et miroirs) | aucune | API KPoe v2 (`/v2/lyrics/get?title=&artist=&album=&duration=`) : paroles synchronisées mot à mot (jetons de mots et de syllabes) ou par ligne ; recherche par `/v1/songlist/search`. Plusieurs miroirs publics avec bascule automatique et mémorisation du dernier miroir valide. Crédit « Lyrics from YouLyPlus » toujours affiché. |
| 5 | **lrc.red** (`lrc.red`) | aucune | Recherche par `/search.json`, fiche `/s/{ISRC}.json`, TTML prioritaire (synchronisation par mot) puis LRC en secours. Crédit « Lyrics from lrc.red » toujours affiché (l'URL de la fiche est conservée dans les métadonnées du document, pas dessinée dans l'overlay). |

- **Choix de la meilleure correspondance** : syllabe > mot > ligne > texte simple, à condition que la durée et l'artiste correspondent. Un texte simple n'est jamais promu en synchronisation mot à mot. Les métadonnées sont nettoyées avant recherche (`(Official Video)`, `feat.`, `Remastered`, `- Topic`, etc.).
- **Crédit affiché** : le crédit exigé par Unison, lrc.red et YouLyPlus (« Lyrics from … ») est toujours affiché, même si l'option `show_credit` est décochée ; l'option ne contrôle que le libellé générique des autres sources (LRCLIB, Better Lyrics API, fichier local). L'overlay est une surface sans interaction : le crédit est un texte, sans lien cliquable.
- **Migration des anciennes configurations** : à la première ouverture d'une configuration antérieure à 0.5.0, YouLyPlus et lrc.red sont ajoutés à la liste des sources (une seule fois : `schema = 1` dans `[sources]` mémorise la migration, et une liste volontairement vide reste vide).
- **Cache** : les paroles et pochettes sont mises en cache sur disque ; les choix manuels, les décalages par morceau et les décalages appris par sortie sont mémorisés séparément.

---

## Fichiers et configuration

| Élément | Emplacement |
| --- | --- |
| Configuration TOML | `$XDG_CONFIG_HOME/overlayrics/config.toml` (défaut `~/.config/overlayrics/config.toml`) |
| Cache des paroles | `$XDG_CACHE_HOME/overlayrics/lyrics/` |
| Cache des pochettes | `$XDG_CACHE_HOME/overlayrics/covers/` |
| Choix manuels | `$XDG_CACHE_HOME/overlayrics/choices.json` |
| Décalages par morceau | `$XDG_CACHE_HOME/overlayrics/track-offsets.json` |
| Décalages appris par sortie | `$XDG_CACHE_HOME/overlayrics/output-offsets.json` |
| Socket IPC | `$XDG_RUNTIME_DIR/overlayrics/daemon.sock` (permissions `0600`) |
| Démarrage automatique | `~/.config/autostart/overlayrics.desktop` |

Variables d'environnement : `OVERLAYRICS_CONFIG_DIR` et `OVERLAYRICS_CACHE_DIR` remplacent les dossiers XDG par défaut ; `OVERLAYRICS_LOG` (ou `RUST_LOG`) contrôle le filtrage des journaux `tracing`.

Extrait de configuration par défaut (`overlayrics show-config`) :

```toml
[general]
style = "karaoke"            # "karaoke" | "scroll" | "panel"
output = ""                  # nom de sortie KWin (ex. "DP-1"), vide = écran principal
hide_on_pause = false
hide_without_lyrics = false
fps_limit = 60
preferred_player = ""        # identifiant vu dans `overlayrics players`
autostart = false
instrumental_gap_ms = 6000
language = ""

[overlay]
position = "bottom_center"   # top_left, top_center, top_right, center_left, center,
                             # center_right, bottom_left, bottom_center, bottom_right, custom
x = 200
y = 600
margin_x = 36
margin_y = 72
font_family = ""             # vide = police système par défaut
font_size = 44.0
line_height = 1.25
opacity = 0.97
background = true
background_opacity = 0.42
radius = 22.0
outline = true
outline_width = 1.5
offset_ms = 0
auto_offset = true           # sortie réelle du lecteur (PipeWire/BlueZ) + décalage appris
show_cover = true
show_credit = true
show_instrumental = true
show_track_info = true

[sources]
order = ["betterlyrics", "unison", "lrclib", "youlyplus", "lrcred"]
betterlyrics_api_key = ""
schema = 1                   # interne : migration des sources (0.5.0)

[shortcuts]
enabled = true
toggle = "LOGO+SHIFT+F9"
edit = "LOGO+SHIFT+F10"
offset_plus = "LOGO+SHIFT+F11"
offset_minus = "LOGO+SHIFT+F12"
next_style = "LOGO+SHIFT+F7"
next_lyrics = "LOGO+SHIFT+F8"

[update]
auto = true                  # vérification au démarrage puis toutes les 6 h
```

---

## Tester sur une vraie session KDE Plasma 6

Le guide pas à pas (commandes et observations attendues pour l'overlay, les clics traversants, le mode édition, le tray, les raccourcis, les réglages, le routage réel et l'apprentissage) est dans [`docs/TEST_KDE.md`](docs/TEST_KDE.md).

## Dépannage

- `overlayrics --debug run` : journaux détaillés (`tracing`) sur la sortie d'erreur.
- `overlayrics diagnostics` : version, GPU utilisé, erreur Wayland ou GPU éventuelle, état du cache, de l'horloge, du décalage automatique, de l'apprentissage, des raccourcis et des lecteurs.
- **Sortie réelle du lecteur** : `overlayrics diagnostics` montre `auto_offset` (`applied_ms`, `target_ms`, `source`, `bluez`, `pipewire`, `routed`, `streams`). `pipewire` décrit la sortie par défaut ; `routed` le puits réellement lié au flux du lecteur, quand il est trouvé ; `streams` la liste des flux de lecture (`node`, `app`, `binary`, `state`, `sink`). Sans flux correspondant ou sans lien, `routed` vaut `null` et la sortie par défaut sert de repli. Si `pw-dump` est absent, `pipewire` vaut `null` et seul le délai BlueZ est utilisé.
- **Décalage appris** : `overlayrics diagnostics` contient `learned` (`output`, `applied_ms`, `ms`, `active`, `tracks`, `samples` avec `value_ms`). Chaque échantillon est la valeur du décalage global réglée par l'utilisateur sur un morceau ; la médiane des 3 à 5 derniers morceaux cohérents (au moins 3 échantillons à ±150 ms de la médiane, plafond ±500 ms) est reportée dans le décalage global au recalage, jamais ajoutée en plus. Rien n'est appris sans morceau en cours, sans sortie connue, avec `auto_offset = false` ou quand un décalage par morceau est présent. Pour oublier : `overlayrics reset-learned-offset` (sortie courante), `--all` (toutes), ou le bouton « Oublier le décalage appris » dans l'onglet **Overlay** ; le décalage global courant est conservé.
- **Couper le décalage automatique** : décocher « Décalage automatique selon la sortie audio » dans l'onglet **Overlay** (ou `auto_offset = false`), puis ajuster avec le décalage global.
- **L'overlay ne s'affiche pas** : vérifiez `overlayrics status` (champ « alerte »), que la session est bien Wayland avec KWin Plasma 6 (`wlr-layer-shell`), et que `WAYLAND_DISPLAY` est défini pour le démon. Un échec de `wgpu` (pilote Vulkan/GL) est signalé sans arrêter le démon.
- **Aucun lecteur détecté** : `overlayrics players` liste ce que voient MPRIS et BlueZ. Pour un téléphone Bluetooth, vérifiez que le profil AVRCP est actif et que BlueZ expose `org.bluez.MediaPlayer1` (`busctl --system tree org.bluez`).
- **Raccourcis non liés** : le portail GlobalShortcuts doit être disponible sur le bus de session et le fichier `io.github.matheotaku4.Overlayrics.desktop` doit être installé dans `~/.local/share/applications/` ou `/usr/share/applications/` (sans identifiant d'application, le portail répond `An app id is required`). KDE peut demander une confirmation au premier lancement. Les sous-commandes CLI restent disponibles.
- **Mise à jour** : `overlayrics update --check` affiche le résultat sans rien installer ; `overlayrics diagnostics` contient l'objet `update`. En cas d'erreur réseau ou GitHub, le message exact apparaît dans l'onglet **Mises à jour**. Pour publier une version : monter la version dans `Cargo.toml`, puis pousser le tag `vX.Y.Z` correspondant.
- **Paroles introuvables ou mauvaise synchronisation** : ouvrez les réglages, onglet **Paroles**, cherchez manuellement, choisissez un autre candidat, importez un fichier ou marquez « pas de paroles ». Ajustez le décalage avec `overlayrics offset ±50` (la correction est retenue pour l'apprentissage par sortie).

---

## Développement

```
crates/
  core/    overlayrics-core   modèle de paroles, analyse TTML/LRC, horloge de synchro,
                              configuration, palette, cache, apprentissage par sortie,
                              fournisseurs, protocole IPC
  render/  overlayrics-render rendu wgpu + cosmic-text (atlas de glyphes, shaders WGSL,
                              styles Karaoké / Défilement / Panneau latéral, animations)
  app/     overlayrics        binaire : démon, overlay layer-shell, MPRIS/BlueZ, sortie
                              PipeWire/BlueZ, tray, raccourcis, client CLI, réglages egui
site/                        site de présentation en anglais (GitHub Pages)
docs/                        notes de version, références d'animation, guide de test KDE
```

```bash
cargo test --workspace                          # 120 tests cœur + 18 tests rendu + 39 tests application
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all --check
cargo run -p overlayrics -- --help
```

Le workflow [`.github/workflows/ci.yml`](.github/workflows/ci.yml) exécute le formatage, Clippy et les tests sur `main` et sur chaque pull request. Il tourne sur GitHub depuis le commit `d4b0f01` (exécutions réussies).

### État des vérifications

Le développement a été réalisé dans une machine virtuelle **sans compositeur Wayland, sans GPU matériel (seul Mesa llvmpipe en Vulkan logiciel), sans bus D-Bus de session et avec seulement Noto Sans et Satoshi (extraite localement de Better Lyrics, non commitée) comme polices**. Ce qui a été réellement vérifié :

- compilation de tout le workspace en debug et en release ;
- `cargo clippy --workspace --all-targets -- -D warnings` sans avertissement et `cargo fmt --all --check` propre ;
- **177 tests** passent avec `cargo test --workspace --locked` : 120 tests dans `overlayrics-core` (analyse TTML/LRC/LRC enrichi/texte simple, nettoyage des métadonnées, horloge de synchronisation (rythme de lecture, extrapolation, positions figées, simulation de fluidité sur 60 s), configuration et compatibilité des anciennes clés `animation`/`[colors]`, migration unique des anciennes listes de sources vers YouLyPlus et lrc.red, huit préréglages et alias, cache, apprentissage du décalage manuel par sortie (médiane après 3 morceaux cohérents, remplacement de l'échantillon d'un même morceau, valeur zéro valide, sorties indépendantes, rejet des séries incohérentes, bruit ramené à zéro, plafond ±500 ms, fenêtre des 5 derniers morceaux, retrait d'un morceau, persistance avec champs dérivés recalculés et fichier corrompu), palette blanche fixe, fournisseurs avec réponses simulées dont YouLyPlus et lrc.red — champs `null`, ISRC invalides et URL hors lrc.red refusés —, protocole IPC dont `SetPreset` et `ResetLearnedOffset`, et le module `anim` porté de Braccato : constantes citées, balayage, halo, vague de lettres et emphase, oscillation, défilement additif par ligne, cible et commit 0,5 s avant la ligne, focus et transitions interruptibles, horloge de lecture, mouvement réduit), 18 tests dans `overlayrics-render` (construction de scène, lignes, styles, points instrumentaux, découpage en mots, flou du halo, balayage, texte synchronisé par ligne, préréglage Minimal sans panneau de fond, crédit toujours visible, défilement additif sans saut, commit et cible de défilement, focus interruptible et origine d'échelle RTL/agents, échelle des lignes) et 39 tests dans `overlayrics` : 13 tests des raccourcis globaux avec un portail simulé (requêtes et déclencheurs, activations de la session courante, rejet d'une session périmée, échec puis nouvelle tentative après 5 s, flux fermé puis reprise, changement de configuration, arrêt propre), 6 tests Wayland/KDE (choix de l'écran KWin par nom, description ou modèle, marges `wlr-layer-shell` pour les neuf positions, échelle de tampon entière, glisser/redimensionner en mode édition, touche Échap, molette de taille du texte), 7 tests de mise à jour (comparaison de versions, SHA-256, lecture de `SHA256SUMS`, réponse GitHub, extraction `.tar.gz`, remplacement atomique du binaire, chemin de l'exécutable après remplacement), 8 tests de sortie audio (analyse de `pw-dump` avec puits par défaut et Bluetooth, replis et rejets, analyse du graphe avec puits, flux de lecture et liens — lien actif prioritaire, lien vers une source ignoré —, graphe conservé et routage assuré quand le puits par défaut n'a pas de latence, routage d'un lecteur MPRIS vers son vrai puits avec repli sur la sortie par défaut et cas BlueZ, choix BlueZ/PipeWire et plafond), 2 tests média (normalisation du `Rate`, choix du transport BlueZ actif au plus grand délai) et 3 tests du démon (routage réel et repli ; apprentissage par les vraies commandes `SetOffset`, `apply_edit_config` et `SetConfig` sur 3 morceaux, report de la médiane dans le décalage global au 4e morceau sans double comptage — total `auto 24 + global 50 = 74 ms` —, pause/reprise sans annulation d'un réglage manuel, décalage par morceau ignoré et échantillon retiré, oubli à l'arrêt ; changement de lecteur avec valeur apprise propre à la sortie et rechargement de la configuration). S'y ajoutent 5 tests de l'outil de comparaison `ab_diff` (`cargo test -p overlayrics-render --example ab_diff`) : MAE, SSIM, dimensions, image d'écart ;
- démarrage réel du démon sans Wayland ni D-Bus : socket IPC, `status`, `watch`, `toggle`, `offset`, `style`, `cache`, `diagnostics`, `autostart`, `update --check`, `quit`, `reset-learned-offset` (sortie courante et `--all`) et les préréglages (`preset` seul liste les 8 préréglages en quatre groupes ; `preset minimal` et `preset better_lyrics` modifient la configuration enregistrée ; `preset apple_music` est refusé ; `show-config` confirme `background = false`, `font_size = 26.0`, `show_track_info = false` après Minimal, sans `animation` ni `[colors]` ; un nom inconnu est refusé avec le code 1) ont fonctionné, avec des erreurs Wayland, D-Bus et portail journalisées proprement et sans plantage ;
- la lecture du graphe PipeWire a été vérifiée avec le démon réel sans Wayland et un faux `pw-dump` (deux puits, un flux Firefox lié à un casque de test) : `diagnostics` a montré `auto_offset.pipewire.latency_ms = 48` pour la sortie par défaut, `auto_offset.streams = [{node: "firefox", app: "Firefox", binary: "firefox", state: "running", sink: "alsa_output.headset_test"}]`, `learned = {ms: 0, active: false, tracks: 0, samples: []}` ; `status` a affiché `décalage : global 0 ms · morceau 0 ms · sortie auto +0 ms · appris +0 ms` ; `reset-learned-offset --all` et `reset-learned-offset` ont répondu sans erreur. Le délai BlueZ réel, un vrai graphe PipeWire et de vrais flux de lecteurs n'ont pas pu être testés ici (pas de Bluetooth, de PipeWire ni de bus de session dans la VM) ;
- les nouveaux fournisseurs ont été vérifiés en réel : lrc.red (recherche, fiche et TTML/LRC) et YouLyPlus via le miroir public `lyricsplus.binimum.org` (paroles KPoe mot à mot et recherche) ont répondu ; le domaine historique `lyricsplus.prjktla.my.id` était hors service et d'autres miroirs indisponibles, d'où la bascule automatique entre miroirs ;
- la chaîne de mise à jour a été exercée en réel : un build de test `0.0.9` a vu la release GitHub `v0.1.0` (« Mise à jour 0.1.0 disponible »), `overlayrics update` a téléchargé l'archive publiée, vérifié `SHA256SUMS`, extrait le binaire et remplacé l'exécutable (le fichier installé répond ensuite `overlayrics 0.1.0`) ; `overlayrics restart` a été vérifié après remplacement de l'exécutable sur disque (le démon relance le nouveau fichier et répond) ; le démon `0.3.0` face à la release `v0.3.0` répond « Overlayrics est à jour (version 0.3.0) » (et `0.2.0` face à `v0.1.0` répondait déjà « Overlayrics est à jour ») ; le démon `0.6.0` face à `v0.7.0` a signalé « Mise à jour 0.7.0 disponible (version actuelle 0.6.0) » ; le vrai binaire `0.7.0` face à la release `v0.8.0` a signalé « Mise à jour 0.8.0 disponible (version actuelle 0.7.0) », `overlayrics update` a installé la 0.8.0 et le binaire remplacé répond `overlayrics 0.8.0` ; l'archive publiée `overlayrics-v0.8.0-x86_64-linux.tar.gz` passe `sha256sum -c SHA256SUMS` et contient un binaire qui répond `overlayrics 0.8.0` ;
- le rendu hors écran `overlayrics render` (wgpu + cosmic-text) a été exercé sur llvmpipe avec Satoshi (48 px, 700, interligne 1,333) et comparé au moteur de référence `@braccato/core` 1.22.0 dans Chrome headless : sur la grille de 13 timestamps, MAE moyenne 1,56 / 255 et SSIM moyenne 0,960 (min 0,936, max 0,980) ; sur la vidéo 120 fps de 13 000 à 17 150 ms (499 images), MAE moyenne 1,95 et SSIM moyenne 0,952 ; 35 images sur 499 passent sous 0,94 (minimum 0,872 à 13 750 ms, décalage vertical de 2 à 4 px pendant environ 0,28 s au premier défilement, plus une image à 0,9396), les autres restant entre 0,94 et 0,962. Détails, méthode et limites dans [docs/AB_REPORT.md](docs/AB_REPORT.md) ; le protocole et les constantes citées sont dans [docs/ANIMATION_REFERENCE.md](docs/ANIMATION_REFERENCE.md) ;
- le harnais A/B (`tools/ab/run.sh`) rejoue la grille de timestamps et la vidéo 120 fps avec la police Satoshi locale non commitée ; les images de comparaison ne sont pas identiques au pixel (rastérisation Skia contre atlas cosmic-text, halo gaussien, flou, ligne hébraïque sans police dans la VM, focus côté hôte). L'animation à l'écran elle-même n'a pas pu être regardée ;
- sur llvmpipe, `overlayrics render --sequence 16000:17000:120` (121 images 760 × 440 sans fond, écriture PNG incluse) prend 26,78 s, soit ≈ 221 ms par image : c'est une mesure de rastériseur logiciel, pas une mesure de GPU ;
- les raccourcis globaux ont été vérifiés contre un portail simulé (toutes les demandes, activations, reprises après échec ou fermeture, changement de déclencheur) ; le portail réel `xdg-desktop-portal-kde` n'a pas pu être lancé ici ;
- le rendu de l'interface (overlay Wayland, fenêtre de réglages et onglets **Apparence**, **Overlay**, **Paroles** et **Mises à jour**, animation à l'écran, flou de focus et halo réels) n'a pas pu être vu dans cette machine : il reste à valider sur la session KDE avec la méthode de [docs/TEST_KDE.md](docs/TEST_KDE.md#performances-et-animations-060).

Ce qui **n'a pas pu être testé** dans cette machine et reste à valider sur une session KDE Plasma 6 réelle :

- création de la surface `wlr-layer-shell`, affichage, transparence, clics traversants, mode édition à la souris et au clavier ;
- rendu GPU réel (`wgpu` + `cosmic-text`), polices CJK/emojis, animations à l'écran et impact sur les FPS d'un jeu en plein écran ;
- rythme de lecture et positions figées de vrais lecteurs MPRIS, délai `Delay` d'un vrai transport BlueZ, latence d'un vrai graphe PipeWire (`pw-dump`), routage réel d'un flux de lecteur vers un puits non par défaut, apprentissage réel sur 3 à 5 morceaux avec un vrai lecteur, détection MPRIS/BlueZ réelle, icône tray, portail GlobalShortcuts réel (`xdg-desktop-portal-kde` : boîte de confirmation, raccourcis dans les réglages système KDE, reprise après refus) et fenêtre de réglages `egui` ;
- le préréglage Minimal par-dessus un jeu en plein écran (lisibilité du contour, impact sur les FPS) ;
- les objectifs de performance (**60–144 fps sans image sautée, < 2 % d'un cœur au repos, < 150 Mo de RAM**) ne sont **pas mesurés** sur GPU réel : aucun compositeur ni GPU matériel n'a tourné ici. La méthode de mesure (`ps`, capture 120 fps + `ffprobe`, `overlayrics diagnostics`) est fournie dans [docs/TEST_KDE.md](docs/TEST_KDE.md#performances-et-animations-060).

---

## Crédits et licence

- **Auteur** : Matheotaku4 (`matheobeucler1@gmail.com`).
- **Better Lyrics** (https://github.com/better-lyrics/better-lyrics, GPL-3.0) : fournisseur de paroles (API), base des crédits Unison et référence de l'animation et du thème blanc par défaut. Version épinglée : 3.2.0.3 (commit `76e6475addd763ec7834ba63b13d483b908a0705`), thème `MaterialPulse` pour les listes de focus ; le modèle de paroles et les formats TTML/LRC suivent son écosystème. Overlayrics est publié sous GPL-3.0 pour respecter cette filiation.
- **Braccato** (MIT, https://github.com/better-lyrics/braccato) : moteur d'animation DOM/Web Animations `@braccato/core` 1.22.0 (commit `b5b9571e7d8a8d72f705a38e18c285175c30b3ed`), porté en Rust pur dans `overlayrics-core::anim` (balayage, halo, vague de lettres, oscillation, défilement additif, focus, transitions interruptibles) ; constantes et formules citées dans [docs/ANIMATION_REFERENCE.md](docs/ANIMATION_REFERENCE.md). La police Satoshi, propriété de la fonderie ITF (licence ITF Free Font), n'est ni incluse ni redistribuée : elle est installée localement par l'utilisateur ou extraite de l'extension Better Lyrics pour les seuls tests locaux.
- **Better Lyrics API** et **Unison** (base communautaire Better Lyrics) : fournisseurs de paroles ; les crédits Unison sont affichés dans l'overlay.
- **LRCLIB** (https://lrclib.net) : fournisseur de paroles sans clé.
- **YouLyPlus / LyricsPlus** (https://github.com/ibratabian17/LyricsPlus) : fournisseur de paroles (API KPoe v2, reformatage des paroles et synchronisation) ; crédit « Lyrics from YouLyPlus » affiché dans l'overlay.
- **lrc.red** (https://lrc.red) : fournisseur de paroles (recherche par ISRC, TTML et LRC) ; crédit « Lyrics from lrc.red » affiché dans l'overlay.
- **iTunes Search API** et **Cover Art Archive** : recherche de pochette lorsque le lecteur n'en fournit pas.
- Bibliothèques : `wgpu`, `cosmic-text`, `smithay-client-toolkit`, `wayland-client`, `zbus`, `ksni`, `ashpd`, `eframe`/`egui`, `clap`, `reqwest`, `toml`, `tracing`, `image`, `roxmltree`, `calloop`, `pollster`, `bytemuck`, `memmap2`, `dirs`, `futures-util`.

Overlayrics est distribué sous licence **GNU General Public License v3.0 ou ultérieure** (`GPL-3.0-or-later`). Voir [LICENSE](LICENSE).
