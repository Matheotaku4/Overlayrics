//! Daemon state: media selection, sync clock, lyrics fetching/caching, cover,
//! offsets, manual choices, configuration and IPC commands.

use std::sync::Arc;

use anyhow::Result;
use image::RgbaImage;
use overlayrics_core::cache::{ChoiceStore, LyricsCache, OffsetStore, OutputLearning, TrackChoice};
use overlayrics_core::clean::clean_title;
use overlayrics_core::clock::{Monotonic, SyncClock, TimeSource};
use overlayrics_core::config::{Config, ShortcutsConfig};
use overlayrics_core::model::{LyricsDoc, TrackInfo};
use overlayrics_core::palette::Palette;
use overlayrics_core::parse;
use overlayrics_core::paths::Paths;
use overlayrics_core::presets::Preset;
use overlayrics_core::protocol::{
    Command, LyricsView, PlayerInfo, PreviewView, Reply, ShortcutStatus, StateSnapshot, TrackView,
    UpdateStatus,
};
use overlayrics_core::providers::{self, AutoOptions, FetchedLyrics, LyricsCandidate, ProviderCtx};
use serde_json::json;
use tokio::sync::{mpsc, oneshot};

use crate::ipc::Subscribers;
use crate::media::{MediaPlayer, MediaSnapshot};
use crate::output::{OutputLatency, PipeWireGraph};
use crate::update::{self, ReleaseInfo, UpdateEvent};

/// Events processed by the daemon/overlay event loop.
pub enum AppEvent {
    Ipc {
        request: overlayrics_core::protocol::Request,
        responder: oneshot::Sender<Reply>,
    },
    Media(MediaSnapshot),
    /// Updated PipeWire audio graph (sent when it changes).
    PipeWire(Option<PipeWireGraph>),
    FetchDone {
        generation: u64,
        key: String,
        /// Boxed to keep the enum small (other variants are channel events).
        result: Box<std::result::Result<FetchedLyrics, String>>,
        candidates: Vec<LyricsCandidate>,
    },
    CoverDone {
        key: String,
        image: Option<Arc<RgbaImage>>,
    },
    SearchDone {
        generation: u64,
        candidates: Vec<LyricsCandidate>,
    },
    PreviewDone {
        key: String,
        result: std::result::Result<String, String>,
    },
    ShortcutsUpdated(Vec<ShortcutStatus>),
    Command(Command),
    EditExit,
    EditConfig(Box<Config>),
    /// Periodic tick: run the automatic update check when enabled.
    AutoUpdateCheck,
    /// Result of an asynchronous update task (check or install).
    Update(UpdateEvent),
}

pub struct Daemon {
    pub paths: Paths,
    pub cfg: Config,
    pub clock: SyncClock,
    /// Latency of the current audio output (BlueZ delay + PipeWire sink).
    pub output: OutputLatency,
    /// Automatic output offset currently applied to the lyric time (ms).
    pub auto_applied_ms: i32,
    /// Learned residual offset applied on top of `auto_applied_ms` (ms).
    pub learned_applied_ms: i32,
    /// Per-output learning of manual corrections (`output-offsets.json`).
    pub learning: OutputLearning,
    /// Latest computed automatic offset target and its source identifier.
    auto_target_ms: i32,
    auto_source: String,
    pub players: Vec<MediaPlayer>,
    pub selected_player: Option<String>,
    pub track: Option<TrackInfo>,
    pub track_key: String,
    pub playing: bool,
    pub lyrics: Option<LyricsDoc>,
    pub lyrics_error: Option<String>,
    pub fetching: bool,
    pub no_lyrics: bool,
    pub candidates: Vec<LyricsCandidate>,
    pub candidates_cycle: usize,
    pub searching: bool,
    pub preview: Option<PreviewView>,
    pub search_generation: u64,
    pub fetch_generation: u64,
    pub manual_choice: Option<String>,
    /// Fixed Better Lyrics white palette (no automatic cover colours).
    pub palette: Palette,
    pub cover_image: Option<Arc<RgbaImage>>,
    pub cover_generation: u64,
    pub visible_user: bool,
    /// Effective visibility applied to the overlay (computed by the overlay loop).
    pub visible: bool,
    pub edit_mode: bool,
    pub quit_requested: bool,
    pub overlay_error: Option<String>,
    pub gpu: Option<String>,
    pub shortcuts: Vec<ShortcutStatus>,
    pub autostart_installed: bool,
    pub subscribers: Subscribers,
    pub cache: LyricsCache,
    pub choices: ChoiceStore,
    pub offsets: OffsetStore,
    pub provider: Arc<ProviderCtx>,
    pub tx: calloop::channel::Sender<AppEvent>,
    pub tokio: tokio::runtime::Handle,
    pub shortcuts_tx: mpsc::UnboundedSender<ShortcutsConfig>,
    pub update: UpdateStatus,
    pub latest_release: Option<ReleaseInfo>,
    /// Set by `Command::Restart`: after shutdown, a new daemon is started.
    pub restart_requested: bool,
    /// Absolute path of the running executable, captured at startup. It stays
    /// valid after the updater replaces the file on disk (unlike
    /// `current_exe()`, which then ends with `" (deleted)"`).
    pub exe_path: std::path::PathBuf,
    /// True once any update check was started (success or failure), so a
    /// failed automatic check is not retried on every settings change.
    update_attempted: bool,
}

pub fn now_ns() -> u64 {
    Monotonic.now_ns()
}

impl Daemon {
    pub fn new(
        tx: calloop::channel::Sender<AppEvent>,
        tokio: tokio::runtime::Handle,
        subscribers: Subscribers,
        shortcuts_tx: mpsc::UnboundedSender<ShortcutsConfig>,
    ) -> Self {
        let paths = Paths::discover();
        if let Err(e) = paths.ensure_dirs() {
            tracing::warn!("création des dossiers XDG impossible : {e}");
        }
        let mut cfg = Config::load_or_default(&paths.config_file);
        cfg.sanitize();
        if !paths.config_file.exists() {
            if let Err(e) = cfg.save(&paths.config_file) {
                tracing::warn!("écriture de la configuration par défaut impossible : {e}");
            }
        }
        let cache = LyricsCache::new(&paths);
        let choices = ChoiceStore::load(&paths.choices_file);
        let offsets = OffsetStore::load(&paths.offsets_file);
        let learning = OutputLearning::load(&paths.output_offsets_file);
        let provider = Arc::new(ProviderCtx::new(cfg.sources.betterlyrics_api_key.clone()));
        let palette = Palette::better_lyrics();
        let autostart_installed = paths.autostart_file().exists();
        Self {
            paths,
            cfg,
            clock: SyncClock::new(),
            output: OutputLatency::default(),
            auto_applied_ms: 0,
            learned_applied_ms: 0,
            learning,
            auto_target_ms: 0,
            auto_source: String::new(),
            players: Vec::new(),
            selected_player: None,
            track: None,
            track_key: String::new(),
            playing: false,
            lyrics: None,
            lyrics_error: None,
            fetching: false,
            no_lyrics: false,
            candidates: Vec::new(),
            candidates_cycle: 0,
            searching: false,
            preview: None,
            search_generation: 0,
            fetch_generation: 0,
            manual_choice: None,
            palette,
            cover_image: None,
            cover_generation: 0,
            visible_user: true,
            visible: true,
            edit_mode: false,
            quit_requested: false,
            overlay_error: None,
            gpu: None,
            shortcuts: Vec::new(),
            autostart_installed,
            subscribers,
            cache,
            choices,
            offsets,
            provider,
            tx,
            tokio,
            shortcuts_tx,
            update: update::initial_status(),
            latest_release: None,
            restart_requested: false,
            exe_path: update::exe_path(),
            update_attempted: false,
        }
    }

    // ------------------------------------------------------------------
    // Auto-update
    // ------------------------------------------------------------------

    /// Automatic check: only when enabled in the settings and not already busy.
    pub fn maybe_auto_check(&mut self) {
        if !self.cfg.update.auto || self.update.busy {
            return;
        }
        self.spawn_update_check(false);
    }

