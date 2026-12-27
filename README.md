# Overlayrics

Paroles synchronisées en surimpression pour **KDE Plasma 6 (Wayland)**. Overlayrics affiche les paroles animées du morceau en cours par-dessus toutes les fenêtres, y compris un jeu en plein écran, sans voler le focus clavier, sans intercepter les clics et sans injecter quoi que ce soit dans le jeu.

Application **100 % Rust native** : pas d'Electron, pas de Tauri, pas de webview. Le rendu passe par `wgpu` et `cosmic-text`, la surface par `wlr-layer-shell`, les médias par D-Bus (`zbus`), le tray par StatusNotifierItem (`ksni`) et les réglages par `egui`/`eframe` dans un processus séparé.

Licence : **GPL-3.0-or-later**. Voir [LICENSE](LICENSE).

---

## Fonctions

- **Détection automatique de la musique** : MPRIS sur le bus de session et `org.bluez.MediaPlayer1` sur les bus système et session (téléphone ou casque connecté en Bluetooth). Plusieurs lecteurs : priorité à celui qui joue, choix manuel possible dans les réglages.
- **Horloge de synchronisation robuste** : horloge interne monotone, interpolation entre deux positions, recalage progressif sans saccade quand la position Bluetooth arrive, gestion de la pause, du changement de morceau et des sauts.
- **Décalage réglable** : décalage global par pas de 50 ms et décalage mémorisé par morceau (utile pour la latence Bluetooth). Aucune fonction « cliquer pour avancer ».
- **Trois styles** :
  - **Karaoké** : 1 à 2 lignes, discret.
  - **Défilement** : 3 à 5 lignes qui défilent avec transitions fluides.
  - **Panneau latéral** : pochette, titre, artiste et paroles.
- **Animations** inspirées de Better Lyrics : remplissage progressif par syllabe ou par mot, mot actif légèrement agrandi avec halo, mise en valeur des notes longues, lignes inactives atténuées ou floutées, points animés pendant les passages instrumentaux, duos alignés de part et d'autre, voix de fond et chœurs plus petits.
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
install -Dm755 target/release/overlayrics ~/.local/bin/overlayrics
```

Pour un accès système (et pour le service utilisateur fourni) :

```bash
sudo install -Dm755 target/release/overlayrics /usr/bin/overlayrics
```

### Paquet de release

Le workflow [`.github/workflows/release.yml`](.github/workflows/release.yml) se déclenche sur chaque tag `v*` (par exemple `v0.1.0`). Il vérifie que le tag correspond à la version de `Cargo.toml`, lance les tests, compile en mode release, puis publie une archive `overlayrics-vX.Y.Z-x86_64-linux.tar.gz` avec `SHA256SUMS`. Pour l'instant, aucun tag n'a été poussé : le workflow n'a donc pas encore tourné sur GitHub (le même build release `--locked` a été vérifié localement) :

```bash
git tag v0.1.0 && git push origin v0.1.0   # déclenche la release
```

```bash
tar -xzf overlayrics-v0.1.0-x86_64-linux.tar.gz
cd overlayrics-v0.1.0-x86_64-linux
install -Dm755 overlayrics ~/.local/bin/overlayrics
install -Dm644 overlayrics.desktop ~/.local/share/applications/overlayrics.desktop
```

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
| `overlayrics diagnostics` | Diagnostic complet en JSON (GPU, Wayland, horloge, cache, raccourcis…) |
| `overlayrics settings [--tab general\|appearance\|colors\|sources\|shortcuts\|cache]` | Ouvre les réglages sur un onglet |
| `overlayrics cache stats` / `cache clear` | Statistiques ou vidage du cache de paroles (les choix et décalages sont conservés) |
| `overlayrics autostart on\|off\|status` | Lancement au démarrage de la session |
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
```

---

## Tester sur une vraie session KDE Plasma 6

