//! Settings window (egui/eframe), launched as its own process. It subscribes
//! to the daemon IPC stream for live preview: every change is sent with
//! `SetConfig` and applied to the overlay immediately.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{bail, Context, Result};
use egui::{Color32, RichText};
use overlayrics_core::config::{
    ColorMode, ColorsConfig, PositionPreset, ShortcutsConfig, Style, SHORTCUT_IDS, SOURCE_IDS,
};
use overlayrics_core::presets::{Preset, PresetGroup};
use overlayrics_core::protocol::{socket_path, Command, Reply, Request, StateSnapshot};
use overlayrics_core::providers::provider_label;

use crate::ipc;
use crate::update;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    General,
    Appearance,
    Colors,
    Sources,
    Shortcuts,
    Updates,
    Cache,
}

impl Tab {
    pub fn from_str(s: Option<&str>) -> Self {
        match s.map(|v| v.trim().to_ascii_lowercase()).as_deref() {
            Some("general") | Some("général") | Some("générale") => Tab::General,
            Some("appearance") | Some("apparence") => Tab::Appearance,
            Some("colors") | Some("couleurs") => Tab::Colors,
            Some("sources") | Some("lyrics") | Some("paroles") => Tab::Sources,
            Some("shortcuts") | Some("raccourcis") => Tab::Shortcuts,
            Some("updates")
            | Some("update")
            | Some("mise à jour")
            | Some("mises à jour")
            | Some("mise a jour")
            | Some("mises a jour")
            | Some("maj") => Tab::Updates,
            Some("cache") | Some("diagnostics") | Some("diagnostic") => Tab::Cache,
            _ => Tab::General,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Tab::General => "Général",
            Tab::Appearance => "Apparence",
            Tab::Colors => "Couleurs",
            Tab::Sources => "Sources & paroles",
            Tab::Shortcuts => "Raccourcis",
            Tab::Updates => "Mises à jour",
            Tab::Cache => "Cache & diagnostic",
        }
    }
}

const ALL_TABS: [Tab; 7] = [
    Tab::General,
    Tab::Appearance,
    Tab::Colors,
    Tab::Sources,
    Tab::Shortcuts,
    Tab::Updates,
    Tab::Cache,
];

/// Short human age of a Unix timestamp.
fn format_age(seconds: u64) -> String {
    match seconds {
        0..=59 => "à l'instant".to_string(),
        60..=3599 => format!("il y a {} min", seconds / 60),
        3600..=86_399 => format!("il y a {} h", seconds / 3600),
        _ => format!("il y a {} j", seconds / 86_400),
    }
}

struct Shared {
    snapshot: Mutex<StateSnapshot>,
    version: AtomicU64,
    connected: AtomicBool,
    last_error: Mutex<Option<String>>,
    ctx: Mutex<Option<egui::Context>>,
}

impl Shared {
    fn request_repaint(&self) {
        if let Some(ctx) = self.ctx.lock().unwrap_or_else(|e| e.into_inner()).clone() {
            ctx.request_repaint();
        }
    }

    fn set_error(&self, msg: Option<String>) {
        *self.last_error.lock().unwrap_or_else(|e| e.into_inner()) = msg;
    }
}

fn subscribe_loop(shared: &Shared) -> Result<()> {
    let path = socket_path();
    let stream = UnixStream::connect(&path)
        .with_context(|| format!("démon Overlayrics injoignable (socket {})", path.display()))?;
    let mut writer = stream.try_clone()?;
    let request = Request {
        id: Some(1),
        command: Command::Subscribe,
    };
    let mut text = serde_json::to_string(&request)?;
    text.push('\n');
    writer.write_all(text.as_bytes())?;
    writer.flush()?;
    shared.connected.store(true, Ordering::SeqCst);
    shared.set_error(None);
    shared.request_repaint();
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
            *shared.snapshot.lock().unwrap_or_else(|e| e.into_inner()) = *state;
            shared.version.fetch_add(1, Ordering::SeqCst);
            shared.request_repaint();
        }
    }
    bail!("connexion au démon fermée");
}

fn spawn_listener(shared: Arc<Shared>) {
    std::thread::spawn(move || loop {
        let res = subscribe_loop(&shared);
        shared.connected.store(false, Ordering::SeqCst);
        if let Err(e) = res {
            shared.set_error(Some(format!("{e:#}")));
            shared.request_repaint();
        }
        std::thread::sleep(Duration::from_millis(800));
    });
}

/// Re-launch this executable as `overlayrics settings [--tab X]`.
pub fn spawn_settings(tab: Option<&str>) {
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let mut cmd = std::process::Command::new(exe);
    cmd.arg("settings");
    if let Some(t) = tab {
        cmd.arg("--tab").arg(t);
    }
    if let Err(e) = cmd.spawn() {
        tracing::warn!("ouverture de la fenêtre de réglages impossible : {e}");
    }
}