    fn spawn_update_check(&mut self, manual: bool) {
        if self.update.busy {
            if manual {
                self.update.message = Some("Vérification déjà en cours…".into());
            }
            return;
        }
        self.update.busy = true;
        self.update_attempted = true;
        self.update.message = Some("Recherche d'une nouvelle version…".into());
        let tx = self.tx.clone();
        self.tokio.spawn(async move {
            let res = update::fetch_latest().await;
            let _ = tx.send(AppEvent::Update(UpdateEvent::CheckFinished(res)));
        });
    }

    fn spawn_update_install(&mut self) {
        if self.update.busy {
            self.update.message = Some("Une opération de mise à jour est déjà en cours…".into());
            return;
        }
        if self.update.restart_required {
            self.update.message =
                Some("Mise à jour déjà installée ; redémarrez Overlayrics.".into());
            return;
        }
        let Some(info) = self.latest_release.clone() else {
            self.update.message =
                Some("Aucune mise à jour connue : lancez d'abord une vérification.".into());
            return;
        };
        if !self.update.available {
            self.update.message = Some(format!(
                "Overlayrics est déjà à jour (version {}).",
                update::CURRENT_VERSION
            ));
            return;
        }
        self.update.busy = true;
        self.update.message = Some(format!("Téléchargement de la version {}…", info.version));
        let tx = self.tx.clone();
        let exe = self.exe_path.clone();
        self.tokio.spawn(async move {
            let res = update::install(&info, &exe).await;
            let _ = tx.send(AppEvent::Update(UpdateEvent::InstallFinished(res)));
        });
    }

    /// Apply the result of an asynchronous check or installation.
    pub fn on_update_event(&mut self, event: UpdateEvent) {
        match event {
            UpdateEvent::CheckFinished(Ok(info)) => {
                let newer = update::is_newer(&info.version, update::CURRENT_VERSION);
                self.update.busy = false;
                self.update.latest_version = Some(info.version.clone());
                self.update.release_url = Some(info.html_url.clone());
                self.update.notes = if info.notes.is_empty() {
                    None
                } else {
                    Some(info.notes.chars().take(800).collect())
                };
                self.update.last_check_unix = Some(update::now_unix());
                self.update.available = newer && !self.update.restart_required;
                self.update.message = Some(if self.update.restart_required {
                    "Mise à jour installée ; redémarrez Overlayrics pour l'utiliser.".into()
                } else if newer {
                    format!(
                        "Mise à jour {} disponible (version actuelle {}).",
                        info.version,
                        update::CURRENT_VERSION
                    )
                } else {
                    format!(
                        "Overlayrics est à jour (version {}).",
                        update::CURRENT_VERSION
                    )
                });
                self.latest_release = Some(info);
            }
            UpdateEvent::CheckFinished(Err(e)) => {
                self.update.busy = false;
                self.update.message = Some(format!("Vérification impossible : {e}"));
            }
            UpdateEvent::InstallFinished(Ok(msg)) => {
                self.update.busy = false;
                self.update.available = false;
                self.update.restart_required = true;
                self.update.message = Some(msg);
            }
            UpdateEvent::InstallFinished(Err(e)) => {
                self.update.busy = false;
                self.update.message = Some(format!("Installation impossible : {e}"));
            }
        }
    }

    pub fn lyric_time_ms(&self) -> u64 {
        let now = now_ns();
        // The learned offset is written into `cfg.overlay.offset_ms` at latch
        // time, so it is never added a second time here.
        let track = self
            .offsets
            .get(&self.track_key)
            .saturating_add(self.auto_applied_ms);
        self.clock
            .lyric_time_ms(now, self.cfg.overlay.offset_ms, track)
    }

    /// Audio output key used for learning: the active output when a track is
    /// latched, otherwise the output that would be used now (so the learned
    /// value can still be shown and forgotten while stopped).
    fn learned_output_key(&self) -> String {
        if !self.auto_source.is_empty() {
            return self.auto_source.clone();
        }
        self.output.effective(self.bluez_player_selected()).1
    }

    /// Visibility after applying the hide-on-pause / hide-without-lyrics rules.
    pub fn effective_visible(&self) -> bool {
        if !self.visible_user {
            return false;
        }
        let has_track = self.track.is_some();
        if self.cfg.general.hide_on_pause && has_track && !self.playing {
            return false;
        }
        if self.cfg.general.hide_without_lyrics
            && has_track
            && self.lyrics.is_none()
            && (self.no_lyrics || self.lyrics_error.is_some())
        {
            return false;
        }
        true
    }

    pub fn player_infos(&self) -> Vec<PlayerInfo> {
        let pref = self.cfg.general.preferred_player.trim();
        let selected = self.selected_player.as_deref();
        self.players
            .iter()
            .map(|p| PlayerInfo {
                id: p.id.clone(),
                name: p.name.clone(),
                bus: p.bus.clone(),
                status: p.status.clone(),
                is_playing: p.is_playing(),
                selected: selected == Some(p.id.as_str()),
                is_preferred: !pref.is_empty() && pref == p.id,
            })
            .collect()
    }

    pub fn snapshot(&self) -> StateSnapshot {
        let now = now_ns();
        let raw_pos = self.clock.raw_ms(now);
        let learned_key = self.learned_output_key();
        StateSnapshot {
            track: self.track.as_ref().map(|t| TrackView {
                title: t.title.clone(),
                artist: t.artist.clone(),
                album: t.album.clone(),
                duration_ms: t.duration_ms,
                art_url: t.art_url.clone(),
                player: t.player.clone(),
            }),
            playing: self.playing,
            position_ms: raw_pos,
            duration_ms: self
                .clock
                .duration_ms()
                .or_else(|| self.track.as_ref().and_then(|t| t.duration_ms)),
            lyrics: self.lyrics.as_ref().map(|d| LyricsView {
                source: d.source.clone(),
                source_label: d.source_label.clone(),
                format: d.format.label().to_string(),
                sync: d.sync,
                line_count: d.lines.len(),
                credit: d.credit.clone(),
                instrumental_only: d.instrumental_only,
            }),
            lyrics_error: self.lyrics_error.clone(),
            fetching: self.fetching,
            config: self.cfg.clone(),
            per_track_offset_ms: self.offsets.get(&self.track_key),
            auto_offset_ms: self.auto_applied_ms,
            learned_offset_ms: self.learned_applied_ms,
            learned_tracks: self.learning.tracks_for(&learned_key),
            visible: self.visible,
            edit_mode: self.edit_mode,
            overlay_error: self.overlay_error.clone(),
            palette: self.palette,
            candidates: self.candidates.clone(),
            searching: self.searching,
            preview: self.preview.clone(),
            players: self.player_infos(),
            shortcuts: self.shortcuts.clone(),
            cache: self.cache.stats(),
            autostart_installed: self.autostart_installed,
            gpu: self.gpu.clone(),
            manual_choice: self.manual_choice.clone(),
            update: self.update.clone(),
        }
    }

    pub fn broadcast(&self) {
        crate::ipc::broadcast(&self.subscribers, &self.snapshot());
    }

    fn save_cfg(&mut self) {
        if let Err(e) = self.cfg.save(&self.paths.config_file) {
            tracing::warn!("écriture de la configuration impossible : {e}");
        }
    }

    fn save_choices(&self) {
        if let Err(e) = self.choices.save(&self.paths.choices_file) {
            tracing::warn!("écriture des choix manuels impossible : {e}");
        }
    }

    fn save_offsets(&self) {
        if let Err(e) = self.offsets.save(&self.paths.offsets_file) {
            tracing::warn!("écriture des décalages par morceau impossible : {e}");
        }
    }

    // ------------------------------------------------------------------
    // Media selection
    // ------------------------------------------------------------------

