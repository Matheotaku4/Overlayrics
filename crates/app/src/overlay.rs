//! Wayland layer-shell overlay (KWin Plasma 6): a transparent, click-through,
//! keyboard-focus-free surface on the `overlay` layer. GPU rendering goes
//! through `overlayrics-render` and is presented via `wl_shm`.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{anyhow, Context, Result};
use calloop::channel::Sender as CalloopSender;
use calloop::timer::{TimeoutAction, Timer};
use calloop::{EventLoop, LoopHandle, RegistrationToken};
use overlayrics_core::config::{Config, PositionPreset};
use overlayrics_render::{FrameRequest, Renderer};
use smithay_client_toolkit::compositor::{CompositorHandler, CompositorState, FrameCallbackData};
use smithay_client_toolkit::output::{OutputHandler, OutputState};
use smithay_client_toolkit::registry::{ProvidesRegistryState, RegistryState};
use smithay_client_toolkit::registry_handlers;
use smithay_client_toolkit::seat::pointer::{PointerEvent, PointerEventKind, PointerHandler};
use smithay_client_toolkit::seat::{Capability, SeatHandler, SeatState};
use smithay_client_toolkit::shell::wlr_layer::{
    Anchor, KeyboardInteractivity, Layer, LayerShell, LayerShellHandler, LayerSurface,
    LayerSurfaceConfigure,
};
use smithay_client_toolkit::shell::WaylandSurface;
use smithay_client_toolkit::shm::slot::SlotPool;
use smithay_client_toolkit::shm::{Shm, ShmHandler};
use smithay_client_toolkit::{delegate_dispatch2, delegate_registry};
use wayland_client::globals::registry_queue_init;
use wayland_client::protocol::{
    wl_keyboard, wl_output, wl_pointer, wl_region, wl_seat, wl_shm, wl_surface,
};
use wayland_client::{Connection, Dispatch, QueueHandle, WEnum};
use wayland_protocols::wp::relative_pointer::zv1::client::{
    zwp_relative_pointer_manager_v1, zwp_relative_pointer_v1,
};

use crate::daemon::{AppEvent, Daemon};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DragMode {
    Move,
    Resize,
}

#[derive(Clone, Copy, Debug)]
struct Drag {
    mode: DragMode,
    /// Pointer position (surface-local) at press time.
    start: (f64, f64),
    /// Last pointer position seen while dragging (fallback for moves).
    pending: (f64, f64),
    orig_x: i32,
    orig_y: i32,
    orig_w: u32,
    orig_h: u32,
    /// True when relative motion events drive a move drag.
    use_relative: bool,
    acc_dx: f64,
    acc_dy: f64,
}

/// Integer buffer scale for wl_shm buffers. The surface size is expressed in
/// logical pixels, so the buffer must be `logical × scale` with `scale` an
/// integer (fractional output scales round to the nearest integer).
fn integer_scale(scale: f32) -> f32 {
    scale.round().clamp(1.0, 4.0)
}

/// Calloop event-loop data: Wayland protocol state, renderer and the daemon.
pub struct OverlayState {
    pub daemon: Daemon,
    pub exit: bool,
    pub tx: CalloopSender<AppEvent>,
    loop_handle: Option<LoopHandle<'static, OverlayState>>,
    timer_token: Option<RegistrationToken>,

    // Wayland (all optional: the daemon keeps serving IPC without a display).
    registry_state: Option<RegistryState>,
    output_state: Option<OutputState>,
    seat_state: Option<SeatState>,
    seat: Option<wl_seat::WlSeat>,
    compositor: Option<CompositorState>,
    layer_shell: Option<LayerShell>,
    shm: Option<Shm>,
    qh: Option<QueueHandle<OverlayState>>,
    layer: Option<LayerSurface>,
    pool: Option<SlotPool>,
    output: Option<wl_output::WlOutput>,
    pointer: Option<wl_pointer::WlPointer>,
    keyboard: Option<wl_keyboard::WlKeyboard>,
    relative_manager: Option<zwp_relative_pointer_manager_v1::ZwpRelativePointerManagerV1>,
    relative_pointer: Option<zwp_relative_pointer_v1::ZwpRelativePointerV1>,
    /// Logical surface size.
    lw: u32,
    lh: u32,
    /// Logical top-left position on the output.
    pos_x: i32,
    pos_y: i32,
    scale: f32,
    configured: bool,
    input_full: bool,
    frame_pending: Arc<AtomicBool>,
    drag: Option<Drag>,

    // Rendering.
    renderer: Option<Renderer>,
    gpu_attempted: bool,
    cover_uploaded: u64,
    cover_cleared: bool,
    last_draw_error: Option<String>,
}

impl OverlayState {
    pub(crate) fn new(daemon: Daemon, tx: CalloopSender<AppEvent>) -> Self {
        Self {
            daemon,
            exit: false,
            tx,
            loop_handle: None,
            timer_token: None,
            registry_state: None,
            output_state: None,
            seat_state: None,
            seat: None,
            compositor: None,
            layer_shell: None,
            shm: None,
            qh: None,
            layer: None,
            pool: None,
            output: None,
            pointer: None,
            keyboard: None,
            relative_manager: None,
            relative_pointer: None,
            lw: 0,
            lh: 0,
            pos_x: 0,
            pos_y: 0,
            scale: 1.0,
            configured: false,
            input_full: false,
            frame_pending: Arc::new(AtomicBool::new(false)),
            drag: None,
            renderer: None,
            gpu_attempted: false,
            cover_uploaded: 0,
            cover_cleared: false,
            last_draw_error: None,
        }
    }

