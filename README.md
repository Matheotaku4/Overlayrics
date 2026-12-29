# Overlayrics

![Bannière Overlayrics](docs/assets/banner.png)

Paroles synchronisées en surimpression pour **KDE Plasma 6 (Wayland)**. Overlayrics affiche les paroles animées du morceau en cours par-dessus toutes les fenêtres, y compris un jeu en plein écran, sans voler le focus clavier, sans intercepter les clics et sans injecter quoi que ce soit dans le jeu.

Application **100 % Rust native** : pas d'Electron, pas de Tauri, pas de webview. Le rendu passe par `wgpu` et `cosmic-text`, la surface par `wlr-layer-shell`, les médias par D-Bus (`zbus`), le tray par StatusNotifierItem (`ksni`) et les réglages par `egui`/`eframe` dans un processus séparé.

Site officiel (en anglais) : [matheotaku4.github.io/Overlayrics](https://matheotaku4.github.io/Overlayrics/). Licence : **GPL-3.0-or-later**. Voir [LICENSE](LICENSE). Notes de version 1.0.0 (bureau Linux et Android) : [docs/RELEASE_NOTES_v1.0.0.md](docs/RELEASE_NOTES_v1.0.0.md) (0.9.1 : [docs/RELEASE_NOTES_v0.9.1.md](docs/RELEASE_NOTES_v0.9.1.md), 0.9.0 : [docs/RELEASE_NOTES_v0.9.0.md](docs/RELEASE_NOTES_v0.9.0.md)).

> **Version 1.0.0 : bureau et Android dans la même release** — la [release v1.0.0](https://github.com/Matheotaku4/Overlayrics/releases/tag/v1.0.0) contient l'archive Linux (`overlayrics-v1.0.0-x86_64-linux.tar.gz`), l'APK Android (`overlayrics-android-v1.0.0.apk`), l'AAB (`overlayrics-android-v1.0.0.aab`) et un seul `SHA256SUMS`. L'application Android native (Kotlin, Jetpack Compose, overlay système) se trouve dans [`android/`](android) ; elle reprend **les fonctions et les animations du bureau** : trois styles (Karaoké, Défilement, Panneau latéral avec pochette), animations Better Lyrics (balayage doux par mot et par syllabe, halo, oscillation, vague de lettres, focus des lignes, défilement chronométré, scène Karaoké), cinq sources (Better Lyrics, Unison, LRCLIB, YouLyPlus, lrc.red), TTML et KPoe, choix manuel et import, pochettes, préréglages, mode édition tactile et apprentissage du décalage par lecteur. Limites : rendu Kotlin/Canvas (Braccato non embarqué), décalage automatique par apprentissage par lecteur, pas de mises à jour intégrées, bidi partiel. Architecture, vérifications et publication : [docs/ANDROID.md](docs/ANDROID.md).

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
- **Animation des paroles : moteur Braccato de Better Lyrics** : Overlayrics embarque le moteur Rust de Better Lyrics, `braccato-core-rs` (MIT, branche `next`, révision `b717f9328015572f1c9ad5ad36153a77984b9103`), avec le thème par défaut compilé de l'extension 3.2.0.3 (`Default.rics`) ; il n'y a plus de portage maison. Balayage par mot, halo, vague de lettres, défilement et transitions viennent du moteur lui-même (méthode, zones, avances et comparaison A/B dans [docs/ANIMATION_REFERENCE.md](docs/ANIMATION_REFERENCE.md)). Le texte est toujours blanc, sans extraction de couleur automatique :
  - synchronisation mot à mot ou syllabe à syllabe : le moteur anime chaque mot (et chaque syllabe datée) avec ses propres avances (+150 ms mot à mot, +115 ms par ligne, +500 ms pour le défilement) ; en synchronisation par ligne, la ligne est animée d'un bloc ;
  - dispositions : `Scroll` pour Défilement et Panneau latéral, `Stage` pour Karaoké ; la taille de police est `font_size × échelle` (× 0,86 pour le Panneau latéral) et la racine CSS `10 × échelle` ;
  - zones : la zone des paroles est calculée par Overlayrics (sous l'en-tête et au-dessus du crédit en Défilement, sous la pochette, le titre et l'artiste en Panneau latéral, hors crédit en Karaoké) ; Braccato y dessine, Overlayrics garde le fond, la pochette, l'en-tête, le crédit, les états vides, les points instrumentaux et le mode édition, puis compose la couche par-dessus ;
  - polices : Satoshi (ou Satoshi Variable) puis les replis système Noto (latin, CJK japonais / chinois / coréen, hébreu, arabe, thaï, devanagari), DejaVu Sans, Liberation Sans, FreeSans ; les fichiers identiques ne sont chargés qu'une fois (collections `.ttc`) ;
  - silences instrumentaux : les silences d'au moins `instrumental_gap_ms` (intro, interlude, outro — durée du lecteur ou du document pour la fin) sont insérés comme lignes instrumentales Braccato (note ♪ pulsante du thème) quand « Points instrumentaux » est actif ; le mode instrumental seul garde ses points et son libellé ;
  - moteur recréé et préchauffé à chaque morceau ou changement de taille de police, d'échelle, de mode ou de silences instrumentaux ; `resize` au changement de taille ; `set_playing` à chaque pause et reprise ; fil de paroles relancé automatiquement s'il s'arrête ;
  - mouvement réduit : `OVERLAYRICS_REDUCED_MOTION=1` (ou `0` pour forcer) sinon `[KDE] AnimationDurationFactor <= 0` dans `~/.config/kdeglobals` ; transmis au moteur (`reduced_motion`) ;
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
- **Sobriété** : aucun rendu quand l'overlay est masqué ou à l'arrêt ; images cadencées par les callbacks `frame` du compositeur (le minuteur n'est qu'un garde-fou, jamais un rythme), limite `fps_limit` respectée en redemandant un callback sans redessiner ; fil de rendu dédié au moteur de paroles (la demande la plus récente gagne) ; cache disque pour les paroles et les pochettes ; tolérance aux pannes réseau, D-Bus, Wayland et GPU.

---

## Prérequis

- **KDE Plasma 6 sur Wayland** (KWin), avec le protocole `wlr-layer-shell`.
- **Vulkan** ou **OpenGL ES / EGL** fonctionnel pour `wgpu`.
- **D-Bus** de session (MPRIS, tray, portail) et bus système (BlueZ).
- **PipeWire** (facultatif) : l'outil `pw-dump` (fourni par PipeWire) permet de lire la latence de la sortie par défaut, les flux de lecture et leurs liens vers les puits réels. Sans lui, seul le délai BlueZ est utilisé.
- **Portail XDG GlobalShortcuts** (`xdg-desktop-portal-kde`) pour les raccourcis globaux. Facultatif : tout reste utilisable sans lui.
- **Polices système** installées (dont une police couvrant le japonais, le coréen, le chinois et les emojis si nécessaire).
- Pour compiler : Rust **1.96 ou plus récent** (édition 2021), `pkg-config` et `libwayland-dev`.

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

Le workflow [`.github/workflows/release.yml`](.github/workflows/release.yml) se déclenche sur chaque tag `v*` (par exemple `v1.0.0`). Il vérifie que le tag correspond à la version de `Cargo.toml` et à `versionName` Android, lance les tests Rust et Android, compile les deux versions, puis publie **une seule release** `vX.Y.Z` contenant l'archive Linux `overlayrics-vX.Y.Z-x86_64-linux.tar.gz`, l'APK `overlayrics-android-vX.Y.Z.apk`, l'AAB `overlayrics-android-vX.Y.Z.aab` et le `SHA256SUMS` commun :

```bash
git tag v1.0.0 && git push origin v1.0.0   # déclenche la release
```

Le workflow accepte aussi une branche nommée `vX.Y.Z` (par exemple `v1.0.0`) : il vérifie les deux versions, construit et publie la release unifiée, crée le tag `vX.Y.Z` sur le commit poussé s'il manque, puis supprime la branche. C'est utile quand l'outil de développement ne permet pas de pousser de tag. La publication remplace l'ancienne release Android séparée `android-v1.0.0` (release et tag supprimés automatiquement) ; le workflow Android séparé ne fait plus que la CI.

```bash
tar -xzf overlayrics-v1.0.0-x86_64-linux.tar.gz
cd overlayrics-v1.0.0-x86_64-linux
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
  render/  overlayrics-render rendu wgpu + cosmic-text du fond, de la pochette, de l'en-tête
                              et du crédit (atlas de glyphes, shaders WGSL), adaptateur
                              Braccato (bl.rs, default-theme.json) et composition des paroles
  app/     overlayrics        binaire : démon, overlay layer-shell, MPRIS/BlueZ, sortie
                              PipeWire/BlueZ, tray, raccourcis, client CLI, réglages egui
site/                        site de présentation en anglais (GitHub Pages)
android/                     application Android 1.0.0 (Kotlin, Compose, overlay système), même version que le bureau
docs/                        notes de version, références d'animation, guide de test KDE, doc Android
```

```bash
cargo test --workspace --locked                 # 89 tests cœur + 14 tests rendu + 39 tests application
cargo test -p overlayrics-render --examples     # 5 tests de l'outil ab_diff
cargo build --release --locked -p overlayrics
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all --check
cargo run -p overlayrics -- --help

cd android && ./gradlew testDebugUnitTest assembleDebug   # Android : 188 tests JVM + APK debug (JDK 17, SDK 35)
```

Le workflow [`.github/workflows/ci.yml`](.github/workflows/ci.yml) exécute le formatage, Clippy et les tests sur `main` et sur chaque pull request. Il tourne sur GitHub depuis le commit `d4b0f01` (exécutions réussies).

### État des vérifications

- **1.0.0** : release unifiée bureau Linux + Android (`v1.0.0`) ; côté Android, parité de fonctions et d'animations avec le bureau (trois styles dont Panneau latéral, animations Better Lyrics portées de `site/app.js` avec les mêmes constantes, cinq sources dont Better Lyrics, Unison et YouLyPlus, TTML et KPoe, choix manuel et import, pochettes lecteur / iTunes / Cover Art Archive, préréglages, décalage appris par lecteur, mode édition tactile, états vides et notification à trois actions) ; 188 tests JVM Android, APK et AAB signés (`versionCode 2`, `versionName 1.0.0`) — détail dans [docs/RELEASE_NOTES_v1.0.0.md](docs/RELEASE_NOTES_v1.0.0.md) et [docs/ANDROID.md](docs/ANDROID.md) ;

Le développement a été réalisé dans une machine virtuelle **sans compositeur Wayland, sans GPU matériel (seul Mesa llvmpipe en Vulkan logiciel), sans bus D-Bus de session et avec seulement Noto Sans et Satoshi (extraite localement de Better Lyrics, non commitée) comme polices**. Ce qui a été réellement vérifié :

- compilation de tout le workspace en debug et en release (`cargo build --release --locked -p overlayrics`) ;
- `cargo clippy --workspace --all-targets -- -D warnings` sans avertissement et `cargo fmt --all --check` propre ;
- **146 tests** passent avec `cargo test --workspace --locked` : 89 tests dans `overlayrics-core` (analyse TTML/LRC/LRC enrichi/texte simple, nettoyage des métadonnées, horloge de synchronisation (rythme de lecture, extrapolation, positions figées, simulation de fluidité sur 60 s), configuration et compatibilité des anciennes clés `animation`/`[colors]`, migration unique des anciennes listes de sources vers YouLyPlus et lrc.red, huit préréglages et alias, cache, apprentissage du décalage manuel par sortie, palette blanche fixe, fournisseurs avec réponses simulées dont YouLyPlus et lrc.red, protocole IPC dont `SetPreset` et `ResetLearnedOffset`), 18 tests dans `overlayrics-render` (files `compose` prémultiplié et opacité, empreinte `song_fingerprint`, pile de polices `font_stack`, conversion `to_braccato` — mots avec espaces, syllabes datées, chœurs, synchronisation par ligne, ligne instrumentale —, insertion des silences instrumentaux, `layer_spec` — styles, échelle, silences, interligne, contour —, zones des trois styles avec en-tête et crédit, mise à l'échelle ×2, absence de zone sans paroles ou en mode instrumental seul, réglages du thème Braccato — interligne, quatre ombres du contour relues par le moteur, anticipation de défilement à zéro —, clé de reconstruction du moteur) et 39 tests dans `overlayrics` (raccourcis globaux avec portail simulé, Wayland/KDE, etc.) ; 5 tests de l'outil `ab_diff` passent avec `cargo test -p overlayrics-render --examples` ;
- le moteur Braccato seul, sur llvmpipe (build debug), avec le LRC de « Killer Queen » : construction et préchauffage ≈ 0,7 s puis 2–7 ms par image 708 × 388 à 44 px ; pause (`playing = false`, même temps) → image identique ; saut de 27,526 s à 30,19 s → image différente sans reconstruction ; redimensionnement 708 × 388 → 600 × 300 → retour à 708 × 388 → image identique sans reconstruction ; nouveau document → reconstruction ; disposition `Stage` et mouvement réduit → reconstructions attendues ;
- `overlayrics render` sur llvmpipe dans les trois styles (Défilement 760 × 440, Karaoké 920 × 200 à plusieurs instants, Panneau latéral 660 × 580), images regardées : balayage par mot, halo, vague de lettres, lignes voisines atténuées, passage de ligne en ligne en Karaoké ; avec un LRC à long silence (5 s → 25 s), la ligne instrumentale Braccato (note ♪ pulsante) apparaît dans les trois styles ; `render --no-background --no-credit --no-track-info --no-cover` sert de base à la comparaison A/B ;
- **0.9.1** : `overlayrics render --sequence` sur llvmpipe (Défilement par ligne et mot à mot, Panneau latéral, Karaoké) — le défilement monte de façon monotone puis reste fixe, une seule transition par phrase, plus d'aller-retour ; `--line-height` 1,05 / 1,25 / 2,0 change l'écart entre les lignes ; `--outline-width` 0 / 1,5 / 4 change l'épaisseur du contour des paroles (0, 5 154 puis 10 649 pixels sombres opaques dans la zone des paroles) et `--no-outline` le désactive ; détail dans [docs/ANIMATION_REFERENCE.md](docs/ANIMATION_REFERENCE.md) ;
- comparaison A/B contre l'exemple `render` de `braccato-core-rs` (révision épinglée, mêmes paroles JSON, `default-theme.json` avec `--blyrics-font-size: 44px`, Satoshi Variable + Noto Sans, root 10, 27,526 s, llvmpipe) : **canaux RVB identiques au pixel près** (Défilement 708 × 388 et Karaoké `Stage` 868 × 132 avec `--stage-scale 1`) ; l'alpha seul diffère, de ≤ 8/255 (247 au lieu de 255) sur 23 275 pixels en Défilement et 6 431 en Karaoké, parce que la composition applique l'opacité globale par défaut de l'overlay (0,97) — à opacité 1,0 les images seraient identiques. Mesure faite en 0.9.0, avant que l'adaptateur ne transmette l'interligne (1,25 par défaut) et le contour : pour la refaire en 0.9.1, donner à la référence les mêmes valeurs de thème (voir la note en section 5 de [docs/ANIMATION_REFERENCE.md](docs/ANIMATION_REFERENCE.md)) ;
- démarrage réel du démon sans Wayland ni D-Bus : socket IPC, `status`, `watch`, `toggle`, `offset`, `style`, `cache`, `diagnostics`, `autostart`, `update --check`, `quit`, `reset-learned-offset` (sortie courante et `--all`) et les préréglages ont fonctionné, avec des erreurs Wayland, D-Bus et portail journalisées proprement et sans plantage (vérifié sur les versions précédentes ; le chemin Wayland n'a pas changé depuis, hors boucle d'images) ;
- la lecture du graphe PipeWire a été vérifiée avec le démon réel sans Wayland et un faux `pw-dump` ; les fournisseurs lrc.red et YouLyPlus ont été vérifiés en réel ; la chaîne de mise à jour a été exercée en réel jusqu'à la 0.8.0 (archive `overlayrics-v0.8.0-x86_64-linux.tar.gz` vérifiée par `SHA256SUMS`, binaire répondant `overlayrics 0.8.0`) ; les raccourcis globaux ont été vérifiés contre un portail simulé.

Ce qui **n'a pas pu être testé** dans cette machine et reste à valider sur une session KDE Plasma 6 réelle (méthode dans [docs/TEST_KDE.md](docs/TEST_KDE.md)) :

- création de la surface `wlr-layer-shell`, affichage, transparence, clics traversants, mode édition à la souris et au clavier ;
- **la boucle d'images Wayland de la 0.9.0** : présentation sur callback `frame`, `fps_limit`, intervalles entre images (aucun au-delà de 1,5 rafraîchissement pendant une minute de lecture), pause, saut dans le morceau (en lecture et en pause), changement de morceau et de taille à l'écran ; le code compile et ses briques (moteur, zones, composition) sont testées, mais aucun compositeur n'a tourné ici ;
- rendu GPU matériel (wgpu + Braccato), temps de rendu réel, polices CJK/emojis (aucune police CJK, hébraïque ou arabe n'était installée dans la VM), collections `.ttc` (aucune installée), mouvement réduit à l'écran et impact sur les FPS d'un jeu en plein écran ;
- rythme de lecture et positions figées de vrais lecteurs MPRIS, délai `Delay` d'un vrai transport BlueZ, latence d'un vrai graphe PipeWire (`pw-dump`), routage réel d'un flux de lecteur vers un puits non par défaut, apprentissage réel sur 3 à 5 morceaux avec un vrai lecteur, détection MPRIS/BlueZ réelle, icône tray, portail GlobalShortcuts réel (`xdg-desktop-portal-kde`) et fenêtre de réglages `egui` ;
- le préréglage Minimal par-dessus un jeu en plein écran (lisibilité du contour, impact sur les FPS) ;
- les objectifs de performance (**60–144 fps sans image sautée, < 2 % d'un cœur au repos, < 150 Mo de RAM**) ne sont **pas mesurés** sur GPU réel.


---

## Crédits et licence

- **Auteur** : Matheotaku4 (`matheobeucler1@gmail.com`).
- **Better Lyrics** (https://github.com/better-lyrics/better-lyrics, GPL-3.0) : fournisseur de paroles (API), base des crédits Unison et référence de l'animation et du thème blanc par défaut. Version épinglée : 3.2.0.3 (commit `76e6475addd763ec7834ba63b13d483b908a0705`), dont le thème par défaut compilé (`Default.rics`) est utilisé par le moteur ; le modèle de paroles et les formats TTML/LRC suivent son écosystème. Overlayrics est publié sous GPL-3.0 pour respecter cette filiation.
- **Braccato** (MIT, https://github.com/better-lyrics/braccato) : moteur d'animation Rust `braccato-core-rs` (branche `next`, révision `b717f9328015572f1c9ad5ad36153a77984b9103`, paquet `packages/core-rs`), embarqué tel quel dans `overlayrics-render` avec le thème par défaut compilé de l'extension (`Default.rics`, `@braccato/theme-compiler` 0.1.0-beta.6) ; voir [docs/ANIMATION_REFERENCE.md](docs/ANIMATION_REFERENCE.md). La police Satoshi, propriété de la fonderie ITF (licence ITF Free Font), n'est ni incluse ni redistribuée : elle est lue dans les polices système (Satoshi ou Satoshi Variable), sinon les replis Noto / DejaVu / Liberation / FreeSans prennent le relais.
- **Better Lyrics API** et **Unison** (base communautaire Better Lyrics) : fournisseurs de paroles ; les crédits Unison sont affichés dans l'overlay.
- **LRCLIB** (https://lrclib.net) : fournisseur de paroles sans clé.
- **YouLyPlus / LyricsPlus** (https://github.com/ibratabian17/LyricsPlus) : fournisseur de paroles (API KPoe v2, reformatage des paroles et synchronisation) ; crédit « Lyrics from YouLyPlus » affiché dans l'overlay.
- **lrc.red** (https://lrc.red) : fournisseur de paroles (recherche par ISRC, TTML et LRC) ; crédit « Lyrics from lrc.red » affiché dans l'overlay.
- **iTunes Search API** et **Cover Art Archive** : recherche de pochette lorsque le lecteur n'en fournit pas.
- Bibliothèques : `wgpu`, `cosmic-text`, `smithay-client-toolkit`, `wayland-client`, `zbus`, `ksni`, `ashpd`, `eframe`/`egui`, `clap`, `reqwest`, `toml`, `tracing`, `image`, `roxmltree`, `calloop`, `pollster`, `bytemuck`, `memmap2`, `dirs`, `futures-util`, `braccato-core-rs` (git épinglé), `serde_json`.

Overlayrics est distribué sous licence **GNU General Public License v3.0 ou ultérieure** (`GPL-3.0-or-later`). Voir [LICENSE](LICENSE).