    /// Integrate a fresh media snapshot. Returns true when the visible state
    /// (track, status, selected player, player list) changed.
    pub fn handle_media(&mut self, snap: MediaSnapshot) -> bool {
        let old_sig = self.media_signature();
        let MediaSnapshot {
            players,
            bluez_transport,
        } = snap;
        self.output.bluez = bluez_transport;
        let pref = self.cfg.general.preferred_player.trim().to_string();

        // 1. Preferred player when present.
        let mut selected_id: Option<String> = None;
        if !pref.is_empty() {
            if let Some(p) = players.iter().find(|p| p.id == pref) {
                selected_id = Some(p.id.clone());
            }
        }
        let current = self
            .selected_player
            .clone()
            .filter(|id| players.iter().any(|p| &p.id == id));
        // 2. Keep the current player while it is playing.
        if selected_id.is_none() {
            if let Some(cur) = current
                .as_ref()
                .and_then(|id| players.iter().find(|p| &p.id == id))
            {
                if cur.is_playing() {
                    selected_id = Some(cur.id.clone());
                }
            }
        }
        // 3. Otherwise prefer a playing player (MPRIS first).
        if selected_id.is_none() {
            let playing: Vec<&MediaPlayer> = players
                .iter()
                .filter(|p| p.is_playing() && !p.track.is_empty())
                .collect();
            if let Some(p) = playing
                .iter()
                .find(|p| p.bus == "mpris")
                .or_else(|| playing.first())
            {
                selected_id = Some(p.id.clone());
            }
        }
        // 4. Nothing playing: keep the current player if listed, else first MPRIS player.
        if selected_id.is_none() {
            selected_id = current.clone().or_else(|| {
                players
                    .iter()
                    .find(|p| p.bus == "mpris")
                    .map(|p| p.id.clone())
            });
        }

        let selected: Option<MediaPlayer> = selected_id
            .as_ref()
            .and_then(|id| players.iter().find(|p| &p.id == id))
            .cloned();
        let now = now_ns();
        let old_selected = self.selected_player.clone();
        let old_key = self.track_key.clone();

        let Some(player) = selected else {
            // No player at all: clear everything.
            self.players = players;
            self.selected_player = None;
            self.output.resolve_routed(None);
            if self.track.is_some() {
                self.clear_track();
            }
            return old_sig != self.media_signature();
        };

        let new_key = if player.track.is_empty() {
            String::new()
        } else {
            player.track.key()
        };
        let new_track = new_key != old_key || old_selected.as_deref() != Some(player.id.as_str());
        self.players = players;
        self.selected_player = Some(player.id.clone());
        self.output.resolve_routed(Some(player.id.as_str()));
        let old_playing = self.playing;
        self.playing = player.is_playing();

        if new_track {
            if new_key.is_empty() {
                self.clear_track();
                self.selected_player = Some(player.id.clone());
                return true;
            }
            self.track_key = new_key;
            self.track = Some(player.track.clone());
            self.clock.reset_track(
                now,
                player.position_ms,
                player.track.duration_ms,
                player.is_playing(),
            );
            self.clock.set_rate(now, player.rate);
            self.relatch_auto_offset(true);
            self.start_track_flow();
            return true;
        }

        // Same track: resync the clock and status.
        self.clock.set_duration(player.track.duration_ms);
        self.clock.set_playing(now, player.is_playing());
        self.clock.set_rate(now, player.rate);
        self.clock.report_position(now, player.position_ms);
        if old_playing != self.playing {
            // Pause or resume: the output may have changed meanwhile. A
            // learned value is only written into the global offset when the
            // output actually changed, so a pause never undoes a manual nudge.
            self.relatch_auto_offset(false);
        } else {
            let source = self.refresh_auto_target();
            if source != self.auto_source {
                // Output device changed mid-track (e.g. speakers -> headset).
                self.relatch_auto_offset(true);
            }
        }
        if let Some(t) = self.track.as_mut() {
            // Metadata can be enriched by the player after the first report.
            t.duration_ms = player.track.duration_ms.or(t.duration_ms);
            if t.art_url.is_none() {
                if let Some(art) = player.track.art_url.clone() {
                    if self.cover_image.is_none() {
                        let key = self.track_key.clone();
                        let mut updated = t.clone();
                        updated.art_url = Some(art);
                        *t = updated;
                        self.spawn_cover(&key);
                    } else {
                        t.art_url = player.track.art_url.clone();
                    }
                }
            }
        }
        old_sig != self.media_signature() || old_selected != self.selected_player
    }

    fn media_signature(&self) -> Vec<(String, String, bool, String, String, String)> {
        let mut sig: Vec<(String, String, bool, String, String, String)> = self
            .players
            .iter()
            .map(|p| {
                (
                    p.id.clone(),
                    p.status.clone(),
                    p.is_playing(),
                    p.name.clone(),
                    p.track.key(),
                    p.track.title.clone(),
                )
            })
            .collect();
        sig.push((
            self.track_key.clone(),
            String::new(),
            self.playing,
            String::new(),
            String::new(),
            String::new(),
        ));
        sig.push((
            self.selected_player.clone().unwrap_or_default(),
            String::new(),
            false,
            String::new(),
            String::new(),
            String::new(),
        ));
        sig
    }

    fn bluez_player_selected(&self) -> bool {
        self.selected_player
            .as_deref()
            .map(|id| id.starts_with("bluez:"))
            .unwrap_or(false)
    }

    /// Recompute the automatic offset target; returns the winning source id.
    fn refresh_auto_target(&mut self) -> String {
        if !self.cfg.overlay.auto_offset {
            self.auto_target_ms = 0;
            return String::new();
        }
        let (ms, source) = self.output.effective(self.bluez_player_selected());
        self.auto_target_ms = ms as i32;
        source
    }

    /// Latch the automatic offset into the lyric time and, when `apply_learned`
    /// is true or the real output changed, write the learned manual offset of
    /// that output into the global offset. The learned value REPLACES the
    /// global offset (it is the manual offset tuned for this output), it is
    /// never added on top of it. Called at track start (applies the learned
    /// value), on pause/resume (only if the output changed), when the output
    /// device or the player's real sink changes and when the option is toggled.
    fn relatch_auto_offset(&mut self, apply_learned: bool) {
        let source = self.refresh_auto_target();
        let target = self.auto_target_ms;
        let source_changed = source != self.auto_source;
        let learned = if self.cfg.overlay.auto_offset && !source.is_empty() {
            self.learning.learned_value_for(&source)
        } else {
            None
        };
        if let Some(value) = learned {
            if apply_learned || source_changed {
                let value = value.clamp(-60_000, 60_000);
                if self.cfg.overlay.offset_ms != value {
                    tracing::info!(
                        previous_global_ms = self.cfg.overlay.offset_ms,
                        global_ms = value,
                        source = %source,
                        "décalage appris reporté dans le décalage global"
                    );
                    self.cfg.overlay.offset_ms = value;
                    self.save_cfg();
                }
            }
        }
        let learned_ms = learned.unwrap_or(0);
        if target != self.auto_applied_ms || learned_ms != self.learned_applied_ms || source_changed
        {
            tracing::info!(
                previous_ms = self.auto_applied_ms,
                applied_ms = target,
                previous_learned_ms = self.learned_applied_ms,
                learned_ms,
                source = %source,
                "décalage automatique de la sortie"
            );
            self.auto_applied_ms = target;
            self.learned_applied_ms = learned_ms;
            self.auto_source = source;
        }
    }

    /// Remember the manual global offset value chosen by the user on the
    /// current track for the current audio output. Per-track offsets are
    /// ignored (the correction is track-specific), as are changes without a
    /// track or without a known audio output. The learned value is applied at
    /// the next latch (track start, output/player change, option toggle),
    /// never in the middle of the correction.
    fn record_manual_correction(&mut self, previous_global_ms: i32) {
        let value = self.cfg.overlay.offset_ms;
        if value == previous_global_ms || self.track.is_none() || self.track_key.is_empty() {
            return;
        }
        if !self.cfg.overlay.auto_offset || self.offsets.get(&self.track_key) != 0 {
            return;
        }
        let output = self.learned_output_key();
        if output.is_empty() {
            return;
        }
        let before = self.learning.learned_value_for(&output);
        let after = self.learning.record(&output, &self.track_key, value);
        if let Err(e) = self.learning.save(&self.paths.output_offsets_file) {
            tracing::warn!("écriture des décalages appris impossible : {e}");
        }
        let active = self.learning.learned_value_for(&output);
        tracing::info!(
            output = %output,
            value_ms = value,
            learned_ms = after,
            active = active.is_some(),
            tracks = self.learning.tracks_for(&output),
            "correction manuelle enregistrée"
        );
        if active != before {
            tracing::info!(
                previous_ms = before,
                learned_ms = after,
                "décalage appris mis à jour"
            );
        }
    }