    /// Insert the Wayland source into the calloop loop if connected.
    pub(crate) fn install_wayland(
        &mut self,
        event_loop: &mut EventLoop<'static, OverlayState>,
    ) -> Result<()> {
        let conn = match Connection::connect_to_env() {
            Ok(c) => c,
            Err(e) => {
                let msg = format!("session Wayland indisponible : {e}");
                tracing::warn!("{msg}");
                self.daemon.overlay_error = Some(msg);
                return Ok(());
            }
        };
        let (globals, event_queue) =
            registry_queue_init(&conn).context("énumération des globals Wayland impossible")?;
        let qh = event_queue.handle();
        let compositor = match CompositorState::bind(&globals, &qh) {
            Ok(c) => c,
            Err(e) => {
                let msg = format!("wl_compositor indisponible : {e}");
                tracing::warn!("{msg}");
                self.daemon.overlay_error = Some(msg);
                return Ok(());
            }
        };
        let layer_shell = match LayerShell::bind(&globals, &qh) {
            Ok(l) => l,
            Err(e) => {
                let msg = format!("wlr-layer-shell indisponible (KWin Plasma 6 requis) : {e}");
                tracing::warn!("{msg}");
                self.daemon.overlay_error = Some(msg);
                return Ok(());
            }
        };
        let shm = match Shm::bind(&globals, &qh) {
            Ok(s) => s,
            Err(e) => {
                let msg = format!("wl_shm indisponible : {e}");
                tracing::warn!("{msg}");
                self.daemon.overlay_error = Some(msg);
                return Ok(());
            }
        };
        // Relative pointer: needed to drag the overlay smoothly, because moving
        // the surface changes the pointer's surface-local coordinates. KWin
        // (Plasma 6) exposes this protocol; without it, a move is applied once
        // on button release.
        match globals.bind::<zwp_relative_pointer_manager_v1::ZwpRelativePointerManagerV1, _, _>(
            &qh,
            1..=1,
            (),
        ) {
            Ok(mgr) => {
                self.relative_manager = Some(mgr);
                tracing::info!("protocole relative-pointer disponible");
            }
            Err(e) => tracing::warn!(
                "relative-pointer indisponible ({e}) : déplacement appliqué au relâchement"
            ),
        }
        self.registry_state = Some(RegistryState::new(&globals));
        self.output_state = Some(OutputState::new(&globals, &qh));
        self.seat_state = Some(SeatState::new(&globals, &qh));
        self.compositor = Some(compositor);
        self.layer_shell = Some(layer_shell);
        self.shm = Some(shm);
        self.qh = Some(qh);
        use smithay_client_toolkit::reexports::calloop_wayland_source::WaylandSource;
        WaylandSource::new(conn, event_queue)
            .insert(event_loop.handle())
            .context("insertion de la source Wayland impossible")?;
        tracing::info!("Wayland connecté (layer-shell disponible)");
        Ok(())
    }

    // ------------------------------------------------------------------
    // Output helpers
    // ------------------------------------------------------------------

    fn output_info(
        &self,
        output: &wl_output::WlOutput,
    ) -> Option<smithay_client_toolkit::output::OutputInfo> {
        self.output_state.as_ref()?.info(output)
    }

    /// Pick the output matching `general.output` (name, description or model),
    /// else the first output.
    fn pick_output(&self) -> Option<wl_output::WlOutput> {
        let state = self.output_state.as_ref()?;
        let want = self.daemon.cfg.general.output.trim();
        let mut first = None;
        for out in state.outputs() {
            if first.is_none() {
                first = Some(out.clone());
            }
            if want.is_empty() {
                continue;
            }
            if let Some(info) = state.info(&out) {
                let name_match = info.name.as_deref().map(|n| n == want).unwrap_or(false);
                let desc_match = info
                    .description
                    .as_deref()
                    .map(|d| d == want)
                    .unwrap_or(false);
                let model_match = info.model == want;
                if name_match || desc_match || model_match {
                    return Some(out);
                }
            }
        }
        first
    }

    /// Logical size and scale factor of the output (fallbacks: 1920x1080 @1).
    fn output_geometry(&self) -> (i32, i32, f32) {
        if let Some(out) = &self.output {
            if let Some(info) = self.output_info(out) {
                let (w, h) = info.logical_size.unwrap_or((1920, 1080));
                let scale = (info.scale_factor as f32).clamp(1.0, 4.0);
                return (w.max(1), h.max(1), scale);
            }
        }
        (1920, 1080, 1.0)
    }

    // ------------------------------------------------------------------
    // Layer surface lifecycle
    // ------------------------------------------------------------------

    fn destroy_layer(&mut self) {
        self.layer = None;
        self.pool = None;
        self.output = None;
        self.configured = false;
        self.end_drag();
        self.frame_pending.store(false, Ordering::SeqCst);
    }

    fn set_input_region(&self, full: bool) {
        let (Some(layer), Some(qh), Some(compositor)) = (&self.layer, &self.qh, &self.compositor)
        else {
            return;
        };
        let surface = layer.wl_surface();
        if full {
            surface.set_input_region(None);
        } else {
            let region = compositor.wl_compositor().create_region(qh, ());
            surface.set_input_region(Some(&region));
            region.destroy();
        }
    }