Le guide pas à pas (commandes et observations attendues pour l'overlay, les clics traversants, le mode édition, le tray, les raccourcis et les réglages) est dans [`docs/TEST_KDE.md`](docs/TEST_KDE.md).

## Dépannage

- `overlayrics --debug run` : journaux détaillés (`tracing`) sur la sortie d'erreur.
- `overlayrics diagnostics` : version, GPU utilisé, erreur Wayland ou GPU éventuelle, état du cache, de l'horloge, des raccourcis et des lecteurs.
- **L'overlay ne s'affiche pas** : vérifiez `overlayrics status` (champ « alerte »), que la session est bien Wayland avec KWin Plasma 6 (`wlr-layer-shell`), et que `WAYLAND_DISPLAY` est défini pour le démon. Un échec de `wgpu` (pilote Vulkan/GL) est signalé sans arrêter le démon.
- **Aucun lecteur détecté** : `overlayrics players` liste ce que voient MPRIS et BlueZ. Pour un téléphone Bluetooth, vérifiez que le profil AVRCP est actif et que BlueZ expose `org.bluez.MediaPlayer1` (`busctl --system tree org.bluez`).
- **Raccourcis non liés** : le portail GlobalShortcuts doit être disponible sur le bus de session ; KDE peut demander une confirmation au premier lancement. Les sous-commandes CLI restent disponibles.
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
cargo test --workspace                          # 77 tests cœur + 5 tests rendu
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all --check
cargo run -p overlayrics -- --help
```

Le workflow [`.github/workflows/ci.yml`](.github/workflows/ci.yml) exécute le formatage, Clippy et les tests sur `main` et sur chaque pull request. Comme le workflow de release, il n'a pas encore tourné sur GitHub (les mêmes commandes passent localement).

### État des vérifications

Le développement a été réalisé dans une machine virtuelle **sans compositeur Wayland, sans GPU/Vulkan/EGL, sans bus D-Bus de session et sans polices système**. Ce qui a été réellement vérifié :

- compilation de tout le workspace en debug et en release ;
- `cargo clippy --workspace --all-targets -- -D warnings` sans avertissement et `cargo fmt --all --check` propre ;
- 77 tests unitaires dans `overlayrics-core` (analyse TTML/LRC/LRC enrichi/texte simple, nettoyage des métadonnées, horloge de synchronisation, configuration, cache, palette, fournisseurs avec réponses simulées) et 5 tests dans `overlayrics-render` (construction de scène, lignes, styles, points instrumentaux) ;
- démarrage réel du démon sans Wayland ni D-Bus : socket IPC, `status`, `watch`, `toggle`, `offset`, `style`, `cache`, `diagnostics`, `autostart` et `quit` ont fonctionné, avec des erreurs Wayland, D-Bus, tray et raccourcis journalisées proprement et sans plantage.

Ce qui **n'a pas pu être testé** dans cette machine et reste à valider sur une session KDE Plasma 6 réelle :

- création de la surface `wlr-layer-shell`, affichage, transparence, clics traversants, mode édition à la souris et au clavier ;
- rendu GPU réel (`wgpu` + `cosmic-text`), polices CJK/emojis, animations à l'écran et impact sur les FPS d'un jeu en plein écran ;
- détection MPRIS/BlueZ réelle, icône tray, portail GlobalShortcuts et fenêtre de réglages `egui` ;
- les objectifs de performance (**< 2 % d'un cœur au repos, < 150 Mo de RAM**) ne sont **pas mesurés** : aucun composant graphique n'a tourné ici. Les mesures restent à faire avec `top`/`ps` et `overlayrics diagnostics` sur la machine cible.

---

## Crédits et licence

- **Auteur** : Matheotaku4 (`matheobeucler1@gmail.com`).
- **Better Lyrics** (https://github.com/better-lyrics/better-lyrics, GPL-3.0) : référence pour la logique des animations (remplissage progressif, mot actif, halo, notes longues, transitions, lignes inactives, chœurs, duos). Les effets sont réimplémentés nativement en Rust dans ce projet ; aucun code de l'extension n'est embarqué. Overlayrics est publié sous GPL-3.0 pour respecter cette filiation.
- **Braccato** (MIT) : moteur de rendu et animations de mots (`wordAnimations.ts`, `theme.rs`) consultés comme référence pour les courbes et les thèmes de pulsation.
- **Better Lyrics API** et **Unison** (base communautaire Better Lyrics) : fournisseurs de paroles ; les crédits Unison sont affichés dans l'overlay.
- **LRCLIB** (https://lrclib.net) : fournisseur de paroles sans clé.
- **iTunes Search API** et **Cover Art Archive** : recherche de pochette lorsque le lecteur n'en fournit pas.
- Bibliothèques : `wgpu`, `cosmic-text`, `smithay-client-toolkit`, `wayland-client`, `zbus`, `ksni`, `ashpd`, `eframe`/`egui`, `clap`, `reqwest`, `toml`, `tracing`, `image`, `roxmltree`, `calloop`, `pollster`, `bytemuck`, `memmap2`, `dirs`, `futures-util`.

Overlayrics est distribué sous licence **GNU General Public License v3.0 ou ultérieure** (`GPL-3.0-or-later`). Voir [LICENSE](LICENSE).