    /// A per-track offset was set: the track correction is track-specific, so
    /// its sample is removed from the learning for the current output.
    fn forget_current_track_sample(&mut self) {
        if self.track.is_none() || self.track_key.is_empty() {
            return;
        }
        let output = self.learned_output_key();
        if output.is_empty() {
            return;
        }
        let key = self.track_key.clone();
        if self.learning.remove_track(&output, &key) {
            if let Err(e) = self.learning.save(&self.paths.output_offsets_file) {
                tracing::warn!("écriture des décalages appris impossible : {e}");
            }
            tracing::info!(
                output = %output,
                track = %key,
                learned_ms = self.learning.learned_for(&output),
                "échantillon d'apprentissage retiré (décalage par morceau)"
            );
            self.relatch_auto_offset(false);
        }
    }

    /// New PipeWire audio graph (default sink, sinks and player streams).
    /// Returns true when the applied automatic or learned offset changed.
    pub fn handle_pipewire_output(&mut self, graph: Option<PipeWireGraph>) -> bool {
        if self.output.graph == graph {
            return false;
        }
        match &graph {
            Some(g) => {
                if let Some(p) = &g.default_output {
                    tracing::info!(
                        sink = %p.sink,
                        latency_ms = p.latency_ms,
                        bluetooth = p.bluetooth,
                        streams = g.streams.len(),
                        "latence de la sortie PipeWire"
                    );
                }
            }
            None => tracing::info!("latence PipeWire indisponible"),
        }
        self.output.pipewire = graph.as_ref().and_then(|g| g.default_output.clone());
        self.output.graph = graph;
        self.output.resolve_routed(self.selected_player.as_deref());
        if let Some(p) = &self.output.routed {
            tracing::info!(
                sink = %p.sink,
                label = %p.label,
                latency_ms = p.latency_ms,
                player = ?self.selected_player,
                "sortie réelle du lecteur"
            );
        }
        let before = (self.auto_applied_ms, self.learned_applied_ms);
        let source = self.refresh_auto_target();
        if self.track.is_some() && source != self.auto_source {
            self.relatch_auto_offset(true);
        }
        (self.auto_applied_ms, self.learned_applied_ms) != before
    }

    fn clear_track(&mut self) {
        self.track = None;
        self.track_key.clear();
        self.auto_applied_ms = 0;
        self.learned_applied_ms = 0;
        self.auto_target_ms = 0;
        self.auto_source.clear();
        self.lyrics = None;
        self.lyrics_error = None;
        self.fetching = false;
        self.no_lyrics = false;
        self.candidates.clear();
        self.candidates_cycle = 0;
        self.preview = None;
        self.manual_choice = None;
        self.fetch_generation += 1;
        self.cover_image = None;
        self.cover_generation += 1;
        self.clock.reset_track(now_ns(), 0, None, false);
    }

    // ------------------------------------------------------------------
    // Track flow: choices, cache, providers, cover
    // ------------------------------------------------------------------

    fn start_track_flow(&mut self) {
        self.lyrics = None;
        self.lyrics_error = None;
        self.fetching = false;
        self.no_lyrics = false;
        self.candidates.clear();
        self.candidates_cycle = 0;
        self.preview = None;
        self.manual_choice = None;
        self.cover_image = None;
        self.cover_generation += 1;
        self.fetch_generation += 1;

        let key = self.track_key.clone();
        let Some(track) = self.track.clone() else {
            return;
        };
        tracing::info!(title = %track.title, artist = %track.artist, player = %track.player, "nouveau morceau");
        self.spawn_cover(&key);

        match self.choices.get(&key).cloned() {
            Some(TrackChoice::NoLyrics) => {
                self.no_lyrics = true;
                self.manual_choice = Some("Pas de paroles".to_string());
            }
            Some(TrackChoice::File { path }) => {
                self.manual_choice = Some(format!("Fichier importé : {path}"));
                self.load_import(&key, &path, false);
            }
            Some(TrackChoice::Candidate { candidate }) => {
                self.manual_choice = Some(format!(
                    "{} · {} — {}",
                    candidate.source_label, candidate.title, candidate.artist
                ));
                self.spawn_candidate_fetch((*candidate).clone());
            }
            None => {
                if let Some(cached) = self.cache.load(&key) {
                    tracing::info!(source = %cached.doc.source_label, "paroles trouvées dans le cache");
                    self.lyrics = Some(cached.doc);
                } else {
                    self.spawn_auto_fetch(key, track);
                }
            }
        }
    }

    fn spawn_auto_fetch(&mut self, key: String, track: TrackInfo) {
        self.fetching = true;
        self.fetch_generation += 1;
        let generation = self.fetch_generation;
        let provider = self.provider.clone();
        let sources = self.cfg.sources.clone();
        let opts = AutoOptions {
            instrumental_gap_ms: self.cfg.general.instrumental_gap_ms,
        };
        let tx = self.tx.clone();
        tracing::info!(title = %track.title, "recherche automatique des paroles");
        self.tokio.spawn(async move {
            let outcome = providers::auto_fetch(&provider, &sources, &track, &opts).await;
            let result = Box::new(match outcome.best {
                Some(best) => Ok(best),
                None => Err(summarize_errors(&outcome.errors)),
            });
            let _ = tx.send(AppEvent::FetchDone {
                generation,
                key,
                result,
                candidates: outcome.candidates,
            });
        });
    }

    fn spawn_candidate_fetch(&mut self, candidate: LyricsCandidate) {
        self.fetching = true;
        self.fetch_generation += 1;
        let generation = self.fetch_generation;
        let key = self.track_key.clone();
        let cand_key = candidate.key();
        // Keep the existing candidate list (from a manual search) so that
        // `LyricsNext` can cycle through the alternatives. When the chosen
        // candidate comes from the remembered per-track choice, seed the list
        // with it so the list is never empty.
        if self.candidates.is_empty() {
            self.candidates.push(candidate.clone());
            self.candidates_cycle = 0;
        }
        let provider = self.provider.clone();
        let tx = self.tx.clone();
        tracing::info!(candidate = %cand_key, "téléchargement du candidat choisi");
        self.tokio.spawn(async move {
            let result = Box::new(
                providers::fetch_candidate(&provider, &candidate)
                    .await
                    .map_err(|e| e.to_string()),
            );
            let _ = tx.send(AppEvent::FetchDone {
                generation,
                key,
                result,
                // Empty: keep the daemon's current candidate list untouched.
                candidates: Vec::new(),
            });
        });
    }

    fn spawn_cover(&mut self, key: &str) {
        // 1. Cached cover.
        if let Some(bytes) = self.cache.load_cover(key) {
            if let Ok(img) = image::load_from_memory(&bytes) {
                let rgba = img.to_rgba8();
                self.apply_cover(key, rgba);
                // Refresh from the player artwork URL / online sources in the background
                // only when the cache is absent; cached covers are kept.
                return;
            }
        }
        let Some(track) = self.track.clone() else {
            return;
        };
        let provider = self.provider.clone();
        let cache = self.cache.clone();
        let tx = self.tx.clone();
        let key = key.to_string();
        let art_url = track.art_url.clone();
        tracing::info!(title = %track.title, "recherche de la pochette");
        self.tokio.spawn(async move {
            let res = providers::cover::fetch_cover(&provider, &track, art_url.as_deref()).await;
            match res {
                Some(cover) => {
                    let _ = cache.save_cover(&key, &cover.bytes);
                    match image::load_from_memory(&cover.bytes) {
                        Ok(img) => {
                            let rgba = img.to_rgba8();
                            tracing::info!(source = %cover.source, "pochette récupérée");
                            let _ = tx.send(AppEvent::CoverDone {
                                key,
                                image: Some(Arc::new(rgba)),
                            });
                        }
                        Err(e) => {
                            tracing::warn!("pochette illisible : {e}");
                            let _ = tx.send(AppEvent::CoverDone { key, image: None });
                        }
                    }
                }
                None => {
                    let _ = tx.send(AppEvent::CoverDone { key, image: None });
                }
            }
        });
    }

    fn apply_cover(&mut self, key: &str, image: RgbaImage) {
        if key != self.track_key {
            return;
        }
        self.cover_image = Some(Arc::new(image));
        self.cover_generation += 1;
    }