    fn create_layer(&mut self) -> Result<()> {
        let (Some(compositor), Some(layer_shell), Some(shm), Some(qh)) =
            (&self.compositor, &self.layer_shell, &self.shm, &self.qh)
        else {
            return Err(anyhow!("Wayland non connecté"));
        };
        let cfg = self.daemon.cfg.clone();
        let output = self.pick_output();
        let (sw, sh, scale) = {
            // Geometry from the chosen output.
            let mut geo = (1920, 1080, 1.0);
            if let Some(out) = &output {
                if let Some(info) = self.output_info(out) {
                    let (w, h) = info.logical_size.unwrap_or((1920, 1080));
                    geo = (
                        w.max(1),
                        h.max(1),
                        (info.scale_factor as f32).clamp(1.0, 4.0),
                    );
                }
            }
            geo
        };
        let (w, h) = cfg.overlay.size_for(cfg.general.style);
        let (x, y) = cfg.overlay.resolve_xy(sw, sh, w as i32, h as i32);
        let surface = compositor.create_surface(qh);
        let layer = layer_shell.create_layer_surface(
            qh,
            surface,
            Layer::Overlay,
            Some("overlayrics"),
            output.as_ref(),
        );
        layer.set_anchor(Anchor::TOP | Anchor::LEFT);
        layer.set_exclusive_zone(-1);
        layer.set_size(w, h);
        layer.set_margin(y, 0, 0, x);
        layer.set_keyboard_interactivity(if self.daemon.edit_mode {
            KeyboardInteractivity::Exclusive
        } else {
            KeyboardInteractivity::None
        });
        self.layer = Some(layer);
        self.output = output;
        self.lw = w;
        self.lh = h;
        self.pos_x = x;
        self.pos_y = y;
        self.scale = scale;
        self.configured = false;
        self.input_full = self.daemon.edit_mode;
        self.set_input_region(self.input_full);
        if let Some(layer) = &self.layer {
            layer
                .wl_surface()
                .set_buffer_scale(integer_scale(scale) as i32);
            layer.commit();
        }
        let bytes = (w as usize)
            .saturating_mul(h as usize)
            .saturating_mul(4)
            .max(4096);
        self.pool = Some(SlotPool::new(bytes, shm).context("création du pool wl_shm impossible")?);
        tracing::info!(width = w, height = h, x, y, scale, "calque overlay créé");
        Ok(())
    }

    /// Push configuration changes (position, size, edit props, output) to the
    /// live layer surface. Cheap no-op when nothing changed.
    fn apply_config(&mut self) {
        let cfg = self.daemon.cfg.clone();
        // Output changed?
        let want_output = self.pick_output();
        let output_changed = match (&want_output, &self.output) {
            (Some(a), Some(b)) => a != b,
            (None, None) => false,
            _ => true,
        };
        if output_changed {
            self.destroy_layer();
            return;
        }
        let (Some(layer), Some(qh)) = (self.layer.clone(), self.qh.clone()) else {
            return;
        };
        let (sw, sh, scale) = self.output_geometry();
        let (w, h) = cfg.overlay.size_for(cfg.general.style);
        let (x, y) = cfg.overlay.resolve_xy(sw, sh, w as i32, h as i32);
        let mut changed = false;
        if (self.lw, self.lh) != (w, h) {
            layer.set_size(w, h);
            self.lw = w;
            self.lh = h;
            changed = true;
        }
        if (self.pos_x, self.pos_y) != (x, y) {
            layer.set_margin(y, 0, 0, x);
            self.pos_x = x;
            self.pos_y = y;
            changed = true;
        }
        let edit = self.daemon.edit_mode;
        if self.input_full != edit {
            layer.set_keyboard_interactivity(if edit {
                KeyboardInteractivity::Exclusive
            } else {
                KeyboardInteractivity::None
            });
            self.input_full = edit;
            self.set_input_region(edit);
            if edit {
                // Make sure a keyboard object exists to catch Escape.
                self.ensure_keyboard();
            } else {
                // Leaving edit mode: drop any drag and its relative pointer.
                self.end_drag();
            }
            changed = true;
        }
        if (self.scale - scale).abs() > 0.01 {
            self.scale = scale;
            layer
                .wl_surface()
                .set_buffer_scale(integer_scale(scale) as i32);
            changed = true;
        }
        if changed {
            layer.commit();
            let _ = qh;
        }
    }

    fn ensure_keyboard(&mut self) {
        if self.keyboard.is_some() {
            return;
        }
        // The seat is captured in `new_seat` / `new_capability`.
        let Some(qh) = self.qh.clone() else { return };
        let Some(seat) = self.seat.clone() else {
            return;
        };
        self.keyboard = Some(seat.get_keyboard(&qh, ()));
    }

    /// Startup: apply visibility and push the first snapshot to subscribers.
    pub fn initial_sync(&mut self) {
        self.sync_ui();
        self.daemon.broadcast();
    }

