//! Overlayrics: paroles synchronisées en surimpression pour KDE Plasma 6
//! (Wayland). Ce binaire contient le démon (`run`), le client CLI et la
//! fenêtre de réglages (`settings`, lancée dans un processus séparé).

mod daemon;
mod ipc;
mod media;
mod output;
mod overlay;
mod render_cli;
mod settings;
mod shortcuts;
mod tray;
mod update;

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{anyhow, bail, Context, Result};
use calloop::EventLoop;
use clap::{Parser, Subcommand};
use overlayrics_core::config::{Config, ShortcutsConfig};
use overlayrics_core::paths::Paths;
use overlayrics_core::protocol::{socket_path, Command, Reply, Request, StateSnapshot};
use tracing_subscriber::EnvFilter;

use crate::daemon::{summary_line, AppEvent, Daemon};
use crate::ipc::Subscribers;
use crate::overlay::OverlayState;

#[derive(Parser, Debug)]
#[command(
    name = "overlayrics",
    version,
    about = "Paroles synchronisées en surimpression sur KDE Plasma 6 (Wayland)",
    long_about = "Overlayrics affiche les paroles synchronisées du morceau en cours dans un calque Wayland transparent, sans voler le focus clavier et sans injection dans le jeu."
)]
struct Cli {
    /// Journalisation détaillée (débogage)
    #[arg(long, global = true)]
    debug: bool,
    /// Sortie JSON brute
    #[arg(long, global = true)]
    json: bool,
    #[command(subcommand)]
    command: Option<Commands>,
}