    pub fn handle_fetch_done(
        &mut self,
        generation: u64,
        key: String,
        result: Box<std::result::Result<FetchedLyrics, String>>,
        candidates: Vec<LyricsCandidate>,
    ) {
        if key != self.track_key || generation != self.fetch_generation {
            return;
        }
        self.fetching = false;
        if !candidates.is_empty() {
            self.candidates = candidates;
            self.candidates_cycle = 0;
        }
        match *result {
            Ok(fetched) => {
                if let Err(e) = self.cache.save(&key, &fetched.doc, fetched.etag.as_deref()) {
                    tracing::warn!("écriture du cache de paroles impossible : {e}");
                }
                tracing::info!(source = %fetched.doc.source_label, sync = ?fetched.doc.sync, lines = fetched.doc.lines.len(), "paroles chargées");
                self.lyrics = Some(fetched.doc);
                self.lyrics_error = None;
                self.no_lyrics = false;
            }
            Err(msg) => {
                tracing::info!("aucune parole automatique : {msg}");
                self.lyrics = None;
                self.lyrics_error = Some(msg);
            }
        }
    }

    /// Load a local `.lrc`/`.ttml` file. Returns `true` on success.
    fn load_import(&mut self, key: &str, path: &str, remember: bool) -> bool {
        let content = match std::fs::read_to_string(path) {
            Ok(c) => c,
            Err(e) => {
                self.lyrics_error = Some(format!("Lecture de {path} impossible : {e}"));
                return false;
            }
        };
        match parse::parse_imported(&content, Some(path)) {
            Ok(mut doc) => {
                parse::stamp_source(&mut doc, "import", "Fichier local");
                doc.refresh_derived();
                if let Err(e) = self.cache.save(key, &doc, None) {
                    tracing::warn!("cache de l'import impossible : {e}");
                }
                tracing::info!(path, lines = doc.lines.len(), "paroles importées");
                self.lyrics = Some(doc);
                self.lyrics_error = None;
                self.no_lyrics = false;
                if remember {
                    self.choices.set(
                        key,
                        TrackChoice::File {
                            path: path.to_string(),
                        },
                    );
                    self.save_choices();
                    self.manual_choice = Some(format!("Fichier importé : {path}"));
                }
                true
            }
            Err(e) => {
                self.lyrics_error = Some(format!("Import impossible : {e}"));
                false
            }
        }
    }

    pub fn handle_cover_done(&mut self, key: String, image: Option<Arc<RgbaImage>>) {
        if key != self.track_key {
            return;
        }
        let Some(image) = image else { return };
        self.cover_image = Some(image);
        self.cover_generation += 1;
    }

    pub fn handle_search_done(&mut self, generation: u64, candidates: Vec<LyricsCandidate>) {
        if generation != self.search_generation {
            return;
        }
        self.searching = false;
        self.candidates = candidates;
        self.candidates_cycle = 0;
    }

    pub fn handle_preview_done(
        &mut self,
        key: String,
        result: std::result::Result<String, String>,
    ) {
        if let Some(preview) = self.preview.as_mut() {
            if preview.key == key {
                match result {
                    Ok(text) => {
                        preview.text = text;
                        preview.error = None;
                    }
                    Err(e) => {
                        preview.error = Some(e);
                    }
                }
            }
        }
    }

    // ------------------------------------------------------------------
    // Configuration helpers
    // ------------------------------------------------------------------

    fn apply_config_side_effects(
        &mut self,
        old_shortcuts: &ShortcutsConfig,
        old_auto_offset: bool,
        old_offset_ms: i32,
    ) {
        self.cfg.sanitize();
        self.save_cfg();
        // Record the user's change first: toggling the option may write a
        // learned value into the global offset, which is not a manual change.
        self.record_manual_correction(old_offset_ms);
        if old_auto_offset != self.cfg.overlay.auto_offset {
            self.relatch_auto_offset(true);
        }
        if self.provider.api_key != self.cfg.sources.betterlyrics_api_key.trim() {
            self.provider = Arc::new(ProviderCtx::new(
                self.cfg.sources.betterlyrics_api_key.clone(),
            ));
            tracing::info!("clé API Better Lyrics mise à jour");
        }
        if old_shortcuts != &self.cfg.shortcuts {
            let _ = self.shortcuts_tx.send(self.cfg.shortcuts.clone());
        }
        self.autostart_installed = self.paths.autostart_file().exists();
        // Turning automatic updates on triggers a check when none was tried
        // yet (a failed attempt is only retried at the next periodic tick).
        if self.cfg.update.auto && !self.update_attempted && !self.update.busy {
            self.spawn_update_check(false);
        }
    }

    pub fn apply_edit_config(&mut self, mut cfg: Config) {
        let old_shortcuts = self.cfg.shortcuts.clone();
        let old_auto_offset = self.cfg.overlay.auto_offset;
        let old_offset_ms = self.cfg.overlay.offset_ms;
        cfg.sanitize();
        self.cfg = cfg;
        self.apply_config_side_effects(&old_shortcuts, old_auto_offset, old_offset_ms);
    }

    fn set_style(&mut self, style: overlayrics_core::config::Style) {
        if self.cfg.general.style == style {
            return;
        }
        self.cfg.general.style = style;
        // Style changes use the new style's default size unless the user set
        // an explicit size for the previous style.
        self.cfg.overlay.width = None;
        self.cfg.overlay.height = None;
        self.save_cfg();
    }

    fn set_autostart(&self, enabled: bool) -> Result<()> {
        let file = self.paths.autostart_file();
        if enabled {
            let exe = self.exe_path.clone();
            if exe.as_os_str().is_empty() {
                anyhow::bail!("chemin de l'exécutable introuvable");
            }
            if let Some(parent) = file.parent() {
                std::fs::create_dir_all(parent)?;
            }
            let content = format!(
                "[Desktop Entry]\nType=Application\nName=Overlayrics\nComment=Paroles synchronisées en surimpression sur KDE Plasma\nExec=\"{}\" run\nIcon=audio-x-generic\nTerminal=false\nStartupNotify=false\nX-GNOME-Autostart-enabled=true\n",
                exe.display()
            );
            std::fs::write(&file, content)?;
        } else if file.exists() {
            std::fs::remove_file(&file)?;
        }
        Ok(())
    }

    fn diagnostics(&self) -> serde_json::Value {
        let learned_key = self.learned_output_key();
        json!({
            "version": env!("CARGO_PKG_VERSION"),
            "gpu": self.gpu,
            "overlay_error": self.overlay_error,
            "wayland_display": std::env::var("WAYLAND_DISPLAY").ok(),
            "session_type": std::env::var("XDG_SESSION_TYPE").ok(),
            "config_file": self.paths.config_file.display().to_string(),
            "cache_dir": self.cache.dir().display().to_string(),
            "socket": self.paths.socket_file.display().to_string(),
            "clock": {
                "corrections": self.clock.correction_count(),
                "jumps": self.clock.jump_count(),
                "stale_reports": self.clock.stale_reports(),
                "rate": self.clock.rate(),
                "duration_ms": self.clock.duration_ms(),
            },
            "auto_offset": {
                "enabled": self.cfg.overlay.auto_offset,
                "applied_ms": self.auto_applied_ms,
                "target_ms": self.auto_target_ms,
                "source": self.auto_source,
                "bluez": self.output.bluez.as_ref().map(|b| json!({
                    "device": b.device,
                    "name": b.name,
                    "delay_ms": b.delay_ms,
                })),
                "pipewire": self.output.pipewire.as_ref().map(|p| json!({
                    "sink": p.sink,
                    "label": p.label,
                    "latency_ms": p.latency_ms,
                    "bluetooth": p.bluetooth,
                })),
                "routed": self.output.routed.as_ref().map(|p| json!({
                    "sink": p.sink,
                    "label": p.label,
                    "latency_ms": p.latency_ms,
                    "bluetooth": p.bluetooth,
                })),
                "streams": self.output.graph.as_ref().map(|g| json!(g
                    .streams
                    .iter()
                    .map(|s| json!({
                        "node": s.node,
                        "app": s.app,
                        "binary": s.binary,
                        "state": s.state,
                        "sink": s.sink,
                    }))
                    .collect::<Vec<_>>())),
            },
            "learned": {
                "output": &learned_key,
                "applied_ms": self.learned_applied_ms,
                "ms": self.learning.learned_for(&learned_key),
                "active": self.learning.learned_value_for(&learned_key).is_some(),
                "tracks": self.learning.tracks_for(&learned_key),
                "samples": self.learning.samples_for(&learned_key),
                "note": "valeur reportée dans le décalage global au recalage, jamais ajoutée en plus",
            },
            "cache": self.cache.stats(),
            "players": self.player_infos(),
            "selected_player": self.selected_player,
            "track_key": self.track_key,
            "shortcuts": self.shortcuts,
            "autostart_file": self.paths.autostart_file().display().to_string(),
            "update": self.update,
            "restart_requested": self.restart_requested,
            "exe_path": self.exe_path.display().to_string(),
        })
    }