    fn sync_ui(&mut self) {
        let effective = self.daemon.effective_visible();
        self.daemon.visible = effective;
        if self.qh.is_none() {
            return;
        }
        if !effective {
            if self.layer.is_some() {
                self.destroy_layer();
                tracing::debug!("overlay masqué");
            }
            return;
        }
        if self.layer.is_none() {
            if let Err(e) = self.create_layer() {
                let msg = format!("{e:#}");
                tracing::error!("création du calque impossible : {msg}");
                self.daemon.overlay_error = Some(msg);
                return;
            }
        } else {
            self.apply_config();
            if self.layer.is_none() {
                // Recreate on the new output.
                if let Err(e) = self.create_layer() {
                    self.daemon.overlay_error = Some(format!("{e:#}"));
                    return;
                }
            }
        }
        self.ensure_renderer();
        if self.daemon.edit_mode {
            self.ensure_keyboard();
        }
        self.upload_cover();
        self.draw();
        self.arm_timer_if_animating();
    }

    fn ensure_renderer(&mut self) {
        if self.renderer.is_some() || self.gpu_attempted {
            return;
        }
        self.gpu_attempted = true;
        match Renderer::new() {
            Ok(r) => {
                self.daemon.gpu = Some(r.gpu_name().to_string());
                tracing::info!("rendu GPU prêt : {}", r.gpu_name());
                self.renderer = Some(r);
            }
            Err(e) => {
                let msg = format!("rendu GPU indisponible : {e:#}");
                tracing::error!("{msg}");
                self.daemon.overlay_error = Some(msg);
            }
        }
    }

    fn upload_cover(&mut self) {
        let Some(renderer) = self.renderer.as_mut() else {
            return;
        };
        if self.daemon.cover_generation != self.cover_uploaded {
            renderer.set_cover(self.daemon.cover_image.as_deref());
            self.cover_uploaded = self.daemon.cover_generation;
            self.cover_cleared = self.daemon.cover_image.is_none();
        } else if self.daemon.cover_image.is_none() && !self.cover_cleared {
            renderer.set_cover(None);
            self.cover_cleared = true;
        }
    }

    // ------------------------------------------------------------------
    // Frame loop & presentation
    // ------------------------------------------------------------------

    pub fn set_loop_handle(&mut self, handle: LoopHandle<'static, OverlayState>) {
        self.loop_handle = Some(handle);
    }

    fn arm_timer_if_animating(&mut self) {
        if !self.daemon.visible || !self.daemon.playing || self.layer.is_none() || !self.configured
        {
            return;
        }
        if self.timer_token.is_some() {
            return;
        }
        let Some(handle) = self.loop_handle.clone() else {
            return;
        };
        let fps = self.daemon.cfg.general.fps_limit.clamp(5, 144);
        let interval = Duration::from_micros(1_000_000 / fps as u64);
        // One-shot timer: it is only armed while the overlay is visible and
        // playing, so an idle or hidden overlay consumes no timer wakeups.
        match handle.insert_source(
            Timer::from_duration(interval),
            |_deadline, _meta, state: &mut OverlayState| state.on_tick(),
        ) {
            Ok(token) => self.timer_token = Some(token),
            Err(e) => tracing::warn!("armement du minuteur d’animation impossible : {e}"),
        }
    }

    /// Animation tick: draw one frame while playing, then re-arm.
    pub fn on_tick(&mut self) -> TimeoutAction {
        self.timer_token = None;
        if self.daemon.visible && self.daemon.playing && self.layer.is_some() {
            if !self.frame_pending.load(Ordering::SeqCst) {
                self.draw();
            }
            self.arm_timer_if_animating();
        }
        TimeoutAction::Drop
    }

    fn draw(&mut self) {
        if !self.configured || self.layer.is_none() || self.pool.is_none() {
            return;
        }
        let Some(renderer) = self.renderer.as_mut() else {
            return;
        };
        let cfg = self.daemon.cfg.clone();
        // Render at the integer buffer scale that is also sent to the
        // compositor (`set_buffer_scale`), so buffer size, surface size and
        // font metrics always agree, including on fractional scaling.
        let scale = integer_scale(self.scale);
        let (lw, lh) = (self.lw.max(1), self.lh.max(1));
        let pw = ((lw as f32) * scale).round().max(1.0) as u32;
        let ph = ((lh as f32) * scale).round().max(1.0) as u32;

        let time_ms = self.daemon.lyric_time_ms();
        let mut req = FrameRequest::new(pw, ph, scale, cfg.general.style, self.daemon.palette);
        req.font_family = cfg.overlay.font_family.clone();
        req.font_size = cfg.overlay.font_size;
        req.line_height = cfg.overlay.line_height;
        req.background = cfg.overlay.background;
        req.background_opacity = cfg.overlay.background_opacity;
        req.radius = cfg.overlay.radius;
        req.outline = cfg.overlay.outline;
        req.outline_width = cfg.overlay.outline_width;
        req.opacity = cfg.overlay.opacity;
        req.show_cover = cfg.overlay.show_cover;
        req.show_credit = cfg.overlay.show_credit;
        req.show_instrumental = cfg.overlay.show_instrumental;
        req.show_track_info = cfg.overlay.show_track_info;
        req.instrumental_gap_ms = cfg.general.instrumental_gap_ms;
        req.track = self.daemon.track.as_ref();
        req.lyrics = self.daemon.lyrics.as_ref();
        req.time_ms = time_ms;
        req.track_duration_ms = self
            .daemon
            .clock
            .duration_ms()
            .or_else(|| self.daemon.track.as_ref().and_then(|t| t.duration_ms));
        req.playing = self.daemon.playing;
        req.fetching = self.daemon.fetching;
        req.lyrics_error = self.daemon.lyrics_error.as_deref();
        req.no_lyrics = self.daemon.no_lyrics;
        req.has_cover = self.daemon.cover_image.is_some();
        req.credit = self.daemon.lyrics.as_ref().and_then(|d| d.credit.as_ref());
        req.edit_mode = self.daemon.edit_mode;
        req.paused = self.daemon.track.is_some() && !self.daemon.playing;

        let pixels = match renderer.render(&req) {
            Ok(p) => p,
            Err(e) => {
                let msg = format!("rendu impossible : {e:#}");
                if self.last_draw_error.as_deref() != Some(msg.as_str()) {
                    tracing::error!("{msg}");
                    self.last_draw_error = Some(msg.clone());
                }
                self.daemon.overlay_error = Some(msg);
                return;
            }
        };
        if self.last_draw_error.is_some() {
            self.last_draw_error = None;
        }
        self.daemon.overlay_error = None;
        self.present(&pixels, pw, ph);
    }