#[derive(Subcommand, Debug)]
enum Commands {
    /// Lance le démon : overlay, zone de notification, raccourcis globaux et IPC
    Run,
    /// Affiche ou masque l'overlay
    Toggle,
    /// Affiche l'overlay
    Show,
    /// Masque l'overlay
    Hide,
    /// Active ou désactive le mode édition (déplacer, redimensionner, molette = taille)
    Edit,
    /// Décale les paroles dans le temps (ex. `+50`, `-100`)
    Offset {
        #[arg(allow_hyphen_values = true)]
        value: String,
    },
    /// Règle le décalage global en millisecondes
    #[command(name = "set-offset")]
    SetOffset {
        #[arg(allow_hyphen_values = true)]
        ms: i32,
    },
    /// Décale les paroles pour le morceau en cours (ex. `+50`, `-100`)
    #[command(name = "track-offset")]
    TrackOffset {
        #[arg(allow_hyphen_values = true)]
        value: String,
    },
    /// Règle le décalage du morceau en cours en millisecondes
    #[command(name = "set-track-offset")]
    SetTrackOffset {
        #[arg(allow_hyphen_values = true)]
        ms: i32,
    },
    /// Annule le décalage du morceau en cours
    #[command(name = "reset-track-offset")]
    ResetTrackOffset,
    /// Oublie le décalage appris pour la sortie audio (toutes avec `--all`)
    #[command(name = "reset-learned-offset")]
    ResetLearnedOffset {
        /// Oublie le décalage appris pour toutes les sorties audio
        #[arg(long)]
        all: bool,
    },
    /// Change de style : karaoke, scroll, panel ou next
    Style { value: Option<String> },
    /// Applique un préréglage d'apparence : better_lyrics (défaut), minimal,
    /// size_small, size_normal, size_large, opacity_normal, opacity_light,
    /// opacity_none. Sans argument : liste les préréglages.
    Preset { value: Option<String> },
    /// Gestion des paroles : next, search, import, none, clear
    Lyrics {
        #[command(subcommand)]
        action: LyricsAction,
    },
    /// Recherche manuelle des paroles (tous les fournisseurs actifs)
    Search { query: Vec<String> },
    /// Passe à l'alternative de paroles suivante
    Next,
    /// Importe un fichier .lrc ou .ttml pour le morceau en cours
    Import { path: String },
    /// Marque le morceau en cours comme « pas de paroles »
    NoLyrics,
    /// Oublie le choix manuel du morceau en cours
    ClearLyrics,
    /// Affiche l'état courant (lecteur, morceau, paroles, réglages)
    Status,
    /// Suit les changements d'état en continu (une ligne par événement)
    Watch,
    /// Ouvre la fenêtre de réglages (processus séparé)
    Settings {
        /// Onglet initial : appearance, overlay, lyrics, shortcuts, updates, system
        #[arg(long)]
        tab: Option<String>,
    },
    /// Liste les lecteurs média détectés (MPRIS et Bluetooth)
    Players,
    /// Choisit le lecteur média prioritaire (identifiant vide = automatique)
    #[command(name = "select-player")]
    SelectPlayer {
        id: String,
        /// Revient à la sélection automatique
        #[arg(long)]
        auto: bool,
    },
    /// Données de diagnostic (JSON)
    Diagnostics,
    /// Cache des paroles : `clear` ou `stats`
    Cache {
        #[command(subcommand)]
        action: CacheAction,
    },
    /// Affiche le chemin du fichier de configuration
    Config,
    /// Lancement au démarrage : `on`, `off` ou `status`
    Autostart { value: Option<String> },
    /// Vérifie les mises à jour ; installe la dernière version publiée
    Update {
        /// Vérifie seulement, sans installer
        #[arg(long)]
        check: bool,
    },
    /// Redémarre le démon (pour utiliser une mise à jour installée)
    Restart,
    /// Arrête le démon
    Quit,
    /// Affiche la configuration effective (TOML)
    ShowConfig,
    /// Rend une image PNG hors écran d'un fichier de paroles à un instant donné
    /// (harnais de comparaison A/B, sans Wayland)
    Render {
        /// Fichier de paroles (.ttml, .lrc ou .txt)
        #[arg(long)]
        lyrics: String,
        /// Temps des paroles en millisecondes
        #[arg(long)]
        time: u64,
        /// Fichier PNG de sortie (ou dossier de sortie avec --sequence)
        #[arg(long)]
        out: String,
        /// Rejoue les N millisecondes précédant --time pour retrouver l'état de lecture
        #[arg(long, default_value_t = 0)]
        preroll: u64,
        /// Rend une séquence FROM:TO:FPS dans le dossier --out (lecture continue)
        #[arg(long)]
        sequence: Option<String>,
        /// Style : karaoke, scroll ou panel
        #[arg(long, default_value = "scroll")]
        style: String,
        /// Largeur en pixels
        #[arg(long, default_value_t = 760)]
        width: u32,
        /// Hauteur en pixels
        #[arg(long, default_value_t = 440)]
        height: u32,
        /// Facteur d'échelle
        #[arg(long, default_value_t = 1.0)]
        scale: f32,
        /// Taille de police en pixels logiques
        #[arg(long, default_value_t = 44.0)]
        font_size: f32,
        /// Interligne
        #[arg(long, default_value_t = 1.25)]
        line_height: f32,
        /// Famille de police (vide = police système)
        #[arg(long, default_value = "")]
        font_family: String,
        /// N'affiche pas le fond arrondi
        #[arg(long)]
        no_background: bool,
        /// N'affiche pas le contour des glyphes
        #[arg(long)]
        no_outline: bool,
        /// Épaisseur du contour des glyphes, en pixels logiques
        #[arg(long, default_value_t = 1.5)]
        outline_width: f32,
        /// N'affiche pas la source des paroles
        #[arg(long)]
        no_credit: bool,
        /// N'affiche pas le titre et l'artiste
        #[arg(long)]
        no_track_info: bool,
        /// N'affiche pas la pochette
        #[arg(long)]
        no_cover: bool,
        /// Désactive les animations de mouvement (wobble, échelle, points)
        #[arg(long)]
        reduced_motion: bool,
    },
}