    // ------------------------------------------------------------------
    // Commands
    // ------------------------------------------------------------------

    pub fn handle_command(&mut self, command: Command) -> Reply {
        match command {
            Command::Ping => Reply::ok_data(None, json!("pong")),
            Command::Status | Command::Subscribe => {
                let mut reply = Reply::ok(None);
                reply.state = Some(Box::new(self.snapshot()));
                reply
            }
            Command::Toggle => {
                self.visible_user = !self.visible_user;
                Reply::ok(None)
            }
            Command::Show => {
                self.visible_user = true;
                Reply::ok(None)
            }
            Command::Hide => {
                self.visible_user = false;
                Reply::ok(None)
            }
            Command::Edit => {
                self.edit_mode = !self.edit_mode;
                tracing::info!(edit = self.edit_mode, "mode édition");
                Reply::ok(None)
            }
            Command::Offset { delta_ms } => {
                let before = self.cfg.overlay.offset_ms;
                self.cfg.overlay.offset_ms = (before + delta_ms).clamp(-60_000, 60_000);
                self.save_cfg();
                self.record_manual_correction(before);
                Reply::ok_data(None, json!({ "offset_ms": self.cfg.overlay.offset_ms }))
            }
            Command::SetOffset { ms } => {
                let before = self.cfg.overlay.offset_ms;
                self.cfg.overlay.offset_ms = ms.clamp(-60_000, 60_000);
                self.save_cfg();
                self.record_manual_correction(before);
                Reply::ok_data(None, json!({ "offset_ms": self.cfg.overlay.offset_ms }))
            }
            Command::TrackOffset { delta_ms } => {
                if self.track.is_none() {
                    return Reply::err(None, "aucun morceau en cours");
                }
                let v = self.offsets.add(&self.track_key, delta_ms);
                self.save_offsets();
                if v != 0 {
                    self.forget_current_track_sample();
                }
                Reply::ok_data(None, json!({ "track_offset_ms": v }))
            }
            Command::SetTrackOffset { ms } => {
                if self.track.is_none() {
                    return Reply::err(None, "aucun morceau en cours");
                }
                let v = self.offsets.set(&self.track_key, ms.clamp(-60_000, 60_000));
                self.save_offsets();
                if v != 0 {
                    self.forget_current_track_sample();
                }
                Reply::ok_data(None, json!({ "track_offset_ms": v }))
            }
            Command::ResetTrackOffset => {
                if self.track.is_none() {
                    return Reply::err(None, "aucun morceau en cours");
                }
                self.offsets.reset(&self.track_key);
                self.save_offsets();
                Reply::ok_data(None, json!({ "track_offset_ms": 0 }))
            }
            Command::ResetLearnedOffset { all } => {
                if all {
                    self.learning.clear();
                } else {
                    let output = self.learned_output_key();
                    if output.is_empty() {
                        return Reply::err(None, "aucune sortie audio connue");
                    }
                    self.learning.reset(&output);
                }
                if let Err(e) = self.learning.save(&self.paths.output_offsets_file) {
                    tracing::warn!("écriture des décalages appris impossible : {e}");
                }
                // Forget the learned value only: the current global offset is
                // kept as it is (no jump while a track is playing).
                if self.track.is_some() {
                    self.relatch_auto_offset(false);
                } else {
                    self.learned_applied_ms = 0;
                }
                Reply::ok_data(None, json!({ "learned_ms": 0, "all": all }))
            }
            Command::StyleNext => {
                let next = self.cfg.general.style.next();
                self.set_style(next);
                Reply::ok_data(None, json!({ "style": next.id() }))
            }
            Command::SetStyle { style } => match style
                .trim()
                .to_ascii_lowercase()
                .parse::<overlayrics_core::config::Style>()
            {
                Ok(s) => {
                    self.set_style(s);
                    Reply::ok_data(None, json!({ "style": s.id() }))
                }
                Err(e) => Reply::err(None, e),
            },
            Command::SetPreset { preset } => match preset.trim().parse::<Preset>() {
                Ok(p) => {
                    p.apply(&mut self.cfg);
                    self.cfg.sanitize();
                    self.save_cfg();
                    Reply::ok_data(
                        None,
                        json!({
                            "preset": p.id(),
                            "label": p.label(),
                            "font_size": self.cfg.overlay.font_size,
                            "background": self.cfg.overlay.background,
                            "background_opacity": self.cfg.overlay.background_opacity,
                            "opacity": self.cfg.overlay.opacity,
                        }),
                    )
                }
                Err(e) => Reply::err(None, e),
            },
            Command::LyricsNext => {
                if self.track.is_none() {
                    return Reply::err(None, "aucun morceau en cours");
                }
                if self.candidates.is_empty() {
                    return Reply::err(
                        None,
                        "aucune alternative disponible : lancez une recherche manuelle",
                    );
                }
                let idx = self.candidates_cycle % self.candidates.len();
                self.candidates_cycle += 1;
                let cand = self.candidates[idx].clone();
                let key = self.track_key.clone();
                self.manual_choice = Some(format!(
                    "{} · {} — {}",
                    cand.source_label, cand.title, cand.artist
                ));
                self.choices.set(
                    &key,
                    TrackChoice::Candidate {
                        candidate: Box::new(cand.clone()),
                    },
                );
                self.save_choices();
                self.no_lyrics = false;
                self.lyrics_error = None;
                self.spawn_candidate_fetch(cand.clone());
                Reply::ok_data(
                    None,
                    json!({ "candidate": cand.key(), "title": cand.title, "artist": cand.artist }),
                )
            }
            Command::Search { query } => {
                let q = query.trim().to_string();
                if q.is_empty() {
                    return Reply::err(None, "recherche vide");
                }
                self.searching = true;
                self.preview = None;
                self.candidates.clear();
                self.search_generation += 1;
                let generation = self.search_generation;
                let provider = self.provider.clone();
                let sources = self.cfg.sources.clone();
                let hint = self.track.clone();
                let tx = self.tx.clone();
                self.tokio.spawn(async move {
                    let list = providers::search_all(&provider, &sources, &q, hint.as_ref()).await;
                    let _ = tx.send(AppEvent::SearchDone {
                        generation,
                        candidates: list,
                    });
                });
                Reply::ok(None)
            }
            Command::PreviewCandidate { candidate } => {
                let key = candidate.key();
                self.preview = Some(PreviewView {
                    key: key.clone(),
                    text: "Chargement de l’aperçu…".to_string(),
                    error: None,
                });
                let provider = self.provider.clone();
                let tx = self.tx.clone();
                self.tokio.spawn(async move {
                    let result = match providers::preview_candidate(&provider, &candidate).await {
                        Ok((_, text)) => Ok(text),
                        Err(e) => Err(e.to_string()),
                    };
                    let _ = tx.send(AppEvent::PreviewDone { key, result });
                });
                Reply::ok(None)
            }
            Command::Choose { candidate } => {
                if self.track.is_none() {
                    return Reply::err(None, "aucun morceau en cours");
                }
                let key = self.track_key.clone();
                let cand = *candidate;
                self.manual_choice = Some(format!(
                    "{} · {} — {}",
                    cand.source_label, cand.title, cand.artist
                ));
                self.choices.set(
                    &key,
                    TrackChoice::Candidate {
                        candidate: Box::new(cand.clone()),
                    },
                );
                self.save_choices();
                self.no_lyrics = false;
                self.lyrics_error = None;
                self.spawn_candidate_fetch(cand);
                Reply::ok(None)
            }
            Command::Import { path } => {
                if self.track.is_none() {
                    return Reply::err(None, "aucun morceau en cours");
                }
                let key = self.track_key.clone();
                if self.load_import(&key, path.trim(), true) {
                    Reply::ok(None)
                } else {
                    Reply::err(
                        None,
                        self.lyrics_error
                            .clone()
                            .unwrap_or_else(|| "import impossible".to_string()),
                    )
                }
            }
            Command::NoLyrics => {
                if self.track.is_none() {
                    return Reply::err(None, "aucun morceau en cours");
                }
                let key = self.track_key.clone();
                self.choices.set(&key, TrackChoice::NoLyrics);
                self.save_choices();
                self.manual_choice = Some("Pas de paroles".to_string());
                self.no_lyrics = true;
                self.lyrics = None;
                self.lyrics_error = None;
                self.fetching = false;
                self.fetch_generation += 1;
                Reply::ok(None)
            }
            Command::ClearLyricsOverride => {
                if self.track.is_none() {
                    return Reply::err(None, "aucun morceau en cours");
                }
                let key = self.track_key.clone();
                self.choices.remove(&key);
                self.save_choices();
                self.start_track_flow();
                Reply::ok(None)
            }
            Command::SetConfig { config } => {
                let old_shortcuts = self.cfg.shortcuts.clone();
                let old_auto_offset = self.cfg.overlay.auto_offset;
                let old_offset_ms = self.cfg.overlay.offset_ms;
                self.cfg = *config;
                self.apply_config_side_effects(&old_shortcuts, old_auto_offset, old_offset_ms);
                Reply::ok(None)
            }
            Command::ClearCache => {
                let removed = self.cache.clear();
                Reply::ok_data(None, json!({ "removed": removed }))
            }
            Command::Players => Reply::ok_data(
                None,
                serde_json::to_value(self.player_infos()).unwrap_or_else(|_| json!([])),
            ),
            Command::SelectPlayer { id } => {
                let id = id.trim().to_string();
                if !id.is_empty() && !self.players.iter().any(|p| p.id == id) {
                    return Reply::err(None, format!("lecteur inconnu : {id}"));
                }
                self.cfg.general.preferred_player = id;
                self.save_cfg();
                let snap = MediaSnapshot {
                    players: self.players.clone(),
                    bluez_transport: self.output.bluez.clone(),
                };
                self.handle_media(snap);
                Reply::ok(None)
            }
            Command::SetAutostart { enabled } => match self.set_autostart(enabled) {
                Ok(()) => {
                    self.cfg.general.autostart = enabled;
                    self.save_cfg();
                    self.autostart_installed = self.paths.autostart_file().exists();
                    Reply::ok(None)
                }
                Err(e) => Reply::err(None, format!("lancement au démarrage : {e}")),
            },
            Command::Diagnostics => Reply::ok_data(None, self.diagnostics()),
            Command::CheckUpdate => {
                self.spawn_update_check(true);
                Reply::ok(None)
            }
            Command::InstallUpdate => {
                self.spawn_update_install();
                Reply::ok(None)
            }
            Command::Restart => {
                self.restart_requested = true;
                self.quit_requested = true;
                Reply::ok(None)
            }
            Command::Quit => {
                self.quit_requested = true;
                Reply::ok(None)
            }
        }
    }
}