    fn present(&mut self, pixels: &[u8], pw: u32, ph: u32) {
        let Some(layer) = &self.layer else { return };
        let Some(qh) = &self.qh else { return };
        let surface = layer.wl_surface().clone();
        let stride = (pw as i32) * 4;
        let Some(pool) = self.pool.as_mut() else {
            return;
        };
        if pool
            .create_buffer(pw as i32, ph as i32, stride, wl_shm::Format::Argb8888)
            .is_err()
        {
            let need = (pw as usize).saturating_mul(ph as usize).saturating_mul(4);
            if let Err(e) = pool.resize(need) {
                self.daemon.overlay_error =
                    Some(format!("redimensionnement du pool wl_shm impossible : {e}"));
                return;
            }
        }
        let (buffer, canvas) =
            match pool.create_buffer(pw as i32, ph as i32, stride, wl_shm::Format::Argb8888) {
                Ok(v) => v,
                Err(e) => {
                    self.daemon.overlay_error =
                        Some(format!("création du tampon wl_shm impossible : {e}"));
                    return;
                }
            };
        // The renderer outputs premultiplied RGBA; wl_shm Argb8888 expects
        // premultiplied BGRA in little-endian memory layout.
        for (dst, src) in canvas
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(pixels.as_chunks::<4>().0)
        {
            dst[0] = src[2];
            dst[1] = src[1];
            dst[2] = src[0];
            dst[3] = src[3];
        }
        surface.damage_buffer(0, 0, pw as i32, ph as i32);
        surface.set_buffer_scale(integer_scale(self.scale) as i32);
        self.frame_pending.store(true, Ordering::SeqCst);
        surface.frame(qh, FrameCallbackData(surface.clone()));
        if let Err(e) = buffer.attach_to(&surface) {
            self.daemon.overlay_error = Some(format!("attachement du tampon impossible : {e}"));
            self.frame_pending.store(false, Ordering::SeqCst);
            return;
        }
        if let Some(layer) = &self.layer {
            layer.commit();
        }
    }

    // ------------------------------------------------------------------
    // Event loop entry points
    // ------------------------------------------------------------------

    pub fn handle_app_event(&mut self, event: AppEvent) {
        let mut broadcast = true;
        match event {
            AppEvent::Ipc { request, responder } => {
                let id = request.id;
                let is_quit = matches!(request.command, overlayrics_core::protocol::Command::Quit);
                // Read-only commands do not push a broadcast: a new subscriber
                // receives its first snapshot through the reply (no duplicate).
                let quiet = matches!(
                    request.command,
                    overlayrics_core::protocol::Command::Status
                        | overlayrics_core::protocol::Command::Subscribe
                        | overlayrics_core::protocol::Command::Ping
                        | overlayrics_core::protocol::Command::Diagnostics
                        | overlayrics_core::protocol::Command::Players
                );
                let mut reply = self.daemon.handle_command(request.command);
                reply.id = id;
                self.sync_ui();
                // Reply with the fresh snapshot so clients see the effect immediately.
                if reply.state.is_none() && is_quit {
                    reply.state = Some(Box::new(self.daemon.snapshot()));
                }
                if !quiet {
                    self.daemon.broadcast();
                }
                let _ = responder.send(reply);
                broadcast = false;
                if is_quit || self.daemon.quit_requested {
                    self.exit = true;
                }
            }
            AppEvent::Command(command) => {
                let is_quit = matches!(command, overlayrics_core::protocol::Command::Quit);
                let _ = self.daemon.handle_command(command);
                self.sync_ui();
                if is_quit || self.daemon.quit_requested {
                    self.exit = true;
                }
            }
            AppEvent::Media(snapshot) => {
                let changed = self.daemon.handle_media(snapshot);
                if changed {
                    self.sync_ui();
                } else if self.daemon.visible && self.daemon.playing {
                    // Position resync does not need a redraw or a broadcast.
                    broadcast = false;
                } else {
                    broadcast = false;
                }
            }
            AppEvent::FetchDone {
                generation,
                key,
                result,
                candidates,
            } => {
                self.daemon
                    .handle_fetch_done(generation, key, result, candidates);
                self.sync_ui();
            }
            AppEvent::CoverDone {
                key,
                image,
                palette,
            } => {
                self.daemon.handle_cover_done(key, image, palette);
                self.upload_cover();
                if self.daemon.visible {
                    self.draw();
                }
            }
            AppEvent::SearchDone {
                generation,
                candidates,
            } => {
                self.daemon.handle_search_done(generation, candidates);
            }
            AppEvent::PreviewDone { key, result } => {
                self.daemon.handle_preview_done(key, result);
            }
            AppEvent::ShortcutsUpdated(list) => {
                self.daemon.shortcuts = list;
            }
            AppEvent::EditExit => {
                // The keyboard handler already cleared `edit_mode`; always re-sync
                // so the surface leaves keyboard interactivity and restores the
                // empty input region (clicks pass through again).
                self.daemon.edit_mode = false;
                self.sync_ui();
            }
            AppEvent::EditConfig(cfg) => {
                self.daemon.apply_edit_config(*cfg);
                self.sync_ui();
            }
            AppEvent::AutoUpdateCheck => {
                self.daemon.maybe_auto_check();
                if !self.daemon.update.busy {
                    broadcast = false;
                }
            }
            AppEvent::Update(ev) => {
                self.daemon.on_update_event(ev);
            }
        }
        if broadcast {
            self.daemon.broadcast();
        }
    }