#[derive(Subcommand, Debug)]
enum LyricsAction {
    /// Passe à l'alternative suivante
    Next,
    /// Recherche manuelle
    Search { query: Vec<String> },
    /// Importe un fichier .lrc ou .ttml
    Import { path: String },
    /// Marque le morceau comme sans paroles
    None,
    /// Oublie le choix manuel
    Clear,
}

#[derive(Subcommand, Debug)]
enum CacheAction {
    Clear,
    Stats,
}

fn init_tracing(debug: bool) {
    let default = if debug { "debug" } else { "info" };
    let filter = std::env::var("OVERLAYRICS_LOG")
        .ok()
        .and_then(|v| EnvFilter::try_new(v).ok())
        .or_else(|| EnvFilter::try_from_default_env().ok())
        .unwrap_or_else(|| EnvFilter::new(format!("overlayrics={default},{default}")));
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .with_target(false)
        .try_init();
}

fn parse_signed(input: &str) -> Result<i32> {
    let s = input.trim();
    if s.is_empty() {
        bail!("valeur vide");
    }
    let (neg, digits) = match s.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, s.strip_prefix('+').unwrap_or(s)),
    };
    let n: i32 = digits
        .parse()
        .with_context(|| format!("nombre invalide : {input:?}"))?;
    if n < 0 {
        bail!("nombre invalide : {input:?}");
    }
    Ok(if neg { -n } else { n })
}

fn format_mmss(ms: u64) -> String {
    let secs = ms / 1000;
    format!("{}:{:02}", secs / 60, secs % 60)
}

fn print_state_text(state: &StateSnapshot) {
    println!("{}", summary_line(state));
    if let Some(t) = &state.track {
        let dur = state
            .duration_ms
            .map(format_mmss)
            .unwrap_or_else(|| "?".into());
        println!("  morceau   : {} — {} ({})", t.title, t.artist, dur);
        println!("  lecteur   : {}", t.player);
    }
    match &state.lyrics {
        Some(l) => {
            println!(
                "  paroles   : {} · {} · {} lignes",
                l.source_label, l.format, l.line_count
            );
            if let Some(c) = &l.credit {
                println!("  crédit    : {}", c.text());
            }
        }
        None => {
            if state.fetching {
                println!("  paroles   : recherche en cours…");
            } else if let Some(e) = &state.lyrics_error {
                println!("  paroles   : {e}");
            }
        }
    }
    let active = state.config.general.style.label();
    println!(
        "  style     : {active} · overlay {} · édition {}",
        if state.visible { "visible" } else { "masqué" },
        if state.edit_mode { "oui" } else { "non" }
    );
    println!(
        "  texte     : {} px · fond {}",
        state.config.overlay.font_size,
        if state.config.overlay.background {
            format!(
                "{} %",
                (state.config.overlay.background_opacity * 100.0).round()
            )
        } else {
            "désactivé".into()
        }
    );
    println!(
        "  décalage  : global {} ms · morceau {} ms · sortie auto {:+} ms · appris {:+} ms",
        state.config.overlay.offset_ms,
        state.per_track_offset_ms,
        state.auto_offset_ms,
        state.learned_offset_ms
    );
    if let Some(choice) = &state.manual_choice {
        println!("  choix     : {choice}");
    }
    if let Some(gpu) = &state.gpu {
        println!("  GPU       : {gpu}");
    }
    let u = &state.update;
    if u.busy || u.available || u.restart_required || u.message.is_some() {
        println!(
            "  mise à jour : {}",
            u.message.as_deref().unwrap_or("vérification en cours")
        );
    }
    if let Some(err) = &state.overlay_error {
        println!("  alerte    : {err}");
    }
}

fn print_presets() {
    println!("Préréglages Overlayrics (overlayrics preset <nom>) :");
    for group in overlayrics_core::presets::PresetGroup::ALL {
        println!("  {} :", group.label());
        for p in overlayrics_core::presets::Preset::group_presets(group) {
            println!("    {:<16} {:<26} {}", p.id(), p.label(), p.description());
        }
    }
    println!(
        "Le préréglage par défaut est « {} » ({}).",
        overlayrics_core::presets::Preset::BetterLyrics.label(),
        overlayrics_core::presets::Preset::BetterLyrics.id()
    );
}