fn summarize_errors(errors: &[(String, String)]) -> String {
    if errors.is_empty() {
        return "Aucune source n'a trouvé de paroles pour ce morceau.".to_string();
    }
    let parts: Vec<String> = errors
        .iter()
        .map(|(s, e)| format!("{} : {}", providers::provider_label(s), e))
        .collect();
    format!("Aucune parole trouvée ({})", parts.join(" ; "))
}

/// Best-effort human summary used by the CLI.
pub fn summary_line(snapshot: &StateSnapshot) -> String {
    let track = match &snapshot.track {
        Some(t) => {
            let title = clean_title(&t.title);
            if t.artist.is_empty() {
                title
            } else {
                format!("{title} — {}", t.artist)
            }
        }
        None => "aucun morceau".to_string(),
    };
    let state = if snapshot.track.is_none() {
        "arrêt".to_string()
    } else if snapshot.playing {
        "lecture".to_string()
    } else {
        "pause".to_string()
    };
    let lyrics = match &snapshot.lyrics {
        Some(l) => format!("{} ({})", l.source_label, l.sync.label()),
        None if snapshot.fetching => "recherche…".to_string(),
        None if !snapshot.fetching && snapshot.lyrics_error.is_some() => "introuvables".to_string(),
        None => "aucunes".to_string(),
    };
    let vis = if snapshot.visible {
        "visible"
    } else {
        "masqué"
    };
    format!("{track} · {state} · paroles : {lyrics} · {vis}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::output::parse_pw_graph;
    use std::sync::Mutex;

    const GRAPH: &str = r#"[
      {"id": 0, "type": "PipeWire:Interface:Metadata", "props": {"metadata.name": "default"},
       "metadata": [{"key": "default.audio.sink", "value": {"name": "alsa_output.speakers"}}]},
      {"id": 40, "type": "PipeWire:Interface:Node",
       "info": {"state": "running",
                "props": {"node.name": "alsa_output.speakers", "media.class": "Audio/Sink", "node.description": "Speakers"},
                "params": {"Latency": [{"direction": "Input", "maxNs": 3000000}]}}},
      {"id": 41, "type": "PipeWire:Interface:Node",
       "info": {"state": "running",
                "props": {"node.name": "alsa_output.headset", "media.class": "Audio/Sink", "node.description": "USB Headset"},
                "params": {"Latency": [{"direction": "Input", "maxNs": 24000000}]}}},
      {"id": 60, "type": "PipeWire:Interface:Node",
       "info": {"state": "running",
                "props": {"node.name": "firefox", "media.class": "Stream/Output/Audio", "application.name": "Firefox", "application.process.binary": "firefox"}}},
      {"id": 81, "type": "PipeWire:Interface:Link",
       "info": {"output-node-id": 60, "input-node-id": 41, "state": "active"}}
    ]"#;

    fn test_daemon(tag: &str) -> (Daemon, tokio::runtime::Runtime) {
        let root =
            std::env::temp_dir().join(format!("overlayrics-daemon-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::env::set_var("OVERLAYRICS_CONFIG_DIR", root.join("config"));
        std::env::set_var("OVERLAYRICS_CACHE_DIR", root.join("cache"));
        std::env::set_var("XDG_RUNTIME_DIR", root.join("run"));
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let (tx, _rx) = calloop::channel::channel();
        let subscribers: crate::ipc::Subscribers = Arc::new(Mutex::new(Vec::new()));
        let (shortcuts_tx, _shortcuts_rx) = mpsc::unbounded_channel();
        let daemon = Daemon::new(tx, rt.handle().clone(), subscribers, shortcuts_tx);
        (daemon, rt)
    }

    fn set_track(d: &mut Daemon, key: &str) {
        d.track_key = key.to_string();
        d.track = Some(TrackInfo {
            title: key.to_string(),
            ..Default::default()
        });
        d.clock.reset_track(now_ns(), 0, Some(180_000), true);
    }

    #[test]
    fn pipewire_route_follows_player_stream_and_falls_back() {
        let (mut d, _rt) = test_daemon("route");
        d.cfg.overlay.auto_offset = true;
        d.selected_player = Some("mpris:org.mpris.MediaPlayer2.firefox".into());
        set_track(&mut d, "track-1");
        d.handle_pipewire_output(Some(parse_pw_graph(GRAPH).unwrap()));
        // Firefox's stream is linked to the headset (24 ms), not the default
        // speakers (3 ms).
        assert_eq!(d.auto_applied_ms, 24);
        assert_eq!(d.auto_source, "pipewire:alsa_output.headset");
        assert_eq!(
            d.output.routed.as_ref().unwrap().sink,
            "alsa_output.headset"
        );
        // A player with no matching stream keeps the default sink.
        d.selected_player = Some("mpris:org.mpris.MediaPlayer2.vlc".into());
        d.output.resolve_routed(d.selected_player.as_deref());
        d.relatch_auto_offset(true);
        assert_eq!(d.auto_applied_ms, 3);
        assert_eq!(d.auto_source, "pipewire:alsa_output.speakers");
        // BlueZ player: default sink (BlueZ handles its own delay).
        d.selected_player = Some("bluez:/org/bluez/hci0/dev_AA".into());
        d.output.resolve_routed(d.selected_player.as_deref());
        d.relatch_auto_offset(true);
        assert_eq!(d.auto_applied_ms, 3);
        let _ = std::fs::remove_dir_all(d.paths.config_dir.parent().unwrap());
    }

    const HEADSET: &str = "pipewire:alsa_output.headset";

    #[test]
    fn learned_global_offset_replaces_global_at_latch_without_double_count() {
        let (mut d, _rt) = test_daemon("learn");
        d.cfg.overlay.auto_offset = true;
        d.selected_player = Some("mpris:org.mpris.MediaPlayer2.firefox".into());
        d.handle_pipewire_output(Some(parse_pw_graph(GRAPH).unwrap()));

        // Tracks 1-3: the user settles the global offset at 40, 50 and 60 ms
        // (through SetOffset, the settings config path and SetConfig).
        set_track(&mut d, "track-1");
        d.relatch_auto_offset(true);
        assert_eq!(d.auto_applied_ms, 24);
        assert_eq!(d.learned_applied_ms, 0);
        let reply = d.handle_command(Command::SetOffset { ms: 40 });
        assert!(reply.ok);
        assert_eq!(d.cfg.overlay.offset_ms, 40);
        assert_eq!(d.learning.learned_value_for(HEADSET), None);

        set_track(&mut d, "track-2");
        d.relatch_auto_offset(true);
        let mut cfg = d.cfg.clone();
        cfg.overlay.offset_ms = 50;
        d.apply_edit_config(cfg);
        assert_eq!(d.cfg.overlay.offset_ms, 50);
        assert_eq!(d.learning.tracks_for(HEADSET), 2);
        assert_eq!(d.learning.learned_value_for(HEADSET), None);

        set_track(&mut d, "track-3");
        d.relatch_auto_offset(true);
        let mut cfg = d.cfg.clone();
        cfg.overlay.offset_ms = 60;
        let reply = d.handle_command(Command::SetConfig {
            config: Box::new(cfg),
        });
        assert!(reply.ok);
        assert_eq!(d.cfg.overlay.offset_ms, 60);
        assert_eq!(d.learning.tracks_for(HEADSET), 3);
        // Median of 40, 50, 60: +50 ms, but nothing is re-applied mid-track.
        assert_eq!(d.learning.learned_value_for(HEADSET), Some(50));
        assert_eq!(d.learned_applied_ms, 0);
        let last = d.learning.samples_for(HEADSET).last().unwrap();
        assert_eq!(last.track, "track-3");
        assert_eq!(last.value_ms, 60);

        // Track 4 start: the learned value is WRITTEN INTO the global offset
        // (60 -> 50), not added on top of it. The total shift stays
        // auto + global = 24 + 50 = 74 ms, never 24 + 60 + 50.
        set_track(&mut d, "track-4");
        d.relatch_auto_offset(true);
        assert_eq!(d.cfg.overlay.offset_ms, 50);
        assert_eq!(d.auto_applied_ms, 24);
        assert_eq!(d.learned_applied_ms, 50);
        let at = now_ns();
        let total_now = d.clock.lyric_time_ms(at, d.cfg.overlay.offset_ms, 24);
        let total_expected = d.clock.lyric_time_ms(at, 74, 0);
        assert!(total_now.abs_diff(total_expected) <= 1);
        let snap = d.snapshot();
        assert_eq!(snap.auto_offset_ms, 24);
        assert_eq!(snap.learned_offset_ms, 50);
        assert_eq!(snap.learned_tracks, 3);

        // A manual nudge stays latched through pause/resume on the same
        // output; the learned model updates in the background (40, 50, 60,
        // 75 -> median 55) without overwriting the current global offset.
        let reply = d.handle_command(Command::Offset { delta_ms: 25 });
        assert!(reply.ok);
        assert_eq!(d.cfg.overlay.offset_ms, 75);
        assert_eq!(d.learning.learned_value_for(HEADSET), Some(55));
        d.relatch_auto_offset(false);
        assert_eq!(d.cfg.overlay.offset_ms, 75);
        assert_eq!(d.learned_applied_ms, 55);

        // Next track start latches the new median (55) into the global offset.
        set_track(&mut d, "track-5");
        d.relatch_auto_offset(true);
        assert_eq!(d.cfg.overlay.offset_ms, 55);
        assert_eq!(d.learned_applied_ms, 55);

        // A per-track offset is track-specific: global changes are not
        // learned while it is set...
        let reply = d.handle_command(Command::SetTrackOffset { ms: 30 });
        assert!(reply.ok);
        let reply = d.handle_command(Command::Offset { delta_ms: 100 });
        assert!(reply.ok);
        assert_eq!(d.cfg.overlay.offset_ms, 155);
        assert_eq!(d.learning.tracks_for(HEADSET), 4);
        d.offsets.reset("track-5");

        // ...and a sample already recorded for a track is dropped when a
        // per-track offset is set on that same track.
        set_track(&mut d, "track-6");
        d.relatch_auto_offset(true);
        assert_eq!(d.cfg.overlay.offset_ms, 55);
        let reply = d.handle_command(Command::Offset { delta_ms: 5 });
        assert!(reply.ok);
        assert_eq!(d.learning.tracks_for(HEADSET), 5);
        assert!(d
            .learning
            .samples_for(HEADSET)
            .iter()
            .any(|s| s.track == "track-6"));
        let reply = d.handle_command(Command::SetTrackOffset { ms: -20 });
        assert!(reply.ok);
        assert_eq!(d.learning.tracks_for(HEADSET), 4);
        assert!(!d
            .learning
            .samples_for(HEADSET)
            .iter()
            .any(|s| s.track == "track-6"));

        // Stopped: the stored tracks of the current output stay visible so
        // the settings button can still forget the learned value.
        d.clear_track();
        let snap = d.snapshot();
        assert_eq!(snap.learned_tracks, 4);
        assert_eq!(snap.learned_offset_ms, 0);
        let global_before = d.cfg.overlay.offset_ms;
        let reply = d.handle_command(Command::ResetLearnedOffset { all: false });
        assert!(reply.ok, "{:?}", reply.error);
        assert_eq!(d.learning.learned_value_for(HEADSET), None);
        assert_eq!(d.learned_applied_ms, 0);
        // Forgetting keeps the current manual global offset.
        assert_eq!(d.cfg.overlay.offset_ms, global_before);
        assert!(
            d.paths.output_offsets_file.exists(),
            "le magasin vidé est enregistré"
        );
        let reply = d.handle_command(Command::ResetLearnedOffset { all: true });
        assert!(reply.ok, "{:?}", reply.error);
        let _ = std::fs::remove_dir_all(d.paths.config_dir.parent().unwrap());
    }

    #[test]
    fn learned_value_is_applied_per_output_when_the_player_changes() {
        let (mut d, _rt) = test_daemon("outputs");
        d.cfg.overlay.auto_offset = true;
        d.selected_player = Some("mpris:org.mpris.MediaPlayer2.firefox".into());
        d.handle_pipewire_output(Some(parse_pw_graph(GRAPH).unwrap()));
        // Learn +50 ms on the headset (samples 40, 50, 60).
        for (key, value) in [("h1", 40), ("h2", 50), ("h3", 60)] {
            set_track(&mut d, key);
            d.relatch_auto_offset(true);
            let reply = d.handle_command(Command::SetOffset { ms: value });
            assert!(reply.ok);
        }
        assert_eq!(d.learning.learned_value_for(HEADSET), Some(50));
        // Switch to a player that falls back to the speakers (3 ms): no
        // learned value for that output, so the global offset is untouched.
        d.selected_player = Some("mpris:org.mpris.MediaPlayer2.vlc".into());
        d.output.resolve_routed(d.selected_player.as_deref());
        set_track(&mut d, "s1");
        d.relatch_auto_offset(true);
        assert_eq!(d.auto_applied_ms, 3);
        assert_eq!(d.auto_source, "pipewire:alsa_output.speakers");
        assert_eq!(d.learned_applied_ms, 0);
        assert_eq!(d.cfg.overlay.offset_ms, 60);
        // Back on the headset: the learned +50 ms replaces the global offset.
        d.selected_player = Some("mpris:org.mpris.MediaPlayer2.firefox".into());
        d.output.resolve_routed(d.selected_player.as_deref());
        set_track(&mut d, "h4");
        d.relatch_auto_offset(true);
        assert_eq!(d.auto_applied_ms, 24);
        assert_eq!(d.learned_applied_ms, 50);
        assert_eq!(d.cfg.overlay.offset_ms, 50);
        // The learned value is saved in the config and survives a reload.
        let saved = Config::load(&d.paths.config_file).unwrap();
        assert_eq!(saved.overlay.offset_ms, 50);
        let _ = std::fs::remove_dir_all(d.paths.config_dir.parent().unwrap());
    }
}