    // ------------------------------------------------------------------
    // Edit mode pointer / keyboard handling
    // ------------------------------------------------------------------

    fn push_cfg_edit(&self, cfg: Config) {
        let _ = self.tx.send(AppEvent::EditConfig(Box::new(cfg)));
    }

    /// End the current drag (if any). The relative pointer object stays alive
    /// for the whole session; its events are only used during a move drag.
    fn end_drag(&mut self) {
        self.drag = None;
    }

    /// Create the relative pointer object once for the seat pointer, so the
    /// very first motion events of a drag are already captured.
    fn ensure_relative_pointer(&mut self, qh: &QueueHandle<Self>) {
        if self.relative_pointer.is_some() {
            return;
        }
        let (Some(mgr), Some(pointer)) = (self.relative_manager.clone(), self.pointer.clone())
        else {
            return;
        };
        self.relative_pointer = Some(mgr.get_relative_pointer(&pointer, qh, ()));
        tracing::info!("objet relative-pointer créé");
    }

    /// Start a left-button drag. Moving a layer surface changes the pointer's
    /// surface-local coordinates, so a move drag is driven by relative motion
    /// events when `wp_relative_pointer_manager_v1` is available. Without it,
    /// the move is applied once on release (the surface stays still meanwhile).
    fn begin_drag(&mut self, x: f64, y: f64, mode: DragMode) {
        self.end_drag();
        if let Some(qh) = self.qh.clone() {
            self.ensure_relative_pointer(&qh);
        }
        let use_relative = mode == DragMode::Move && self.relative_pointer.is_some();
        self.drag = Some(Drag {
            mode,
            start: (x, y),
            pending: (x, y),
            orig_x: self.pos_x,
            orig_y: self.pos_y,
            orig_w: self.lw,
            orig_h: self.lh,
            use_relative,
            acc_dx: 0.0,
            acc_dy: 0.0,
        });
    }

    fn drag_cfg(&self, drag: &Drag, dx: i32, dy: i32) -> Config {
        let mut cfg = self.daemon.cfg.clone();
        match drag.mode {
            DragMode::Move => {
                cfg.overlay.position = PositionPreset::Custom;
                cfg.overlay.x = drag.orig_x.saturating_add(dx);
                cfg.overlay.y = drag.orig_y.saturating_add(dy);
                cfg.overlay.width = Some(drag.orig_w);
                cfg.overlay.height = Some(drag.orig_h);
            }
            DragMode::Resize => {
                cfg.overlay.width = Some((drag.orig_w as i32 + dx).clamp(160, 7680) as u32);
                cfg.overlay.height = Some((drag.orig_h as i32 + dy).clamp(80, 4320) as u32);
            }
        }
        cfg
    }