fn print_update_status(u: &overlayrics_core::protocol::UpdateStatus) {
    println!(
        "Overlayrics {} · dernière version publiée : {}",
        u.current_version,
        u.latest_version.as_deref().unwrap_or("inconnue")
    );
    if u.busy {
        println!("Vérification en cours…");
    }
    if let Some(msg) = &u.message {
        println!("{msg}");
    }
    if u.available {
        if let Some(url) = &u.release_url {
            println!("Page de la version : {url}");
        }
    }
}

/// Poll the daemon until the current update operation finishes.
fn wait_for_update(timeout: Duration) -> Result<StateSnapshot> {
    let start = std::time::Instant::now();
    loop {
        std::thread::sleep(Duration::from_millis(200));
        let reply = ipc::send(Command::Status)?;
        if let Some(state) = reply.state {
            if !state.update.busy {
                return Ok(*state);
            }
        }
        if start.elapsed() > timeout {
            bail!("délai dépassé en attendant la mise à jour");
        }
    }
}

fn run_update_cli(check_only: bool, json: bool) -> Result<()> {
    ipc::send(Command::CheckUpdate)?;
    let mut state = wait_for_update(Duration::from_secs(45))?;
    if !check_only && state.update.available && !state.update.restart_required {
        ipc::send(Command::InstallUpdate)?;
        state = wait_for_update(Duration::from_secs(180))?;
    }
    if json {
        println!("{}", serde_json::to_string_pretty(&state.update)?);
        return Ok(());
    }
    print_update_status(&state.update);
    if state.update.restart_required {
        println!("Redémarrez le démon pour utiliser la nouvelle version : overlayrics restart");
    } else if !check_only && state.update.available {
        println!("Installez la mise à jour avec : overlayrics update");
    }
    Ok(())
}