/// Open the settings window in this process.
pub fn run(tab: Tab) -> Result<()> {
    let shared = Arc::new(Shared {
        snapshot: Mutex::new(StateSnapshot::default()),
        version: AtomicU64::new(0),
        connected: AtomicBool::new(false),
        last_error: Mutex::new(None),
        ctx: Mutex::new(None),
    });
    spawn_listener(shared.clone());
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1020.0, 780.0])
            .with_min_inner_size([760.0, 540.0])
            .with_title("Overlayrics — Réglages"),
        ..Default::default()
    };
    let shared_for_app = shared.clone();
    eframe::run_native(
        "Overlayrics",
        options,
        Box::new(move |cc| {
            cc.egui_ctx.set_visuals(egui::Visuals::dark());
            *shared_for_app.ctx.lock().unwrap_or_else(|e| e.into_inner()) =
                Some(cc.egui_ctx.clone());
            Ok(Box::new(SettingsApp::new(tab, shared_for_app)))
        }),
    )
    .map_err(|e| anyhow::anyhow!("fenêtre de réglages impossible : {e}"))
}

struct SettingsApp {
    shared: Arc<Shared>,
    seen_version: u64,
    snapshot: StateSnapshot,
    config: overlayrics_core::config::Config,
    applied: overlayrics_core::config::Config,
    pending_sent: Option<overlayrics_core::config::Config>,
    tab: Tab,
    search_query: String,
    import_path: String,
    /// Draft text of shortcut trigger fields, applied on focus loss.
    trigger_drafts: std::collections::HashMap<String, String>,
}

impl SettingsApp {
    fn new(tab: Tab, shared: Arc<Shared>) -> Self {
        let snapshot = shared
            .snapshot
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        let config = snapshot.config.clone();
        Self {
            shared,
            seen_version: 0,
            snapshot,
            applied: config.clone(),
            config,
            pending_sent: None,
            tab,
            search_query: String::new(),
            import_path: String::new(),
            trigger_drafts: std::collections::HashMap::new(),
        }
    }

    fn send(&self, command: Command) {
        let shared = self.shared.clone();
        std::thread::spawn(move || {
            if let Err(e) = ipc::send(command) {
                tracing::warn!("commande refusée par le démon : {e:#}");
                shared.set_error(Some(format!("{e:#}")));
                shared.request_repaint();
            }
        });
    }

    fn poll(&mut self) {
        let v = self.shared.version.load(Ordering::SeqCst);
        if v != self.seen_version {
            self.seen_version = v;
            let snap = self
                .shared
                .snapshot
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone();
            self.snapshot = snap;
            if let Some(sent) = &self.pending_sent {
                if &self.snapshot.config == sent {
                    self.pending_sent = None;
                }
            } else if self.snapshot.config != self.config {
                // Configuration changed outside the window (edit mode, CLI, file).
                self.config = self.snapshot.config.clone();
                self.applied = self.config.clone();
                self.trigger_drafts.clear();
            }
        }
    }

    fn flush_config(&mut self) {
        if self.config != self.applied {
            self.applied = self.config.clone();
            self.pending_sent = Some(self.config.clone());
            self.send(Command::SetConfig {
                config: Box::new(self.config.clone()),
            });
        }
    }