    fn on_pointer_events(&mut self, events: &[PointerEvent]) {
        let Some(layer) = &self.layer else { return };
        let surface = layer.wl_surface().clone();
        let edit = self.daemon.edit_mode;
        for event in events {
            if event.surface != surface {
                continue;
            }
            match event.kind {
                PointerEventKind::Enter { .. } => {
                    // A new enter while a drag is still pending means the
                    // matching release was lost: drop the stale drag.
                    if self.drag.is_some() {
                        self.end_drag();
                    }
                }
                PointerEventKind::Leave { .. } => {
                    // With an implicit grab the pointer stays focused until the
                    // button is released, so a leave always ends the drag.
                    self.end_drag();
                }
                PointerEventKind::Motion { .. } => {
                    if !edit {
                        continue;
                    }
                    if let Some(d) = self.drag.as_mut() {
                        d.pending = event.position;
                    }
                    let Some(drag) = self.drag else { continue };
                    // Move drags are driven by relative motion events (or
                    // applied on release as a fallback). Resizing keeps using
                    // absolute surface-local coordinates: the top-left corner
                    // does not move, so those coordinates stay stable.
                    if drag.mode == DragMode::Resize {
                        let dx = (event.position.0 - drag.start.0).round() as i32;
                        let dy = (event.position.1 - drag.start.1).round() as i32;
                        let cfg = self.drag_cfg(&drag, dx, dy);
                        self.push_cfg_edit(cfg);
                    }
                }
                PointerEventKind::Press { button, .. } => {
                    if !edit || button != 0x110 {
                        continue;
                    }
                    let (x, y) = event.position;
                    let (lw, lh) = (self.lw as f64, self.lh as f64);
                    let mode = if x >= lw - 34.0 && y >= lh - 34.0 {
                        DragMode::Resize
                    } else {
                        DragMode::Move
                    };
                    self.begin_drag(x, y, mode);
                }
                PointerEventKind::Release { button, .. } => {
                    if button != 0x110 {
                        continue;
                    }
                    let Some(drag) = self.drag.take() else {
                        continue;
                    };
                    if drag.mode == DragMode::Move && !drag.use_relative {
                        // Fallback without relative-pointer: apply the move now,
                        // clamped to the output like the relative-pointer path.
                        let (sw, sh, _) = self.output_geometry();
                        let max_x = (sw - drag.orig_w as i32).max(0);
                        let max_y = (sh - drag.orig_h as i32).max(0);
                        let dx = ((drag.pending.0 - drag.start.0).round() as i32)
                            .clamp(-drag.orig_x, (max_x - drag.orig_x).max(-drag.orig_x));
                        let dy = ((drag.pending.1 - drag.start.1).round() as i32)
                            .clamp(-drag.orig_y, (max_y - drag.orig_y).max(-drag.orig_y));
                        if dx != 0 || dy != 0 {
                            let cfg = self.drag_cfg(&drag, dx, dy);
                            self.push_cfg_edit(cfg);
                        }
                    }
                }
                PointerEventKind::Axis { vertical, .. } => {
                    if !edit {
                        continue;
                    }
                    let steps = if vertical.value120 != 0 {
                        vertical.value120 as f64 / 120.0
                    } else if vertical.discrete != 0 {
                        vertical.discrete as f64
                    } else if vertical.absolute != 0.0 {
                        vertical.absolute.signum()
                    } else {
                        0.0
                    };
                    if steps == 0.0 {
                        continue;
                    }
                    let mut cfg = self.daemon.cfg.clone();
                    let delta = if steps > 0.0 { -2.0 } else { 2.0 } * steps.abs().min(5.0) as f32;
                    cfg.overlay.font_size = (cfg.overlay.font_size + delta).clamp(12.0, 160.0);
                    self.push_cfg_edit(cfg);
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Wayland handlers
// ---------------------------------------------------------------------------

impl CompositorHandler for OverlayState {
    fn scale_factor_changed(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _surface: &wl_surface::WlSurface,
        new_factor: i32,
    ) {
        let scale = (new_factor as f32).clamp(1.0, 4.0);
        if (self.scale - scale).abs() > 0.01 {
            self.scale = scale;
            self.sync_ui();
        }
    }

    fn transform_changed(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _surface: &wl_surface::WlSurface,
        _new_transform: wl_output::Transform,
    ) {
    }

    fn frame(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _surface: &wl_surface::WlSurface,
        _time: u32,
    ) {
        self.frame_pending.store(false, Ordering::SeqCst);
    }

    fn surface_enter(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _surface: &wl_surface::WlSurface,
        _output: &wl_output::WlOutput,
    ) {
    }

    fn surface_leave(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _surface: &wl_surface::WlSurface,
        _output: &wl_output::WlOutput,
    ) {
    }
}

impl OutputHandler for OverlayState {
    fn output_state(&mut self) -> &mut OutputState {
        self.output_state.as_mut().expect("output state")
    }

    fn new_output(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _output: wl_output::WlOutput,
    ) {
    }

    fn update_output(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _output: wl_output::WlOutput,
    ) {
        // A mode/scale change may alter the geometry used for positioning.
        if self.layer.is_some() {
            self.sync_ui();
        }
    }

    fn output_destroyed(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        output: wl_output::WlOutput,
    ) {
        if self.output.as_ref() == Some(&output) {
            self.destroy_layer();
            self.sync_ui();
        }
    }
}

impl LayerShellHandler for OverlayState {
    fn closed(&mut self, _conn: &Connection, _qh: &QueueHandle<Self>, layer: &LayerSurface) {
        if self
            .layer
            .as_ref()
            .map(|l| l.wl_surface() == layer.wl_surface())
            .unwrap_or(false)
        {
            tracing::info!("calque fermé par le compositeur");
            self.destroy_layer();
        }
    }

    fn configure(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        layer: &LayerSurface,
        configure: LayerSurfaceConfigure,
        _serial: u32,
    ) {
        if self
            .layer
            .as_ref()
            .map(|l| l.wl_surface() != layer.wl_surface())
            .unwrap_or(true)
        {
            return;
        }
        let (nw, nh) = configure.new_size;
        if nw > 0 {
            self.lw = nw;
        }
        if nh > 0 {
            self.lh = nh;
        }
        self.configured = true;
        self.ensure_renderer();
        self.upload_cover();
        self.draw();
        self.arm_timer_if_animating();
    }
}

impl SeatHandler for OverlayState {
    fn seat_state(&mut self) -> &mut SeatState {
        self.seat_state.as_mut().expect("seat state")
    }

    fn new_seat(&mut self, _conn: &Connection, _qh: &QueueHandle<Self>, seat: wl_seat::WlSeat) {
        self.seat = Some(seat);
    }

    fn new_capability(
        &mut self,
        _conn: &Connection,
        qh: &QueueHandle<Self>,
        seat: wl_seat::WlSeat,
        capability: Capability,
    ) {
        self.seat = Some(seat.clone());
        if capability == Capability::Pointer && self.pointer.is_none() {
            let pointer = self
                .seat_state
                .as_mut()
                .and_then(|s| s.get_pointer(qh, &seat).ok());
            if let Some(pointer) = pointer {
                self.pointer = Some(pointer);
                self.ensure_relative_pointer(qh);
            }
        }
        if capability == Capability::Keyboard && self.keyboard.is_none() {
            // Raw wl_keyboard: only the Escape keycode is needed, no xkbcommon.
            self.keyboard = Some(seat.get_keyboard(qh, ()));
        }
    }

    fn remove_capability(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _seat: wl_seat::WlSeat,
        capability: Capability,
    ) {
        if capability == Capability::Pointer {
            self.end_drag();
            if let Some(rp) = self.relative_pointer.take() {
                rp.destroy();
            }
            if let Some(p) = self.pointer.take() {
                p.release();
            }
        }
        if capability == Capability::Keyboard {
            if let Some(k) = self.keyboard.take() {
                k.release();
            }
        }
    }

    fn remove_seat(&mut self, _conn: &Connection, _qh: &QueueHandle<Self>, seat: wl_seat::WlSeat) {
        if self.seat.as_ref() == Some(&seat) {
            self.end_drag();
            self.relative_pointer = None;
            self.seat = None;
        }
    }
}

impl PointerHandler for OverlayState {
    fn pointer_frame(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _pointer: &wl_pointer::WlPointer,
        events: &[PointerEvent],
    ) {
        self.on_pointer_events(events);
    }
}

impl ShmHandler for OverlayState {
    fn shm_state(&mut self) -> &mut Shm {
        self.shm.as_mut().expect("shm state")
    }
}

impl ProvidesRegistryState for OverlayState {
    fn registry(&mut self) -> &mut RegistryState {
        self.registry_state.as_mut().expect("registry state")
    }
    registry_handlers![OutputState, SeatState];
}

delegate_registry!(OverlayState);
delegate_dispatch2!(OverlayState);

impl Dispatch<wl_keyboard::WlKeyboard, ()> for OverlayState {
    fn event(
        state: &mut Self,
        _proxy: &wl_keyboard::WlKeyboard,
        event: <wl_keyboard::WlKeyboard as wayland_client::Proxy>::Event,
        _data: &(),
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
        if let wl_keyboard::Event::Key {
            key,
            state: key_state,
            ..
        } = event
        {
            // Linux evdev keycode 1 = Escape.
            if key == 1
                && matches!(key_state, WEnum::Value(wl_keyboard::KeyState::Pressed))
                && state.daemon.edit_mode
            {
                state.daemon.edit_mode = false;
                let _ = state.tx.send(AppEvent::EditExit);
            }
        }
    }
}

impl Dispatch<wl_region::WlRegion, ()> for OverlayState {
    fn event(
        _state: &mut Self,
        _proxy: &wl_region::WlRegion,
        _event: <wl_region::WlRegion as wayland_client::Proxy>::Event,
        _data: &(),
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<zwp_relative_pointer_manager_v1::ZwpRelativePointerManagerV1, ()> for OverlayState {
    fn event(
        _state: &mut Self,
        _proxy: &zwp_relative_pointer_manager_v1::ZwpRelativePointerManagerV1,
        _event: <zwp_relative_pointer_manager_v1::ZwpRelativePointerManagerV1 as wayland_client::Proxy>::Event,
        _data: &(),
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<zwp_relative_pointer_v1::ZwpRelativePointerV1, ()> for OverlayState {
    fn event(
        state: &mut Self,
        _proxy: &zwp_relative_pointer_v1::ZwpRelativePointerV1,
        event: <zwp_relative_pointer_v1::ZwpRelativePointerV1 as wayland_client::Proxy>::Event,
        _data: &(),
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
        if let zwp_relative_pointer_v1::Event::RelativeMotion { dx, dy, .. } = event {
            let Some(drag) = state.drag else { return };
            if drag.mode != DragMode::Move || !drag.use_relative {
                return;
            }
            // Keep the overlay inside the output. The accumulated offset itself
            // is clamped (not only the target) so that reversing direction
            // moves the overlay immediately when it is resting on an edge.
            let (sw, sh, _) = state.output_geometry();
            let max_x = (sw - drag.orig_w as i32).max(0);
            let max_y = (sh - drag.orig_h as i32).max(0);
            let min_dx = -drag.orig_x as f64;
            let max_dx = ((max_x - drag.orig_x) as f64).max(min_dx);
            let min_dy = -drag.orig_y as f64;
            let max_dy = ((max_y - drag.orig_y) as f64).max(min_dy);
            let Some(d) = state.drag.as_mut() else { return };
            d.acc_dx = (d.acc_dx + dx).clamp(min_dx, max_dx);
            d.acc_dy = (d.acc_dy + dy).clamp(min_dy, max_dy);
            let acc_x = d.acc_dx.round() as i32;
            let acc_y = d.acc_dy.round() as i32;
            let x = drag.orig_x.saturating_add(acc_x);
            let y = drag.orig_y.saturating_add(acc_y);
            if x == state.pos_x && y == state.pos_y {
                return;
            }
            let mut cfg = state.daemon.cfg.clone();
            cfg.overlay.position = PositionPreset::Custom;
            cfg.overlay.x = x;
            cfg.overlay.y = y;
            cfg.overlay.width = Some(drag.orig_w);
            cfg.overlay.height = Some(drag.orig_h);
            state.push_cfg_edit(cfg);
        }
    }
}