fn run_client(command: &Commands, json: bool) -> Result<()> {
    if let Commands::Update { check } = command {
        return run_update_cli(*check, json);
    }
    if let Commands::Preset { value: None } = command {
        if json {
            use overlayrics_core::presets::{Preset, PresetGroup};
            let groups: Vec<serde_json::Value> = PresetGroup::ALL
                .iter()
                .map(|group| {
                    let presets: Vec<serde_json::Value> = Preset::group_presets(*group)
                        .iter()
                        .map(|p| {
                            serde_json::json!({
                                "id": p.id(),
                                "label": p.label(),
                                "description": p.description(),
                                "default": *p == Preset::BetterLyrics,
                            })
                        })
                        .collect();
                    serde_json::json!({ "group": group.label(), "presets": presets })
                })
                .collect();
            let value = serde_json::json!({
                "default": Preset::BetterLyrics.id(),
                "groups": groups,
            });
            println!("{}", serde_json::to_string_pretty(&value)?);
        } else {
            print_presets();
        }
        return Ok(());
    }
    let cmd = match command {
        Commands::Run
        | Commands::Settings { .. }
        | Commands::Watch
        | Commands::ShowConfig
        | Commands::Update { .. }
        | Commands::Render { .. } => {
            unreachable!()
        }
        Commands::Toggle => Command::Toggle,
        Commands::Show => Command::Show,
        Commands::Hide => Command::Hide,
        Commands::Edit => Command::Edit,
        Commands::Offset { value } => Command::Offset {
            delta_ms: parse_signed(value)?,
        },
        Commands::SetOffset { ms } => Command::SetOffset { ms: *ms },
        Commands::TrackOffset { value } => Command::TrackOffset {
            delta_ms: parse_signed(value)?,
        },
        Commands::SetTrackOffset { ms } => Command::SetTrackOffset { ms: *ms },
        Commands::ResetTrackOffset => Command::ResetTrackOffset,
        Commands::ResetLearnedOffset { all } => Command::ResetLearnedOffset { all: *all },
        Commands::Style { value } => match value.as_deref().unwrap_or("next") {
            "next" => Command::StyleNext,
            other => Command::SetStyle {
                style: other.to_string(),
            },
        },
        Commands::Preset { value } => Command::SetPreset {
            preset: value.clone().unwrap_or_default(),
        },
        Commands::Lyrics { action } => match action {
            LyricsAction::Next => Command::LyricsNext,
            LyricsAction::Search { query } => Command::Search {
                query: query.join(" "),
            },
            LyricsAction::Import { path } => Command::Import { path: path.clone() },
            LyricsAction::None => Command::NoLyrics,
            LyricsAction::Clear => Command::ClearLyricsOverride,
        },
        Commands::Search { query } => Command::Search {
            query: query.join(" "),
        },
        Commands::Next => Command::LyricsNext,
        Commands::Import { path } => Command::Import { path: path.clone() },
        Commands::NoLyrics => Command::NoLyrics,
        Commands::ClearLyrics => Command::ClearLyricsOverride,
        Commands::Status => Command::Status,
        Commands::Players => Command::Players,
        Commands::SelectPlayer { id, auto } => Command::SelectPlayer {
            id: if *auto { String::new() } else { id.clone() },
        },
        Commands::Diagnostics => Command::Diagnostics,
        Commands::Cache { action } => match action {
            CacheAction::Clear => Command::ClearCache,
            CacheAction::Stats => Command::Status,
        },
        Commands::Config => Command::Status,
        Commands::Autostart { value } => match value.as_deref().unwrap_or("status") {
            "on" | "enable" | "true" => Command::SetAutostart { enabled: true },
            "off" | "disable" | "false" => Command::SetAutostart { enabled: false },
            "status" => Command::Status,
            other => bail!("valeur attendue pour autostart : on, off ou status (reçu {other:?})"),
        },
        Commands::Restart => Command::Restart,
        Commands::Quit => Command::Quit,
    };
    let reply = ipc::send(cmd)?;
    if json {
        let value = serde_json::json!({ "ok": reply.ok, "data": reply.data, "state": reply.state });
        println!("{}", serde_json::to_string_pretty(&value)?);
        return Ok(());
    }
    match command {
        Commands::Status => {
            if let Some(state) = reply.state {
                print_state_text(&state);
            }
        }
        Commands::Config => {
            let paths = overlayrics_core::paths::Paths::discover();
            println!("{}", paths.config_file.display());
        }
        Commands::Cache {
            action: CacheAction::Stats,
        } => {
            if let Some(state) = &reply.state {
                println!(
                    "Cache : {} fichiers de paroles, {} pochettes, {:.1} Mio",
                    state.cache.lyrics_files,
                    state.cache.covers,
                    state.cache.bytes as f64 / (1024.0 * 1024.0)
                );
            }
        }
        Commands::Autostart { value } => {
            let mode = value.as_deref().unwrap_or("status");
            if mode == "status" {
                if let Some(state) = &reply.state {
                    println!(
                        "Lancement au démarrage : {}",
                        if state.autostart_installed {
                            "activé"
                        } else {
                            "désactivé"
                        }
                    );
                }
            } else {
                println!(
                    "Lancement au démarrage {}",
                    if mode.starts_with("on") || mode.starts_with("enable") || mode == "true" {
                        "activé"
                    } else {
                        "désactivé"
                    }
                );
            }
        }
        Commands::Players => {
            let players = reply.data.clone().unwrap_or(serde_json::json!([]));
            if let Some(list) = players.as_array() {
                if list.is_empty() {
                    println!("Aucun lecteur média détecté pour le moment.");
                }
                for p in list {
                    let id = p.get("id").and_then(|v| v.as_str()).unwrap_or("");
                    let name = p.get("name").and_then(|v| v.as_str()).unwrap_or("");
                    let bus = p.get("bus").and_then(|v| v.as_str()).unwrap_or("");
                    let status = p.get("status").and_then(|v| v.as_str()).unwrap_or("");
                    let selected = p.get("selected").and_then(|v| v.as_bool()).unwrap_or(false);
                    let preferred = p
                        .get("is_preferred")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false);
                    println!(
                        "{}{}{}  {} [{}]  {}  {id}",
                        if selected { "* " } else { "  " },
                        name,
                        if preferred { " (préféré)" } else { "" },
                        status,
                        bus,
                        if selected { "← sélectionné" } else { "" }
                    );
                }
            }
        }
        Commands::Diagnostics => {
            let data = reply.data.clone().unwrap_or(serde_json::json!({}));
            println!("{}", serde_json::to_string_pretty(&data)?);
        }
        Commands::Lyrics { .. }
        | Commands::Search { .. }
        | Commands::Next
        | Commands::Import { .. }
        | Commands::NoLyrics
        | Commands::ClearLyrics => {
            if let Some(data) = &reply.data {
                if let Some(title) = data.get("title").and_then(|v| v.as_str()) {
                    let artist = data.get("artist").and_then(|v| v.as_str()).unwrap_or("");
                    println!("Candidat appliqué : {title} — {artist}");
                    return Ok(());
                }
            }
            println!("OK");
        }
        Commands::Preset { .. } => {
            let data = reply.data.clone().unwrap_or(serde_json::json!({}));
            let label = data.get("label").and_then(|v| v.as_str()).unwrap_or("");
            let id = data.get("preset").and_then(|v| v.as_str()).unwrap_or("");
            println!("Préréglage appliqué : {label} ({id})");
        }
        Commands::Style { .. } => {
            if let Some(style) = reply
                .data
                .as_ref()
                .and_then(|d| d.get("style"))
                .and_then(|v| v.as_str())
            {
                println!("Style : {style}");
            } else {
                println!("OK");
            }
        }
        Commands::Offset { .. } | Commands::SetOffset { .. } => {
            if let Some(v) = reply
                .data
                .as_ref()
                .and_then(|d| d.get("offset_ms"))
                .and_then(|v| v.as_i64())
            {
                println!("Décalage global : {v:+} ms");
            } else {
                println!("OK");
            }
        }
        Commands::TrackOffset { .. }
        | Commands::SetTrackOffset { .. }
        | Commands::ResetTrackOffset => {
            if let Some(v) = reply
                .data
                .as_ref()
                .and_then(|d| d.get("track_offset_ms"))
                .and_then(|v| v.as_i64())
            {
                println!("Décalage du morceau : {v:+} ms");
            } else {
                println!("OK");
            }
        }
        Commands::ResetLearnedOffset { all } => {
            if *all {
                println!("Décalages appris oubliés (toutes sorties)");
            } else {
                println!("Décalage appris oublié pour la sortie audio");
            }
        }
        Commands::Cache {
            action: CacheAction::Clear,
        } => {
            if let Some(v) = reply
                .data
                .as_ref()
                .and_then(|d| d.get("removed"))
                .and_then(|v| v.as_u64())
            {
                println!("Cache vidé : {v} fichiers supprimés");
            } else {
                println!("Cache vidé");
            }
        }
        Commands::Restart => {
            println!("Redémarrage du démon…");
        }
        Commands::Toggle
        | Commands::Show
        | Commands::Hide
        | Commands::Edit
        | Commands::SelectPlayer { .. }
        | Commands::Quit => {
            println!("OK");
        }
        _ => println!("OK"),
    }
    Ok(())
}