    fn header(&mut self, ui: &mut egui::Ui) {
        egui::Panel::top("header").show(ui, |ui| {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.heading("Overlayrics");
                ui.separator();
                let connected = self.shared.connected.load(Ordering::SeqCst);
                if connected {
                    ui.colored_label(Color32::from_rgb(130, 210, 140), "● démon connecté");
                } else {
                    ui.colored_label(Color32::from_rgb(235, 140, 120), "● démon injoignable");
                }
                if let Some(err) = self
                    .shared
                    .last_error
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .clone()
                {
                    ui.label(RichText::new(err).weak());
                }
            });
            ui.horizontal(|ui| {
                match &self.snapshot.track {
                    Some(t) => {
                        ui.label(RichText::new(format!("{} — {}", t.title, t.artist)).strong());
                        if let Some(l) = &self.snapshot.lyrics {
                            ui.label(
                                RichText::new(format!("({} · {})", l.source_label, l.format))
                                    .weak(),
                            );
                        } else if self.snapshot.fetching {
                            ui.spinner();
                            ui.label("Recherche des paroles…");
                        }
                    }
                    None => {
                        ui.label(RichText::new("Aucune lecture en cours").weak());
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .button(if self.snapshot.visible {
                            "Masquer l’overlay"
                        } else {
                            "Afficher l’overlay"
                        })
                        .clicked()
                    {
                        self.send(Command::Toggle);
                    }
                    let edit = ui.selectable_label(self.snapshot.edit_mode, "Mode édition");
                    if edit.clicked() {
                        self.send(Command::Edit);
                    }
                });
            });
            ui.add_space(4.0);
        });
    }

    fn tabs(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            for tab in ALL_TABS {
                if ui.selectable_label(self.tab == tab, tab.label()).clicked() {
                    self.tab = tab;
                }
            }
        });
        ui.separator();
    }

    fn general_tab(&mut self, ui: &mut egui::Ui) {
        ui.add_space(4.0);
        ui.strong("Overlay");
        ui.separator();
        ui.horizontal(|ui| {
            ui.label("Style :");
            egui::ComboBox::from_id_salt("style_combo")
                .selected_text(self.config.general.style.label())
                .show_ui(ui, |ui| {
                    for s in Style::ALL {
                        if ui.selectable_value(&mut self.config.general.style, s, s.label()).changed() {
                            self.config.overlay.width = None;
                            self.config.overlay.height = None;
                        }
                    }
                });
            ui.label(RichText::new("(Karaoké : 1–2 lignes · Défilement : 3–5 lignes · Panneau latéral : pochette + titre + paroles)").weak());
        });
        ui.horizontal(|ui| {
            ui.label("Écran :");
            ui.add(
                egui::TextEdit::singleline(&mut self.config.general.output)
                    .hint_text("Automatique (écran principal)")
                    .desired_width(240.0),
            );
            ui.label(RichText::new("nom de sortie KWin, ex. DP-1").weak());
        });
        ui.horizontal(|ui| {
            ui.label("Position :");
            egui::ComboBox::from_id_salt("position_combo")
                .selected_text(self.config.overlay.position.label())
                .show_ui(ui, |ui| {
                    for p in PositionPreset::ALL {
                        ui.selectable_value(&mut self.config.overlay.position, p, p.label());
                    }
                });
            if self.config.overlay.position == PositionPreset::Custom {
                ui.label("X :");
                ui.add(
                    egui::DragValue::new(&mut self.config.overlay.x)
                        .range(-8000..=16000)
                        .suffix(" px"),
                );
                ui.label("Y :");
                ui.add(
                    egui::DragValue::new(&mut self.config.overlay.y)
                        .range(-8000..=16000)
                        .suffix(" px"),
                );
            }
        });
        ui.horizontal(|ui| {
            ui.label("Marges :");
            ui.label("horizontale");
            ui.add(
                egui::DragValue::new(&mut self.config.overlay.margin_x)
                    .range(0..=4000)
                    .suffix(" px"),
            );
            ui.label("verticale");
            ui.add(
                egui::DragValue::new(&mut self.config.overlay.margin_y)
                    .range(0..=4000)
                    .suffix(" px"),
            );
        });
        ui.horizontal(|ui| {
            let mut custom =
                self.config.overlay.width.is_some() || self.config.overlay.height.is_some();
            if ui.checkbox(&mut custom, "Taille personnalisée").changed() {
                if custom {
                    let (w, h) = self.config.overlay.size_for(self.config.general.style);
                    self.config.overlay.width = Some(w);
                    self.config.overlay.height = Some(h);
                } else {
                    self.config.overlay.width = None;
                    self.config.overlay.height = None;
                }
            }
            if custom {
                let (dw, dh) = self.config.overlay.size_for(self.config.general.style);
                let mut w = self.config.overlay.width.unwrap_or(dw);
                let mut h = self.config.overlay.height.unwrap_or(dh);
                ui.label("largeur");
                if ui
                    .add(egui::DragValue::new(&mut w).range(160..=7680).suffix(" px"))
                    .changed()
                {
                    self.config.overlay.width = Some(w);
                }
                ui.label("hauteur");
                if ui
                    .add(egui::DragValue::new(&mut h).range(80..=4320).suffix(" px"))
                    .changed()
                {
                    self.config.overlay.height = Some(h);
                }
            } else {
                let (w, h) = self.config.overlay.size_for(self.config.general.style);
                ui.label(RichText::new(format!("{w} × {h} px (taille du style)")).weak());
            }
        });

        ui.add_space(10.0);
        ui.strong("Texte");
        ui.separator();
        ui.horizontal(|ui| {
            ui.label("Police :");
            ui.add(
                egui::TextEdit::singleline(&mut self.config.overlay.font_family)
                    .hint_text("Vide = police système par défaut")
                    .desired_width(260.0),
            );
        });
        ui.add(
            egui::Slider::new(&mut self.config.overlay.font_size, 12.0..=120.0)
                .text("Taille du texte (px)"),
        );
        ui.add(
            egui::Slider::new(&mut self.config.overlay.line_height, 0.9..=2.0).text("Interligne"),
        );
        ui.add(
            egui::Slider::new(&mut self.config.overlay.opacity, 0.2..=1.0)
                .text("Opacité de l’overlay"),
        );

        ui.add_space(10.0);
        ui.strong("Comportement");
        ui.separator();
        ui.checkbox(
            &mut self.config.general.hide_on_pause,
            "Masquer l’overlay en pause",
        );
        ui.checkbox(
            &mut self.config.general.hide_without_lyrics,
            "Masquer l’overlay quand aucune parole n’est disponible",
        );
        ui.horizontal(|ui| {
            ui.label("Limite d’images par seconde :");
            ui.add(egui::Slider::new(&mut self.config.general.fps_limit, 5..=144).suffix(" i/s"));
        });
        ui.add(
            egui::Slider::new(&mut self.config.general.instrumental_gap_ms, 2000..=30_000)
                .text("Seuil des points instrumentaux (ms)"),
        );
        let mut autostart = self.snapshot.autostart_installed;
        if ui
            .checkbox(
                &mut autostart,
                "Lancer Overlayrics au démarrage de la session",
            )
            .changed()
        {
            self.send(Command::SetAutostart { enabled: autostart });
        }

        ui.add_space(10.0);
        ui.strong("Synchronisation");
        ui.separator();
        ui.horizontal(|ui| {
            ui.label("Décalage global :");
            if ui.button("−50 ms").clicked() {
                self.send(Command::Offset { delta_ms: -50 });
            }
            let mut offset = self.config.overlay.offset_ms;
            if ui
                .add(
                    egui::DragValue::new(&mut offset)
                        .range(-60_000..=60_000)
                        .speed(1.0)
                        .suffix(" ms"),
                )
                .changed()
            {
                self.config.overlay.offset_ms = offset;
            }
            if ui.button("+50 ms").clicked() {
                self.send(Command::Offset { delta_ms: 50 });
            }
            ui.label(RichText::new("positif = paroles plus tôt").weak());
        });
        ui.horizontal(|ui| {
            ui.label("Décalage du morceau :");
            if ui.button("−50 ms").clicked() {
                self.send(Command::TrackOffset { delta_ms: -50 });
            }
            let mut toff = self.snapshot.per_track_offset_ms;
            if ui
                .add(
                    egui::DragValue::new(&mut toff)
                        .range(-60_000..=60_000)
                        .speed(1.0)
                        .suffix(" ms"),
                )
                .changed()
            {
                self.send(Command::SetTrackOffset { ms: toff });
            }
            if ui.button("+50 ms").clicked() {
                self.send(Command::TrackOffset { delta_ms: 50 });
            }
            if ui.button("Réinitialiser").clicked() {
                self.send(Command::ResetTrackOffset);
            }
        });

        ui.add_space(10.0);
        ui.strong("Lecteur média");
        ui.separator();
        let mut pref = self.config.general.preferred_player.clone();
        let before = pref.clone();
        ui.radio_value(
            &mut pref,
            String::new(),
            "Automatique (lecteur en cours de lecture)",
        );
        if self.snapshot.players.is_empty() {
            ui.label(
                RichText::new("Aucun lecteur détecté pour le moment (MPRIS ou Bluetooth).").weak(),
            );
        }
        for p in &self.snapshot.players {
            let label = format!(
                "{} [{}] · {}{}",
                p.name,
                p.bus,
                p.status,
                if p.is_playing { " · en lecture" } else { "" }
            );
            ui.radio_value(&mut pref, p.id.clone(), label);
        }
        if pref != before {
            self.config.general.preferred_player = pref.clone();
            self.send(Command::SelectPlayer { id: pref });
        }
    }

    fn appearance_tab(&mut self, ui: &mut egui::Ui) {
        ui.add_space(4.0);
        ui.strong("Préréglages");
        ui.separator();
        for group in PresetGroup::ALL {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(format!("{} :", group.label())).weak());
                for preset in Preset::group_presets(group) {
                    if ui
                        .button(preset.label())
                        .on_hover_text(preset.description())
                        .clicked()
                    {
                        preset.apply(&mut self.config);
                    }
                }
            });
        }
        ui.label(
            RichText::new(format!(
                "Animation active : {}. Le préréglage « Better Lyrics (par défaut) » est le réglage d’usine.",
                self.config.overlay.animation.label()
            ))
            .weak(),
        );

        ui.add_space(10.0);
        ui.strong("Fond");
        ui.separator();
        ui.checkbox(
            &mut self.config.overlay.background,
            "Afficher un fond arrondi derrière les paroles",
        );
        ui.add_enabled(
            self.config.overlay.background,
            egui::Slider::new(&mut self.config.overlay.background_opacity, 0.0..=1.0)
                .text("Opacité du fond"),
        );
        ui.add(
            egui::Slider::new(&mut self.config.overlay.radius, 0.0..=80.0)
                .text("Rayon des coins (px)"),
        );

        ui.add_space(10.0);
        ui.strong("Contour du texte");
        ui.separator();
        ui.checkbox(
            &mut self.config.overlay.outline,
            "Contour pour la lisibilité (clair sur fond sombre, sombre sur fond clair)",
        );
        ui.add_enabled(
            self.config.overlay.outline,
            egui::Slider::new(&mut self.config.overlay.outline_width, 0.5..=6.0)
                .text("Épaisseur du contour"),
        );

        ui.add_space(10.0);
        ui.strong("Éléments affichés");
        ui.separator();
        ui.checkbox(
            &mut self.config.overlay.show_track_info,
            "Titre et artiste en en-tête (styles Karaoké et Défilement)",
        );
        ui.checkbox(
            &mut self.config.overlay.show_credit,
            "Source des paroles et crédit (obligatoire pour Unison)",
        );
        ui.checkbox(
            &mut self.config.overlay.show_instrumental,
            "Points animés pendant les passages instrumentaux",
        );
        ui.checkbox(
            &mut self.config.overlay.show_cover,
            "Pochette dans le panneau latéral",
        );

        ui.add_space(10.0);
        ui.strong("Police et couleurs");
        ui.separator();
        ui.horizontal(|ui| {
            ui.label("Police :");
            ui.add(
                egui::TextEdit::singleline(&mut self.config.overlay.font_family)
                    .hint_text("Vide = police système par défaut")
                    .desired_width(240.0),
            );
        });
        ui.add(
            egui::Slider::new(&mut self.config.overlay.font_size, 12.0..=120.0)
                .text("Taille du texte (px)"),
        );
        ui.add(
            egui::Slider::new(&mut self.config.overlay.line_height, 0.9..=2.0).text("Interligne"),
        );
        ui.label(RichText::new("Les couleurs se règlent dans l’onglet « Couleurs ».").weak());
    }

    fn color_row(ui: &mut egui::Ui, label: &str, value: &mut String) {
        ui.horizontal(|ui| {
            ui.label(label);
            let mut rgba = overlayrics_core::color::Rgba::from_hex(value)
                .unwrap_or(overlayrics_core::color::Rgba::WHITE);
            let mut color = Color32::from_rgba_unmultiplied(rgba.r, rgba.g, rgba.b, 255);
            if ui.color_edit_button_srgba(&mut color).changed() {
                let [r, g, b, _] = color.to_array();
                rgba = overlayrics_core::color::Rgba::opaque(r, g, b);
                *value = rgba.to_hex();
            }
            ui.add(egui::TextEdit::singleline(value).desired_width(90.0));
            let [r, g, b, _] = color.to_array();
            ui.colored_label(Color32::from_rgb(r, g, b), "■ aperçu");
        });
    }

    fn colors_tab(&mut self, ui: &mut egui::Ui) {
        ui.add_space(4.0);
        ui.strong("Mode de couleurs");
        ui.separator();
        ui.radio_value(&mut self.config.colors.mode, ColorMode::Auto, "Automatique : palette extraite de la pochette, contraste garanti (WCAG) sur fond clair ou sombre");
        ui.radio_value(
            &mut self.config.colors.mode,
            ColorMode::Custom,
            "Personnalisé : couleurs choisies manuellement",
        );

        ui.add_space(8.0);
        let pal = &self.snapshot.palette;
        ui.horizontal_wrapped(|ui| {
            for (name, c) in [
                ("Accent", pal.accent),
                ("Chanté", pal.sung),
                ("Non chanté", pal.unsung),
                ("Fond", pal.background),
                ("Chœurs", pal.backing),
            ] {
                ui.colored_label(Color32::from_rgb(c.r, c.g, c.b), "■");
                ui.label(format!("{name} {}", c.to_hex()));
                ui.add_space(10.0);
            }
        });
        ui.label(RichText::new("Aperçu de la palette actuellement appliquée à l’overlay.").weak());

        ui.add_space(10.0);
        ui.strong("Couleurs");
        ui.separator();
        let enabled = self.config.colors.mode == ColorMode::Custom;
        ui.add_enabled_ui(enabled, |ui| {
            Self::color_row(
                ui,
                "Accent (mot chanté, halo, points) :",
                &mut self.config.colors.accent,
            );
            Self::color_row(ui, "Texte chanté :", &mut self.config.colors.sung);
            Self::color_row(ui, "Texte non chanté :", &mut self.config.colors.unsung);
            Self::color_row(ui, "Fond :", &mut self.config.colors.background);
            Self::color_row(
                ui,
                "Chœurs / voix secondaires :",
                &mut self.config.colors.backing,
            );
        });
        if enabled {
            if ui.button("Couleurs par défaut").clicked() {
                self.config.colors = ColorsConfig::default();
            }
        } else {
            ui.label(RichText::new("Le mode automatique dérive les couleurs de la pochette ; le fond reste celui configuré.").weak());
            ui.label(
                RichText::new("Passez en mode personnalisé pour modifier chaque couleur.").weak(),
            );
        }
    }

    fn sources_tab(&mut self, ui: &mut egui::Ui) {
        ui.add_space(4.0);
        ui.strong("Fournisseurs de paroles (ordre de priorité)");
        ui.separator();
        let mut sources = self.config.sources.clone();
        let enabled = sources.enabled();
        let mut changed = false;
        for (idx, id) in enabled.iter().enumerate() {
            ui.horizontal(|ui| {
                let mut on = true;
                if ui.checkbox(&mut on, "").changed() && !on {
                    sources.set_enabled(id, false);
                    changed = true;
                }
                ui.label(RichText::new(format!("{}. {}", idx + 1, provider_label(id))).strong());
                if ui.add_enabled(idx > 0, egui::Button::new("▲")).clicked() {
                    sources.move_source(id, -1);
                    changed = true;
                }
                if ui
                    .add_enabled(idx + 1 < enabled.len(), egui::Button::new("▼"))
                    .clicked()
                {
                    sources.move_source(id, 1);
                    changed = true;
                }
            });
        }
        for id in SOURCE_IDS {
            if !enabled.iter().any(|s| s == id) {
                ui.horizontal(|ui| {
                    let mut on = false;
                    if ui.checkbox(&mut on, "").changed() && on {
                        sources.set_enabled(id, true);
                        changed = true;
                    }
                    ui.label(RichText::new(format!("{} (désactivé)", provider_label(id))).weak());
                });
            }
        }
        if changed {
            self.config.sources = sources;
        }
        ui.label(RichText::new("Ordre : Better Lyrics (TTML syllabique) → Unison → LRCLIB. Le synchronisé mot à mot est préféré, puis le synchronisé ligne, puis le texte brut ; les correspondances sont vérifiées (durée, artiste) pour ne jamais inventer de synchronisation.").weak());
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.label("Clé API Better Lyrics (X-API-Key) :");
            ui.add(
                egui::TextEdit::singleline(&mut self.config.sources.betterlyrics_api_key)
                    .password(true)
                    .desired_width(280.0),
            );
        });
        ui.label(RichText::new("Facultative : les résultats déjà en cache fonctionnent sans clé. Les crédits Unison sont affichés automatiquement.").weak());

        ui.add_space(12.0);
        ui.strong("Recherche manuelle et import");
        ui.separator();
        match &self.snapshot.track {
            Some(t) => {
                ui.label(format!("Morceau en cours : {} — {}", t.title, t.artist));
            }
            None => {
                ui.label(RichText::new("Aucun morceau en cours : lancez une lecture pour chercher ou importer des paroles.").weak());
            }
        }
        if let Some(choice) = &self.snapshot.manual_choice {
            ui.label(RichText::new(format!("Choix mémorisé : {choice}")).weak());
        }
        if let Some(err) = &self.snapshot.lyrics_error {
            ui.colored_label(Color32::from_rgb(235, 160, 120), err);
        }
        ui.horizontal(|ui| {
            let edit = ui.add(
                egui::TextEdit::singleline(&mut self.search_query)
                    .hint_text("Titre — artiste")
                    .desired_width(320.0),
            );
            let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if (ui.button("Rechercher").clicked() || enter) && !self.search_query.trim().is_empty()
            {
                self.send(Command::Search {
                    query: self.search_query.trim().to_string(),
                });
            }
            if self.snapshot.searching {
                ui.spinner();
                ui.label("Recherche…");
            }
        });
        ui.horizontal(|ui| {
            if ui.button("Alternative suivante").clicked() {
                self.send(Command::LyricsNext);
            }
            if ui.button("Pas de paroles pour ce morceau").clicked() {
                self.send(Command::NoLyrics);
            }
            if ui.button("Oublier le choix manuel").clicked() {
                self.send(Command::ClearLyricsOverride);
            }
        });
        ui.horizontal(|ui| {
            ui.label("Importer un fichier .lrc / .ttml :");
            ui.add(
                egui::TextEdit::singleline(&mut self.import_path)
                    .hint_text("/chemin/vers/paroles.lrc")
                    .desired_width(320.0),
            );
            if ui.button("Importer").clicked() && !self.import_path.trim().is_empty() {
                self.send(Command::Import {
                    path: self.import_path.trim().to_string(),
                });
            }
        });

        ui.add_space(8.0);
        if self.snapshot.candidates.is_empty() {
            ui.label(
                RichText::new("Aucun candidat. Lancez une recherche pour comparer les sources.")
                    .weak(),
            );
        }
        let preview_key = self.snapshot.preview.as_ref().map(|p| p.key.clone());
        let mut action: Option<Command> = None;
        for cand in &self.snapshot.candidates {
            let selected = preview_key.as_deref() == Some(cand.key().as_str());
            egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(format!("{} — {}", cand.title, cand.artist)).strong());
                    ui.label(
                        RichText::new(format!("{} · {}", cand.source_label, cand.sync_label()))
                            .weak(),
                    );
                    if let Some(d) = cand.duration_ms {
                        ui.label(
                            RichText::new(format!("{}:{:02}", d / 60_000, (d / 1000) % 60)).weak(),
                        );
                    }
                    ui.label(RichText::new(format!("score {:.0} %", cand.score * 100.0)).weak());
                });
                if !cand.preview.is_empty() {
                    let text: String = cand.preview.lines().take(2).collect::<Vec<_>>().join(" / ");
                    ui.label(RichText::new(text).weak().small());
                }
                ui.horizontal(|ui| {
                    if ui.selectable_label(selected, "Aperçu").clicked() {
                        action = Some(Command::PreviewCandidate {
                            candidate: Box::new(cand.clone()),
                        });
                    }
                    if ui.button("Choisir").clicked() {
                        action = Some(Command::Choose {
                            candidate: Box::new(cand.clone()),
                        });
                    }
                });
                if selected {
                    if let Some(p) = &self.snapshot.preview {
                        if let Some(e) = &p.error {
                            ui.colored_label(
                                Color32::from_rgb(235, 160, 120),
                                format!("Aperçu impossible : {e}"),
                            );
                        } else {
                            ui.separator();
                            ui.label(RichText::new(&p.text).monospace());
                        }
                    }
                }
            });
            ui.add_space(4.0);
        }
        if let Some(cmd) = action {
            self.send(cmd);
        }
    }

    fn shortcuts_tab(&mut self, ui: &mut egui::Ui) {
        ui.add_space(4.0);
        ui.strong("Raccourcis globaux (portail XDG GlobalShortcuts de KDE Plasma 6)");
        ui.separator();
        ui.checkbox(
            &mut self.config.shortcuts.enabled,
            "Activer les raccourcis globaux",
        );
        ui.label(RichText::new("Format des raccourcis : spécification XDG, ex. LOGO+SHIFT+F9 (LOGO = touche Super). KDE peut demander une confirmation lors de la première liaison ; les raccourcis restent modifiables dans les réglages système KDE.").weak());
        ui.label(RichText::new("Modifie un déclencheur puis appuie sur Entrée (ou clique ailleurs) : la nouvelle combinaison est liée une seule fois.").weak());
        ui.add_space(6.0);
        for id in SHORTCUT_IDS {
            ui.horizontal(|ui| {
                ui.label(format!("{} :", ShortcutsConfig::description(id)));
                let mut trigger = self
                    .trigger_drafts
                    .get(id)
                    .cloned()
                    .unwrap_or_else(|| self.config.shortcuts.trigger(id).to_string());
                let response =
                    ui.add(egui::TextEdit::singleline(&mut trigger).desired_width(180.0));
                if response.changed() {
                    self.trigger_drafts.insert(id.to_string(), trigger.clone());
                }
                if response.lost_focus() {
                    // Apply once the field is left, so a rebind is requested
                    // once per edit instead of once per typed character.
                    let new_trigger = self
                        .trigger_drafts
                        .remove(id)
                        .unwrap_or_else(|| self.config.shortcuts.trigger(id).to_string());
                    if new_trigger.trim() != self.config.shortcuts.trigger(id) {
                        self.config.shortcuts.set_trigger(id, new_trigger.trim());
                    }
                }
                if let Some(status) = self.snapshot.shortcuts.iter().find(|s| s.id == id) {
                    if status.bound {
                        ui.colored_label(
                            Color32::from_rgb(130, 210, 140),
                            format!("lié : {}", status.trigger),
                        );
                    } else if let Some(err) = &status.error {
                        ui.colored_label(Color32::from_rgb(235, 160, 120), err);
                    } else if !self.config.shortcuts.enabled {
                        ui.label(RichText::new("désactivé").weak());
                    } else {
                        ui.label(RichText::new("non lié").weak());
                    }
                }
            });
        }
        if self.snapshot.shortcuts.iter().all(|s| !s.bound) {
            if let Some(status) = self.snapshot.shortcuts.first() {
                if let Some(err) = &status.error {
                    ui.add_space(6.0);
                    ui.colored_label(
                        Color32::from_rgb(235, 160, 120),
                        format!("Raccourcis indisponibles : {err}"),
                    );
                }
            }
        }
    }

    fn updates_tab(&mut self, ui: &mut egui::Ui) {
        ui.add_space(4.0);
        ui.strong("Mises à jour");
        ui.separator();
        ui.checkbox(
            &mut self.config.update.auto,
            "Rechercher les nouvelles versions automatiquement",
        );
        ui.label(RichText::new("La vérification a lieu au démarrage et toutes les 6 heures environ : elle interroge les versions publiées sur GitHub (Matheotaku4/Overlayrics). Rien n'est installé sans ton accord : une version disponible est signalée ici, puis tu choisis « Installer ».").weak());
        ui.add_space(10.0);
        let u = self.snapshot.update.clone();
        egui::Grid::new("update_grid")
            .num_columns(2)
            .spacing([16.0, 4.0])
            .show(ui, |ui| {
                ui.label("Version installée");
                ui.label(&u.current_version);
                ui.end_row();
                ui.label("Dernière version publiée");
                ui.label(u.latest_version.as_deref().unwrap_or("inconnue"));
                ui.end_row();
                ui.label("Dernière vérification");
                ui.label(match u.last_check_unix {
                    Some(t) => format_age(update::now_unix().saturating_sub(t)),
                    None => "jamais".to_string(),
                });
                ui.end_row();
            });
        ui.add_space(8.0);
        if let Some(msg) = &u.message {
            let color = if u.available || u.restart_required {
                Color32::from_rgb(130, 210, 140)
            } else {
                ui.visuals().text_color()
            };
            ui.colored_label(color, msg);
        }
        ui.horizontal(|ui| {
            let busy = u.busy;
            if ui
                .add_enabled(!busy, egui::Button::new("Vérifier maintenant"))
                .clicked()
            {
                self.send(Command::CheckUpdate);
            }
            if ui
                .add_enabled(
                    !busy && u.available && !u.restart_required,
                    egui::Button::new("Installer la mise à jour"),
                )
                .clicked()
            {
                self.send(Command::InstallUpdate);
            }
            if ui
                .add_enabled(
                    u.restart_required,
                    egui::Button::new("Redémarrer Overlayrics"),
                )
                .clicked()
            {
                self.send(Command::Restart);
            }
            if busy {
                ui.spinner();
            }
        });
        ui.label(RichText::new("L'installation télécharge l'archive x86_64-linux de la version publiée, vérifie son empreinte SHA-256, puis remplace le fichier exécutable courant. Le démon redémarre ensuite pour utiliser la nouvelle version.").weak());
        if let Some(url) = &u.release_url {
            ui.hyperlink_to("Page de la version sur GitHub", url);
        }
        if let Some(notes) = &u.notes {
            if !notes.is_empty() {
                ui.add_space(10.0);
                ui.strong("Notes de version");
                ui.separator();
                ui.label(notes);
            }
        }
    }

    fn cache_tab(&mut self, ui: &mut egui::Ui) {
        ui.add_space(4.0);
        ui.strong("Cache");
        ui.separator();
        let c = &self.snapshot.cache;
        ui.label(format!("Paroles en cache : {} fichiers", c.lyrics_files));
        ui.label(format!("Pochettes en cache : {} fichiers", c.covers));
        ui.label(format!(
            "Taille totale : {:.1} Mio",
            c.bytes as f64 / (1024.0 * 1024.0)
        ));
        if ui.button("Vider le cache des paroles").clicked() {
            self.send(Command::ClearCache);
        }
        ui.label(RichText::new("Le cache contient aussi les choix manuels et les décalages par morceau ; ils sont conservés.").weak());

        ui.add_space(12.0);
        ui.strong("Diagnostic");
        ui.separator();
        egui::Grid::new("diag_grid")
            .num_columns(2)
            .spacing([16.0, 4.0])
            .show(ui, |ui| {
                ui.label("Version");
                ui.label(env!("CARGO_PKG_VERSION"));
                ui.end_row();
                ui.label("GPU");
                ui.label(
                    self.snapshot
                        .gpu
                        .clone()
                        .unwrap_or_else(|| "non initialisé".into()),
                );
                ui.end_row();
                ui.label("Overlay");
                ui.label(if self.snapshot.visible {
                    "visible"
                } else {
                    "masqué"
                });
                ui.end_row();
                ui.label("Mode édition");
                ui.label(if self.snapshot.edit_mode {
                    "actif"
                } else {
                    "inactif"
                });
                ui.end_row();
                ui.label("Lancement au démarrage");
                ui.label(if self.snapshot.autostart_installed {
                    "installé"
                } else {
                    "non installé"
                });
                ui.end_row();
                ui.label("Statut");
                ui.label(if self.snapshot.playing {
                    "lecture"
                } else if self.snapshot.track.is_some() {
                    "pause"
                } else {
                    "arrêt"
                });
                ui.end_row();
                ui.label("Position");
                ui.label(format!(
                    "{}:{:02}",
                    self.snapshot.position_ms / 60_000,
                    (self.snapshot.position_ms / 1000) % 60
                ));
                ui.end_row();
                if let Some(err) = &self.snapshot.overlay_error {
                    ui.label("Alerte");
                    ui.colored_label(Color32::from_rgb(235, 160, 120), err);
                    ui.end_row();
                }
            });

        ui.add_space(10.0);
        ui.strong("Lecteurs détectés");
        ui.separator();
        if self.snapshot.players.is_empty() {
            ui.label(RichText::new("Aucun lecteur MPRIS ou Bluetooth détecté.").weak());
        }
        for p in &self.snapshot.players {
            ui.label(format!(
                "{} {} [{}] · {}{}{}",
                if p.selected { "●" } else { "○" },
                p.name,
                p.bus,
                p.status,
                if p.is_playing { " · lecture" } else { "" },
                if p.is_preferred { " · préféré" } else { "" }
            ));
        }
    }
}

impl eframe::App for SettingsApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.poll();
        self.header(ui);
        egui::CentralPanel::default().show(ui, |ui| {
            self.tabs(ui);
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    match self.tab {
                        Tab::General => self.general_tab(ui),
                        Tab::Appearance => self.appearance_tab(ui),
                        Tab::Colors => self.colors_tab(ui),
                        Tab::Sources => self.sources_tab(ui),
                        Tab::Shortcuts => self.shortcuts_tab(ui),
                        Tab::Updates => self.updates_tab(ui),
                        Tab::Cache => self.cache_tab(ui),
                    }
                    ui.add_space(16.0);
                });
        });
        self.flush_config();
    }
}
