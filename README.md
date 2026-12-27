# Overlayrics

![Bannière Overlayrics](docs/assets/banner.png)

Paroles synchronisées en surimpression pour **KDE Plasma 6 (Wayland)**. Overlayrics affiche les paroles animées du morceau en cours par-dessus toutes les fenêtres, y compris un jeu en plein écran, sans voler le focus clavier, sans intercepter les clics et sans injecter quoi que ce soit dans le jeu.

Application **100 % Rust native** : pas d'Electron, pas de Tauri, pas de webview. Le rendu passe par `wgpu` et `cosmic-text`, la surface par `wlr-layer-shell`, les médias par D-Bus (`zbus`), le tray par StatusNotifierItem (`ksni`) et les réglages par `egui`/`eframe` dans un processus séparé.

Licence : **GPL-3.0-or-later**. Voir [LICENSE](LICENSE).

---

## Aperçus

![Style Défilement : paroles en surimpression au bas d'un bureau KDE Plasma 6](docs/assets/overlay-defilement.png)

| Panneau latéral | Réglages — onglet Mises à jour |
| --- | --- |
| ![Style Panneau latéral : pochette, titre, artiste et paroles](docs/assets/panneau-lateral.png) | ![Onglet Mises à jour des réglages](docs/assets/reglages-mises-a-jour.png) |

![Animation style Apple Music : balayage feutré d'un mot, emphase d'un mot tenu, lignes voisines atténuées et floutées](docs/assets/animation-apple-music.png)

Ces images sont des illustrations créées pour le README (maquettes), pas des captures d'écran : le rendu réel dépend de la police, du thème, du lecteur et du morceau. Les paroles, le morceau et l'artiste montrés sont inventés.

---

## Fonctions

- **Détection automatique de la musique** : MPRIS sur le bus de session et `org.bluez.MediaPlayer1` sur les bus système et session (téléphone ou casque connecté en Bluetooth). Plusieurs lecteurs : priorité à celui qui joue, choix manuel possible dans les réglages.
- **Horloge de synchronisation robuste** : horloge interne monotone, interpolation entre deux positions, recalage progressif sans saccade quand la position Bluetooth arrive, gestion de la pause, du changement de morceau et des sauts.
- **Décalage réglable** : décalage global par pas de 50 ms et décalage mémorisé par morceau (utile pour la latence Bluetooth). Aucune fonction « cliquer pour avancer ».
- **Trois styles** :
  - **Karaoké** : 1 à 2 lignes, discret.
  - **Défilement** : 3 à 5 lignes qui défilent avec transitions fluides.
  - **Panneau latéral** : pochette, titre, artiste et paroles.
- **Animation style Apple Music** (réimplémentée en Rust d'après les descriptions publiques d'Apple et la recréation open source AMLL) :
  - balayage progressif par mot avec un bord doux de 0,5 em de la police ; sur la ligne active, les mots pas encore chantés restent à 40 % d'opacité et les mots chantés passent à pleine opacité dans la couleur d'accent (blanc par défaut) ;
  - chaque mot chanté monte doucement de 0,05 em (`ease-out` sur au moins 1 s) et garde sa hauteur ; un mot tenu (≥ 1 s, 2 à 7 lettres, ou toute longueur en japonais, coréen ou chinois) reçoit l'emphase : chaque lettre s'élève et grossit en cascade (jusqu'à +12 %, légère poussée latérale) avec un halo ; le dernier mot de la ligne est renforcé (× 1,6 pour l'échelle, × 1,5 pour le halo, × 1,2 pour la durée) ;
  - ligne active à 100 %, lignes voisines de part et d'autre à 60 % d'opacité puis 42, 30, 20, 14 %, flou croissant de 1 à 5 px (mis à l'échelle de la police, plafonné à 6,25 px), échelle 97 % pour les lignes inactives ; à chaque changement de ligne, l'opacité, le flou et l'échelle des lignes glissent vers leur nouvelle valeur en 400 ms et l'ancienne ligne s'éteint en fondu de 400 ms ;
  - défilement par ressort amorti (masse 0,9, raideur 170 à 220 selon l'intervalle entre les lignes, amortissement 2,2 × √raideur ; ressort lent 90/15 pour les passages instrumentaux et la première ligne ; saut direct sur une recherche ou un grand déplacement ; ligne active alignée à 35 % de la hauteur en Défilement et 40 % en Panneau latéral) ;
  - paroles synchronisées par ligne (LRC simple) : les instants des mots sont estimés par le nombre de syllabes sur la durée de la ligne, pour obtenir le même balayage ; points animés pendant les passages instrumentaux, duos alignés de part et d'autre, voix de fond et chœurs plus petits.
- **Sources de paroles modulaires** : Better Lyrics API (clé `X-API-Key` facultative), Unison, LRCLIB. Activation et ordre configurables. Les formats TTML (syllabe, mot, chœurs, duos, ruptures), LRC, LRC enrichi et texte simple sont convertis vers un modèle interne unique. La synchronisation la plus fine n'est retenue que si la durée et l'artiste correspondent ; aucune synchronisation mot à mot n'est inventée pour du texte brut.
- **Choix manuel** : recherche sur toutes les sources, candidats avec aperçu, sélection, import d'un fichier `.lrc` ou `.ttml`, option « pas de paroles ». Le choix est mémorisé pour le morceau.
- **Pochette et couleurs** : pochette du lecteur si elle existe, sinon iTunes Search API puis Cover Art Archive. Palette extraite de la pochette avec contraste garanti (WCAG) sur fond clair ou sombre, ou couleurs personnalisées.
- **Contrôle** : icône tray (afficher/masquer, mode édition, choisir les paroles, réglages, quitter), raccourcis globaux par portail XDG `GlobalShortcuts`, sous-commandes CLI à lier soi-même dans KDE, fenêtre de réglages avec aperçu immédiat.
- **Mode édition** : l'overlay accepte la souris pour le déplacer, le redimensionner (poignée en bas à droite) et changer la taille du texte à la molette. `Échap`, le raccourci ou le menu rendent les clics traversants.
- **Sobriété** : aucun rendu quand l'overlay est masqué ou à l'arrêt ; rendu cadencé par les frame callbacks et un minuteur armé uniquement pendant la lecture ; cache disque pour les paroles et les pochettes ; tolérance aux pannes réseau, D-Bus, Wayland et GPU.

---

## Prérequis

- **KDE Plasma 6 sur Wayland** (KWin), avec le protocole `wlr-layer-shell`.
- **Vulkan** ou **OpenGL ES / EGL** fonctionnel pour `wgpu`.
- **D-Bus** de session (MPRIS, tray, portail) et bus système (BlueZ).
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

Le workflow [`.github/workflows/release.yml`](.github/workflows/release.yml) se déclenche sur chaque tag `v*` (par exemple `v0.3.0`). Il vérifie que le tag correspond à la version de `Cargo.toml`, lance les tests, compile en mode release, puis publie une archive `overlayrics-vX.Y.Z-x86_64-linux.tar.gz` avec `SHA256SUMS` :

```bash
git tag v0.3.0 && git push origin v0.3.0   # déclenche la release
```

Le workflow accepte aussi une branche nommée `vX.Y.Z` (par exemple `v0.3.0`) : il vérifie la version de `Cargo.toml`, lance les tests, construit et publie la release, crée le tag `vX.Y.Z` sur le commit poussé s'il manque, puis supprime la branche. C'est utile quand l'outil de développement ne permet pas de pousser de tag.

```bash
tar -xzf overlayrics-v0.3.0-x86_64-linux.tar.gz
cd overlayrics-v0.3.0-x86_64-linux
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

- Depuis les réglages (onglet **Général**) ou en ligne de commande : `overlayrics autostart on` crée `~/.config/autostart/overlayrics.desktop`.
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
| `overlayrics offset +50` / `-100` | Décale les paroles (décalage global) |
| `overlayrics set-offset -150` | Règle le décalage global en ms |
| `overlayrics track-offset +50` | Décale le morceau en cours |
| `overlayrics set-track-offset -100` | Règle le décalage du morceau en ms |
| `overlayrics reset-track-offset` | Annule le décalage du morceau |
| `overlayrics style karaoke\|scroll\|panel` | Change de style (`overlayrics style` seul = style suivant) |
| `overlayrics lyrics next` (ou `next`) | Alternative de paroles suivante |
| `overlayrics search <titre artiste>` | Recherche manuelle sur toutes les sources actives |
| `overlayrics lyrics import <fichier.lrc\|.ttml>` (ou `import`) | Importe un fichier local pour le morceau en cours |
| `overlayrics no-lyrics` / `clear-lyrics` | Marque « pas de paroles » / oublie le choix manuel |
| `overlayrics status` | Résumé de l'état courant |
| `overlayrics watch` | Suit les changements d'état (une ligne par événement) |
| `overlayrics players` | Liste les lecteurs média détectés |
| `overlayrics select-player <id>` / `--auto` | Choisit le lecteur prioritaire / revient à l'automatique |
| `overlayrics diagnostics` | Diagnostic complet en JSON (GPU, Wayland, horloge, cache, raccourcis, mise à jour…) |
| `overlayrics settings [--tab general\|appearance\|colors\|sources\|shortcuts\|updates\|cache]` | Ouvre les réglages sur un onglet |
| `overlayrics cache stats` / `cache clear` | Statistiques ou vidage du cache de paroles (les choix et décalages sont conservés) |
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

- **Général** : style, écran (nom de sortie KWin, vide = écran principal), position (préréglages ou personnalisée), marges, taille, police, taille du texte, interligne, opacité, limite d'images par seconde, seuil des points instrumentaux, masquage en pause ou sans paroles, lancement au démarrage, décalage global et par morceau, lecteur média prioritaire.
- **Apparence** : fond arrondi et son opacité, rayon des coins, contour du texte et épaisseur, titre et artiste, crédit de la source, points instrumentaux, pochette, police et taille.
- **Couleurs** : mode automatique (palette de la pochette, contraste garanti) ou personnalisé (accent, texte chanté, texte non chanté, fond, chœurs) avec sélecteurs et codes hexadécimaux.
- **Sources & paroles** : ordre et activation des fournisseurs, clé API Better Lyrics, recherche manuelle, candidats avec aperçu, choix, alternative suivante, import `.lrc`/`.ttml`, « pas de paroles », oubli du choix manuel.
- **Raccourcis** : activation, déclencheurs, état de liaison renvoyé par le portail.
- **Mises à jour** : recherche automatique, version installée et dernière version publiée, date de la dernière vérification, message d'état ou d'erreur, boutons `Vérifier maintenant`, `Installer la mise à jour`, `Redémarrer Overlayrics`, lien vers la release et notes de version.
- **Cache & diagnostic** : statistiques et vidage du cache, version, GPU, état de l'overlay, lecteurs détectés, erreurs éventuelles.

---

## Paroles, sources et crédits

Les fournisseurs sont des modules derrière une interface commune (`crates/core/src/providers`), activables, désactivables et réordonnables. Chaque requête utilise un `User-Agent` identifiable (`Overlayrics/<version> (https://github.com/Matheotaku4/Overlayrics)`), respecte un délai minimal entre requêtes et honore `Retry-After` en cas de `429`.

| Ordre par défaut | Source | Clé | Remarques |
| --- | --- | --- | --- |
| 1 | **Better Lyrics API** (`api.betterlyrics.org`) | `X-API-Key` facultative | Résultats en cache accessibles sans clé ; une recherche nouvelle peut répondre `401`, la source suivante est alors essayée. L'API n'a pas de point d'entrée de recherche : le choix manuel ne cible que le morceau en cours pour cette source. |
| 2 | **Unison** (`unison.betterlyrics.org`) | aucune | Base communautaire de Better Lyrics ; recherche par titre et artiste (pas besoin d'identifiant YouTube). Chaque document porte un crédit affiché dans l'overlay. |
| 3 | **LRCLIB** (`lrclib.net`) | aucune | Recherche par titre, artiste, album et durée ; `get`, `get/{id}`, `search`. |

- **Choix de la meilleure correspondance** : syllabe > mot > ligne > texte simple, à condition que la durée et l'artiste correspondent. Un texte simple n'est jamais promu en synchronisation mot à mot. Les métadonnées sont nettoyées avant recherche (`(Official Video)`, `feat.`, `Remastered`, `- Topic`, etc.).
- **Crédit affiché** : la source utilisée est toujours visible (option `show_credit`, activée par défaut). Le crédit Unison (« Lyrics from Unison · submitted by … ») doit rester affiché.
- **Cache** : les paroles et pochettes sont mises en cache sur disque ; les choix manuels et les décalages par morceau sont mémorisés par clé de morceau (titre, artiste, durée nettoyés).

---

## Fichiers et configuration

| Élément | Emplacement |
| --- | --- |
| Configuration TOML | `$XDG_CONFIG_HOME/overlayrics/config.toml` (défaut `~/.config/overlayrics/config.toml`) |
| Cache des paroles | `$XDG_CACHE_HOME/overlayrics/lyrics/` |
| Cache des pochettes | `$XDG_CACHE_HOME/overlayrics/covers/` |
| Choix manuels | `$XDG_CACHE_HOME/overlayrics/choices.json` |
| Décalages par morceau | `$XDG_CACHE_HOME/overlayrics/track-offsets.json` |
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
show_cover = true
show_credit = true
show_instrumental = true
show_track_info = true

[colors]
mode = "auto"                # "auto" | "custom"
accent = "#ffb4a8"
sung = "#ffffff"
unsung = "#f2e9e4"
background = "#0b0b10"
backing = "#e8c27a"

[sources]
order = ["betterlyrics", "unison", "lrclib"]
betterlyrics_api_key = ""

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

Le guide pas à pas (commandes et observations attendues pour l'overlay, les clics traversants, le mode édition, le tray, les raccourcis et les réglages) est dans [`docs/TEST_KDE.md`](docs/TEST_KDE.md).

## Dépannage

- `overlayrics --debug run` : journaux détaillés (`tracing`) sur la sortie d'erreur.
- `overlayrics diagnostics` : version, GPU utilisé, erreur Wayland ou GPU éventuelle, état du cache, de l'horloge, des raccourcis et des lecteurs.
- **L'overlay ne s'affiche pas** : vérifiez `overlayrics status` (champ « alerte »), que la session est bien Wayland avec KWin Plasma 6 (`wlr-layer-shell`), et que `WAYLAND_DISPLAY` est défini pour le démon. Un échec de `wgpu` (pilote Vulkan/GL) est signalé sans arrêter le démon.
- **Aucun lecteur détecté** : `overlayrics players` liste ce que voient MPRIS et BlueZ. Pour un téléphone Bluetooth, vérifiez que le profil AVRCP est actif et que BlueZ expose `org.bluez.MediaPlayer1` (`busctl --system tree org.bluez`).
- **Raccourcis non liés** : le portail GlobalShortcuts doit être disponible sur le bus de session et le fichier `io.github.matheotaku4.Overlayrics.desktop` doit être installé dans `~/.local/share/applications/` ou `/usr/share/applications/` (sans identifiant d'application, le portail répond `An app id is required`). KDE peut demander une confirmation au premier lancement. Les sous-commandes CLI restent disponibles.
- **Mise à jour** : `overlayrics update --check` affiche le résultat sans rien installer ; `overlayrics diagnostics` contient l'objet `update`. En cas d'erreur réseau ou GitHub, le message exact apparaît dans l'onglet **Mises à jour**. Pour publier une version : monter la version dans `Cargo.toml`, puis pousser le tag `vX.Y.Z` correspondant.
- **Paroles introuvables ou mauvaise synchronisation** : ouvrez les réglages, onglet **Sources & paroles**, cherchez manuellement, choisissez un autre candidat, importez un fichier ou marquez « pas de paroles ». Ajustez le décalage avec `overlayrics offset ±50`.

---

## Développement

```
crates/
  core/    overlayrics-core   modèle de paroles, analyse TTML/LRC, horloge de synchro,
                              configuration, palette, cache, fournisseurs, protocole IPC
  render/  overlayrics-render rendu wgpu + cosmic-text (atlas de glyphes, shaders WGSL,
                              styles Karaoké / Défilement / Panneau latéral, animations)
  app/     overlayrics        binaire : démon, overlay layer-shell, MPRIS/BlueZ, tray,
                              raccourcis, client CLI, fenêtre de réglages egui
```

```bash
cargo test --workspace                          # 81 tests cœur + 7 tests application + 8 tests rendu
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all --check
cargo run -p overlayrics -- --help
```

Le workflow [`.github/workflows/ci.yml`](.github/workflows/ci.yml) exécute le formatage, Clippy et les tests sur `main` et sur chaque pull request. Il tourne sur GitHub depuis le commit `d4b0f01` (exécutions réussies).

### État des vérifications

Le développement a été réalisé dans une machine virtuelle **sans compositeur Wayland, sans GPU/Vulkan/EGL, sans bus D-Bus de session et sans polices système**. Ce qui a été réellement vérifié :

- compilation de tout le workspace en debug et en release ;
- `cargo clippy --workspace --all-targets -- -D warnings` sans avertissement et `cargo fmt --all --check` propre ;
- 81 tests unitaires dans `overlayrics-core` (analyse TTML/LRC/LRC enrichi/texte simple, nettoyage des métadonnées, horloge de synchronisation, configuration, cache, palette, fournisseurs avec réponses simulées, protocole IPC, balayage, flottement, emphase, flou, ressorts et constantes d'animation style Apple Music), 8 tests dans `overlayrics-render` (construction de scène, lignes, styles, points instrumentaux, découpage en mots, flou du halo, balayage et emphase style Apple Music) et 7 tests dans `overlayrics` (comparaison de versions, SHA-256, lecture de `SHA256SUMS`, réponse GitHub, extraction `.tar.gz`, remplacement atomique du binaire, chemin de l'exécutable après remplacement) ;
- démarrage réel du démon sans Wayland ni D-Bus : socket IPC, `status`, `watch`, `toggle`, `offset`, `style`, `cache`, `diagnostics`, `autostart`, `update --check` et `quit` ont fonctionné, avec des erreurs Wayland, D-Bus, tray et raccourcis journalisées proprement et sans plantage.
- la chaîne de mise à jour a été exercée en réel : un build de test `0.0.9` a vu la release GitHub `v0.1.0` (« Mise à jour 0.1.0 disponible »), `overlayrics update` a téléchargé l'archive publiée, vérifié `SHA256SUMS`, extrait le binaire et remplacé l'exécutable (le fichier installé répond ensuite `overlayrics 0.1.0`) ; `overlayrics restart` a été vérifié après remplacement de l'exécutable sur disque (le démon relance le nouveau fichier et répond) ; le démon `0.3.0` face à la release `v0.3.0` répond « Overlayrics est à jour (version 0.3.0) » (et `0.2.0` face à `v0.1.0` répondait déjà « Overlayrics est à jour »).
- les glyphes et leurs animations ont été exercés par un test de rendu avec une police Noto Sans installée dans le dossier utilisateur : pour les paroles synchronisées mot et ligne, les trois styles produisent le balayage feutré ; l'animation à l'écran elle-même n'a pas pu être regardée.
- le rendu de l'interface (overlay Wayland, fenêtre de réglages et onglet **Mises à jour**, animation à l'écran) n'a pas pu être vu dans cette machine : il reste à valider sur la session KDE.

Ce qui **n'a pas pu être testé** dans cette machine et reste à valider sur une session KDE Plasma 6 réelle :

- création de la surface `wlr-layer-shell`, affichage, transparence, clics traversants, mode édition à la souris et au clavier ;
- rendu GPU réel (`wgpu` + `cosmic-text`), polices CJK/emojis, animations à l'écran et impact sur les FPS d'un jeu en plein écran ;
- détection MPRIS/BlueZ réelle, icône tray, portail GlobalShortcuts et fenêtre de réglages `egui` ;
- les objectifs de performance (**< 2 % d'un cœur au repos, < 150 Mo de RAM**) ne sont **pas mesurés** : aucun composant graphique n'a tourné ici. Les mesures restent à faire avec `top`/`ps` et `overlayrics diagnostics` sur la machine cible.

---

## Crédits et licence

- **Auteur** : Matheotaku4 (`matheobeucler1@gmail.com`).
- **Apple Music** : référence visuelle de l'animation des paroles (mot à mot, ligne active mise en avant, lignes suivantes atténuées, défilement fluide). Le guide TTML d'Apple, le brevet US 11,675,563 et la présentation d'Apple Music Sing décrivent le comportement ; Apple ne publie pas les constantes de mouvement.
- **AMLL** (applemusic-like-lyrics, https://github.com/amll-dev/applemusic-like-lyrics, AGPL-3.0) : recréation open source de l'animation Apple Music consultée comme référence pour les valeurs (bord doux du balayage 0,5 em, mot non chanté à 40 %, flottement 0,05 em, emphase par lettre, ressorts de défilement et de taille de ligne). Les formules sont réimplémentées en Rust dans `crates/core/src/anim.rs` ; aucun code n'est repris.
- **Better Lyrics** (https://github.com/better-lyrics/better-lyrics, GPL-3.0) : fournisseur de paroles (API) et première référence d'animation (version 0.2.0) ; le modèle de paroles, les formats TTML/LRC et les crédits Unison suivent son écosystème. Overlayrics est publié sous GPL-3.0 pour respecter cette filiation.
- **Braccato** (MIT) : premier moteur d'animation consulté pour la version 0.2.0.
- **Better Lyrics API** et **Unison** (base communautaire Better Lyrics) : fournisseurs de paroles ; les crédits Unison sont affichés dans l'overlay.
- **LRCLIB** (https://lrclib.net) : fournisseur de paroles sans clé.
- **iTunes Search API** et **Cover Art Archive** : recherche de pochette lorsque le lecteur n'en fournit pas.
- Bibliothèques : `wgpu`, `cosmic-text`, `smithay-client-toolkit`, `wayland-client`, `zbus`, `ksni`, `ashpd`, `eframe`/`egui`, `clap`, `reqwest`, `toml`, `tracing`, `image`, `roxmltree`, `calloop`, `pollster`, `bytemuck`, `memmap2`, `dirs`, `futures-util`.

Overlayrics est distribué sous licence **GNU General Public License v3.0 ou ultérieure** (`GPL-3.0-or-later`). Voir [LICENSE](LICENSE).