fn watch(json: bool) -> Result<()> {
    let path = socket_path();
    let stream = UnixStream::connect(&path).with_context(|| {
        format!("impossible de joindre le démon Overlayrics (socket {}). Démarrez-le avec `overlayrics run`.", path.display())
    })?;
    let mut writer = stream.try_clone()?;
    let request = Request {
        id: Some(1),
        command: Command::Subscribe,
    };
    let mut text = serde_json::to_string(&request)?;
    text.push('\n');
    writer.write_all(text.as_bytes())?;
    writer.flush()?;
    let reader = BufReader::new(stream);
    for line in reader.lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let reply: Reply = match serde_json::from_str(&line) {
            Ok(r) => r,
            Err(_) => continue,
        };
        if let Some(state) = reply.state {
            if json {
                println!("{}", serde_json::to_string(&state)?);
            } else {
                println!("{}", summary_line(&state));
            }
            let _ = std::io::stdout().flush();
        }
    }
    Ok(())
}

fn run_daemon(debug: bool) -> Result<()> {
    let paths = Paths::discover();
    let _ = paths.ensure_dirs();
    if ipc::is_running() {
        // A daemon is already running: `run` acts as "show the overlay".
        match ipc::send(Command::Show) {
            Ok(_) => {
                println!("Overlayrics est déjà lancé ; overlay affiché.");
                return Ok(());
            }
            Err(_) => {
                // Stale socket, continue and rebind it.
            }
        }
    }
    let subscribers: Subscribers = Arc::new(Mutex::new(Vec::new()));
    let (tx, rx) = calloop::channel::channel::<AppEvent>();
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .thread_name("overlayrics-async")
        .build()
        .context("création du runtime tokio impossible")?;
    let handle = runtime.handle().clone();
    let (shortcuts_tx, mut shortcuts_rx) =
        tokio::sync::mpsc::unbounded_channel::<ShortcutsConfig>();
    let daemon = Daemon::new(
        tx.clone(),
        handle.clone(),
        subscribers.clone(),
        shortcuts_tx,
    );
    let initial_shortcuts = daemon.cfg.shortcuts.clone();
    let socket = daemon.paths.socket_file.clone();
    let mut state = OverlayState::new(daemon, tx.clone());
    let mut event_loop: EventLoop<'static, OverlayState> =
        EventLoop::try_new().context("création de la boucle d'événements impossible")?;
    state.set_loop_handle(event_loop.handle());

    // Wayland, when a session is available; otherwise the daemon stays usable
    // through IPC and reports the problem in `status` / `diagnostics`.
    if let Err(e) = state.install_wayland(&mut event_loop) {
        let msg = format!("initialisation Wayland impossible : {e:#}");
        tracing::error!("{msg}");
        state.daemon.overlay_error = Some(msg);
    }

    // Async services.
    {
        let events = tx.clone();
        let subs = subscribers.clone();
        let path = socket.clone();
        handle.spawn(async move {
            ipc::serve(path, events, subs).await;
        });
    }
    {
        let t = tx.clone();
        handle.spawn(async move {
            media::run(t).await;
        });
    }
    {
        let t = tx.clone();
        handle.spawn(async move {
            tray::run(t).await;
        });
    }
    {
        let t = tx.clone();
        handle.spawn(async move {
            shortcuts::run(t, initial_shortcuts, &mut shortcuts_rx).await;
        });
    }
    // Automatic update check: immediately at startup, then every 6 hours.
    {
        let t = tx.clone();
        handle.spawn(async move {
            let mut interval = tokio::time::interval(update::AUTO_CHECK_INTERVAL);
            interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            loop {
                interval.tick().await;
                if t.send(AppEvent::AutoUpdateCheck).is_err() {
                    break;
                }
            }
        });
    }
    // Keep the runtime alive until the process exits.
    let runtime_guard = runtime;

    // Calloop sources: IPC/tray/shortcut/media events and the animation timer.
    {
        let loop_handle = event_loop.handle();
        loop_handle
            .insert_source(rx, |event, _meta, state: &mut OverlayState| {
                if let calloop::channel::Event::Msg(ev) = event {
                    state.handle_app_event(ev);
                }
            })
            .map_err(|e| anyhow!("insertion du canal d'événements impossible : {e}"))?;
    }

    state.initial_sync();
    tracing::info!("démon Overlayrics prêt (socket {})", socket.display());
    while !state.exit {
        if let Err(e) = event_loop.dispatch(Duration::from_millis(200), &mut state) {
            tracing::error!("boucle d'événements : {e}");
            std::thread::sleep(Duration::from_millis(50));
        }
    }
    // Let the IPC task flush the final replies (e.g. `overlayrics quit`)
    // before the runtime is dropped.
    std::thread::sleep(Duration::from_millis(120));
    let _ = std::fs::remove_file(&socket);
    let restart = state.daemon.restart_requested;
    tracing::info!(restart, "arrêt du démon");
    drop(runtime_guard);
    if restart {
        if std::env::var_os("INVOCATION_ID").is_some() {
            // Running as a systemd user service: exiting non-zero lets
            // `Restart=on-failure` start the (possibly updated) executable in
            // the service cgroup instead of spawning an orphan process.
            tracing::info!("redémarrage délégué à systemd (Restart=on-failure)");
            bail!("redémarrage du service demandé");
        }
        // Start a fresh daemon from the (possibly updated) executable. The
        // path was captured at startup: `current_exe()` would end with
        // " (deleted)" after the updater replaced the file on disk.
        let exe = state.daemon.exe_path.clone();
        if exe.as_os_str().is_empty() {
            bail!("exécutable courant introuvable");
        }
        let mut cmd = std::process::Command::new(exe);
        if debug {
            cmd.arg("--debug");
        }
        cmd.arg("run");
        cmd.spawn().context("redémarrage du démon impossible")?;
        tracing::info!("nouveau démon lancé");
    }
    Ok(())
}

fn run_settings(tab: Option<String>) -> Result<()> {
    let tab = settings::Tab::from_str(tab.as_deref());
    settings::run(tab)
}

fn main() {
    let cli = Cli::parse();
    init_tracing(cli.debug);
    let code = match run(cli) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("Erreur : {e:#}");
            1
        }
    };
    std::process::exit(code);
}

fn run(cli: Cli) -> Result<()> {
    match cli.command.as_ref() {
        None => {
            // No subcommand: explain and stop.
            println!(
                "Overlayrics — paroles synchronisées en surimpression (KDE Plasma 6 / Wayland)."
            );
            println!("Commandes utiles :");
            println!("  overlayrics run            lance le démon (overlay, tray, raccourcis)");
            println!("  overlayrics settings       ouvre les réglages");
            println!("  overlayrics toggle         affiche ou masque l'overlay");
            println!("  overlayrics status         état courant");
            println!("  overlayrics --help         liste complète des commandes");
            Ok(())
        }
        Some(Commands::Run) => run_daemon(cli.debug),
        Some(Commands::Settings { tab }) => run_settings(tab.clone()),
        Some(Commands::Watch) => watch(cli.json),
        Some(Commands::ShowConfig) => {
            let paths = Paths::discover();
            let cfg = Config::load_or_default(&paths.config_file);
            print!("{}", toml::to_string_pretty(&cfg)?);
            Ok(())
        }
        Some(Commands::Render {
            lyrics,
            time,
            out,
            preroll,
            sequence,
            style,
            width,
            height,
            scale,
            font_size,
            line_height,
            font_family,
            no_background,
            no_outline,
            outline_width,
            no_credit,
            no_track_info,
            no_cover,
            reduced_motion,
        }) => render_cli::run(&render_cli::RenderArgs {
            lyrics: lyrics.clone(),
            time: *time,
            out: out.clone(),
            style: style.clone(),
            width: *width,
            height: *height,
            scale: *scale,
            font_size: *font_size,
            line_height: *line_height,
            font_family: font_family.clone(),
            background: !*no_background,
            outline: !*no_outline,
            outline_width: *outline_width,
            show_credit: !*no_credit,
            show_track_info: !*no_track_info,
            show_cover: !*no_cover,
            show_instrumental: true,
            reduced_motion: *reduced_motion,
            preroll_ms: *preroll,
            sequence: sequence.clone(),
        }),
        Some(cmd) => run_client(cmd, cli.json),
    }
}
