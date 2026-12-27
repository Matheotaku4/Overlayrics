//! Global shortcuts through the XDG GlobalShortcuts portal (KDE Plasma 6).
//!
//! The task is resilient: when the portal is not ready yet (for example at
//! Plasma login), refuses a session or closes the activation stream, it
//! reports the problem in the settings window and retries automatically. A
//! configuration change rebinds immediately with the new preferred triggers.
//!
//! The portal itself is isolated behind [`ShortcutPortal`] so the binding
//! state machine can be tested without D-Bus or a compositor.

use std::future::Future;
use std::time::Duration;

use ashpd::desktop::global_shortcuts::{BindShortcutsOptions, GlobalShortcuts, NewShortcut};
use ashpd::desktop::{CreateSessionOptions, Session};
use futures_util::StreamExt;
use overlayrics_core::config::{ShortcutsConfig, SHORTCUT_IDS};
use overlayrics_core::protocol::{Command, ShortcutStatus};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

use crate::daemon::AppEvent;

/// Desktop entry basename and portal application id of Overlayrics. It must
/// stay equal to the installed `io.github.matheotaku4.Overlayrics.desktop`.
pub const PORTAL_APP_ID: &str = "io.github.matheotaku4.Overlayrics";

/// Delay before retrying a failed portal binding or after the activation
/// stream closes.
pub const RETRY_DELAY: Duration = Duration::from_secs(5);

/// The portal app id only needs to be registered once per process (it must be
/// the first portal call on the shared session connection).
static APP_ID_REGISTERED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn statuses_from_config(
    cfg: &ShortcutsConfig,
    bound: &[(String, String)],
    error: Option<String>,
) -> Vec<ShortcutStatus> {
    let mut out = Vec::new();
    for id in SHORTCUT_IDS {
        let found = bound
            .iter()
            .find(|(sid, _)| sid == id)
            .map(|(_, trig)| trig.clone());
        let trigger = match &found {
            Some(t) if !t.trim().is_empty() => t.clone(),
            _ => cfg.trigger(id).to_string(),
        };
        out.push(ShortcutStatus {
            id: id.to_string(),
            description: ShortcutsConfig::description(id).to_string(),
            trigger,
            bound: found.is_some() && !found.as_deref().unwrap_or("").trim().is_empty(),
            error: error.clone(),
        });
    }
    out
}

fn command_for(id: &str) -> Option<Command> {
    match id {
        "toggle" => Some(Command::Toggle),
        "edit" => Some(Command::Edit),
        "offset_plus" => Some(Command::Offset { delta_ms: 50 }),
        "offset_minus" => Some(Command::Offset { delta_ms: -50 }),
        "next_style" => Some(Command::StyleNext),
        "next_lyrics" => Some(Command::LyricsNext),
        _ => None,
    }
}

/// Shortcuts sent to the portal: id, description and preferred trigger (`None`
/// when the configuration leaves the trigger empty).
fn requests_for(cfg: &ShortcutsConfig) -> Vec<(&'static str, &'static str, Option<String>)> {
    SHORTCUT_IDS
        .iter()
        .map(|id| {
            let trigger = cfg.trigger(id).trim();
            let preferred = (!trigger.is_empty()).then(|| trigger.to_string());
            (*id, ShortcutsConfig::description(id), preferred)
        })
        .collect()
}

fn publish_error(cfg: &ShortcutsConfig, tx: &calloop::channel::Sender<AppEvent>, msg: String) {
    tracing::warn!("raccourcis globaux : {msg}");
    let _ = tx.send(AppEvent::ShortcutsUpdated(statuses_from_config(
        cfg,
        &[],
        Some(msg),
    )));
}

/// One activation delivered by the portal.
#[derive(Debug, Clone)]
struct PortalEvent {
    /// Object path of the portal session that owns the shortcut.
    session: String,
    shortcut_id: String,
}

/// Result of a successful portal bind: the shortcuts returned by the portal,
/// the session object path and the stream of activations.
struct Binding {
    bound: Vec<(String, String)>,
    session: String,
    events: mpsc::UnboundedReceiver<PortalEvent>,
    /// Optional forwarding task; aborted when the binding is dropped.
    reader: Option<JoinHandle<()>>,
}

impl Drop for Binding {
    fn drop(&mut self) {
        if let Some(handle) = self.reader.take() {
            handle.abort();
        }
    }
}

/// What the shortcut task needs from the compositor portal. The real
/// implementation talks to `org.freedesktop.portal.GlobalShortcuts`; tests
/// inject a scripted backend.
trait ShortcutPortal {
    fn bind(&mut self, cfg: &ShortcutsConfig) -> impl Future<Output = Result<Binding, String>>;
}

/// Object path of a portal session. `ashpd::desktop::Session` keeps its path
/// private and only prints it through `Debug` (`Session("/org/...")`).
fn parse_session_debug(debug: &str) -> Option<&str> {
    debug.strip_prefix("Session(\"")?.strip_suffix("\")")
}

/// Real portal backend using ashpd on the session bus.
#[derive(Default)]
struct AshpdPortal {
    /// Kept alive while the binding is active: dropping the session unbinds
    /// the shortcuts (needed for a rebind with new triggers).
    session: Option<Session<GlobalShortcuts>>,
    app_id_note: Option<String>,
}

impl ShortcutPortal for AshpdPortal {
    async fn bind(&mut self, cfg: &ShortcutsConfig) -> Result<Binding, String> {
        self.session = None;
        // The portal needs an application id for host (non-sandboxed) apps. It
        // must match the basename of the installed desktop file
        // (`io.github.matheotaku4.Overlayrics.desktop`). Registration has to
        // be the first portal call on the shared session connection, so it
        // comes before `GlobalShortcuts::new()`.
        if !APP_ID_REGISTERED.load(std::sync::atomic::Ordering::SeqCst) {
            self.app_id_note = None;
            match PORTAL_APP_ID.parse::<ashpd::AppID>() {
                Ok(app_id) => match ashpd::register_host_app(app_id).await {
                    Ok(()) => {
                        APP_ID_REGISTERED.store(true, std::sync::atomic::Ordering::SeqCst);
                    }
                    Err(e) => {
                        tracing::warn!(
                            "identifiant d'application non enregistré auprès du portail : {e}"
                        );
                        self.app_id_note = Some(e.to_string());
                    }
                },
                Err(e) => {
                    tracing::warn!("identifiant d'application invalide : {e}");
                    self.app_id_note = Some(e.to_string());
                }
            }
        }
        let hint = match &self.app_id_note {
            Some(n) => format!(
                " ; identifiant d'application refusé ({n}) : installez {PORTAL_APP_ID}.desktop dans ~/.local/share/applications"
            ),
            None => String::new(),
        };
        let portal = GlobalShortcuts::new()
            .await
            .map_err(|e| format!("portail GlobalShortcuts indisponible ({e})"))?;
        let session = portal
            .create_session(CreateSessionOptions::default())
            .await
            .map_err(|e| format!("session de raccourcis refusée ({e}){hint}"))?;
        let requests: Vec<NewShortcut> = requests_for(cfg)
            .into_iter()
            .map(|(id, description, trigger)| match trigger {
                Some(t) => NewShortcut::new(id, description).preferred_trigger(Some(t.as_str())),
                None => NewShortcut::new(id, description),
            })
            .collect();
        // ashpd 0.14: `bind_shortcuts` awaits the portal Response signal itself
        // and returns the completed request; `response()` extracts the result.
        let request = portal
            .bind_shortcuts(&session, &requests, None, BindShortcutsOptions::default())
            .await
            .map_err(|e| format!("liaison des raccourcis impossible ({e})"))?;
        let bound = request
            .response()
            .map_err(|e| format!("raccourcis refusés ({e})"))?;
        let bound_list: Vec<(String, String)> = bound
            .shortcuts()
            .iter()
            .map(|s| (s.id().to_string(), s.trigger_description().to_string()))
            .collect();
        let session_path = parse_session_debug(&format!("{session:?}"))
            .unwrap_or_default()
            .to_string();
        tracing::info!(?bound_list, "raccourcis globaux liés");

        let stream = portal
            .receive_activated()
            .await
            .map_err(|e| format!("écoute des raccourcis impossible ({e})"))?;
        let (events_tx, events_rx) = mpsc::unbounded_channel();
        let reader = tokio::spawn(async move {
            let mut stream = Box::pin(stream);
            while let Some(act) = stream.next().await {
                let event = PortalEvent {
                    session: act.session_handle().to_string(),
                    shortcut_id: act.shortcut_id().to_string(),
                };
                if events_tx.send(event).is_err() {
                    break;
                }
            }
        });
        self.session = Some(session);
        Ok(Binding {
            bound: bound_list,
            session: session_path,
            events: events_rx,
            reader: Some(reader),
        })
    }
}

/// Wait for a configuration change or for the retry delay.
enum Wait {
    Rebind(ShortcutsConfig),
    Retry,
    Stop,
}

fn drain_latest(
    rebind: &mut mpsc::UnboundedReceiver<ShortcutsConfig>,
    mut current: ShortcutsConfig,
) -> ShortcutsConfig {
    while let Ok(newer) = rebind.try_recv() {
        current = newer;
    }
    current
}

async fn wait_retry_or_rebind(
    rebind: &mut mpsc::UnboundedReceiver<ShortcutsConfig>,
    delay: Duration,
) -> Wait {
    tokio::select! {
        _ = tokio::time::sleep(delay) => Wait::Retry,
        new = rebind.recv() => match new {
            Some(next) => Wait::Rebind(drain_latest(rebind, next)),
            None => Wait::Stop,
        },
    }
}

/// Own the shortcut task: bind with `initial`, listen for activations, and
/// rebind on each configuration change. Failures and closed streams retry
/// after `retry_delay`.
async fn serve<P: ShortcutPortal>(
    portal: &mut P,
    initial: ShortcutsConfig,
    tx: &calloop::channel::Sender<AppEvent>,
    rebind: &mut mpsc::UnboundedReceiver<ShortcutsConfig>,
    retry_delay: Duration,
) {
    let mut current = initial;
    loop {
        if !current.enabled {
            let _ = tx.send(AppEvent::ShortcutsUpdated(statuses_from_config(
                &current,
                &[],
                None,
            )));
            // Stay idle until the settings change again.
            match rebind.recv().await {
                Some(next) => current = drain_latest(rebind, next),
                None => return,
            }
            continue;
        }
        match portal.bind(&current).await {
            Ok(mut binding) => {
                let _ = tx.send(AppEvent::ShortcutsUpdated(statuses_from_config(
                    &current,
                    &binding.bound,
                    None,
                )));
                let mut stream_closed = false;
                loop {
                    tokio::select! {
                        event = binding.events.recv() => match event {
                            Some(ev) => {
                                if !binding.session.is_empty() && ev.session != binding.session {
                                    // Activation from a previous portal session:
                                    // ignore it so a stale binding never acts.
                                    tracing::debug!(
                                        session = %ev.session,
                                        "activation de raccourci ignorée (ancienne session)"
                                    );
                                    continue;
                                }
                                if let Some(cmd) = command_for(&ev.shortcut_id) {
                                    tracing::debug!(
                                        shortcut = %ev.shortcut_id,
                                        "raccourci global activé"
                                    );
                                    let _ = tx.send(AppEvent::Command(cmd));
                                }
                            }
                            None => {
                                // Portal restarted or activation stream closed:
                                // rebind automatically after the retry delay.
                                tracing::warn!(
                                    "flux d'activation des raccourcis clos : nouvelle liaison"
                                );
                                stream_closed = true;
                                break;
                            }
                        },
                        new = rebind.recv() => match new {
                            Some(next) => {
                                current = drain_latest(rebind, next);
                                break;
                            }
                            None => return,
                        },
                    }
                }
                if !stream_closed {
                    // Configuration change: drop the binding (and its portal
                    // session) and rebind immediately.
                    continue;
                }
                match wait_retry_or_rebind(rebind, retry_delay).await {
                    Wait::Rebind(next) => current = next,
                    Wait::Retry => {}
                    Wait::Stop => return,
                }
            }
            Err(msg) => {
                publish_error(&current, tx, msg);
                match wait_retry_or_rebind(rebind, retry_delay).await {
                    Wait::Rebind(next) => current = next,
                    Wait::Retry => {}
                    Wait::Stop => return,
                }
            }
        }
    }
}

/// Own the shortcut portal task. `initial` is the current shortcut config;
/// any later configuration sent through `rebind` triggers a rebind, exactly
/// once per received value (no update is consumed and lost here).
pub async fn run(
    tx: calloop::channel::Sender<AppEvent>,
    initial: ShortcutsConfig,
    rebind: &mut mpsc::UnboundedReceiver<ShortcutsConfig>,
) {
    let mut portal = AshpdPortal::default();
    serve(&mut portal, initial, &tx, rebind, RETRY_DELAY).await;
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};

    const TIMEOUT: Duration = Duration::from_secs(3);

    /// Shared handles observed by the tests.
    #[derive(Clone)]
    struct FakeControl {
        attempts: Arc<AtomicUsize>,
        calls: Arc<Mutex<Vec<ShortcutsConfig>>>,
        events_tx: Arc<Mutex<Option<mpsc::UnboundedSender<PortalEvent>>>>,
    }

    struct FakePortal {
        control: FakeControl,
        fail_first: usize,
        close_stream: bool,
        session: String,
        bound: Vec<(String, String)>,
    }

    impl FakePortal {
        fn new() -> (Self, FakeControl) {
            let control = FakeControl {
                attempts: Arc::new(AtomicUsize::new(0)),
                calls: Arc::new(Mutex::new(Vec::new())),
                events_tx: Arc::new(Mutex::new(None)),
            };
            let portal = Self {
                control: control.clone(),
                fail_first: 0,
                close_stream: false,
                session: "/org/freedesktop/portal/desktop/session/1_42/test".into(),
                bound: Vec::new(),
            };
            (portal, control)
        }
    }

    impl ShortcutPortal for FakePortal {
        async fn bind(&mut self, cfg: &ShortcutsConfig) -> Result<Binding, String> {
            let attempt = self.control.attempts.fetch_add(1, Ordering::SeqCst) + 1;
            self.control.calls.lock().unwrap().push(cfg.clone());
            if attempt <= self.fail_first {
                return Err(format!("portail simulé indisponible (essai {attempt})"));
            }
            let (tx, rx) = mpsc::unbounded_channel();
            if self.close_stream {
                drop(tx);
            } else {
                *self.control.events_tx.lock().unwrap() = Some(tx);
            }
            let bound = if self.bound.is_empty() {
                requests_for(cfg)
                    .into_iter()
                    .map(|(id, _, trigger)| (id.to_string(), trigger.unwrap_or_default()))
                    .collect()
            } else {
                self.bound.clone()
            };
            Ok(Binding {
                bound,
                session: self.session.clone(),
                events: rx,
                reader: None,
            })
        }
    }

    fn spawn_runner(
        portal: FakePortal,
        initial: ShortcutsConfig,
        retry_delay: Duration,
    ) -> (
        calloop::channel::Channel<AppEvent>,
        mpsc::UnboundedSender<ShortcutsConfig>,
        JoinHandle<()>,
    ) {
        let (tx, rx) = calloop::channel::channel::<AppEvent>();
        let (rebind_tx, mut rebind_rx) = mpsc::unbounded_channel::<ShortcutsConfig>();
        let handle = tokio::spawn(async move {
            let mut portal = portal;
            serve(&mut portal, initial, &tx, &mut rebind_rx, retry_delay).await;
        });
        (rx, rebind_tx, handle)
    }

    async fn wait_event(rx: &calloop::channel::Channel<AppEvent>, timeout: Duration) -> AppEvent {
        let deadline = tokio::time::Instant::now() + timeout;
        loop {
            if let Ok(ev) = rx.try_recv() {
                return ev;
            }
            assert!(
                tokio::time::Instant::now() < deadline,
                "événement attendu absent"
            );
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    }

    async fn wait_shortcuts(rx: &calloop::channel::Channel<AppEvent>) -> Vec<ShortcutStatus> {
        match wait_event(rx, TIMEOUT).await {
            AppEvent::ShortcutsUpdated(list) => list,
            _ => panic!("ShortcutsUpdated attendu"),
        }
    }

    async fn wait_command(rx: &calloop::channel::Channel<AppEvent>) -> Command {
        match wait_event(rx, TIMEOUT).await {
            AppEvent::Command(cmd) => cmd,
            _ => panic!("Command attendu"),
        }
    }

    async fn wait_no_event(rx: &calloop::channel::Channel<AppEvent>, delay: Duration) {
        tokio::time::sleep(delay).await;
        if let Ok(ev) = rx.try_recv() {
            match ev {
                AppEvent::ShortcutsUpdated(_) => panic!("aucun événement attendu"),
                AppEvent::Command(_) => panic!("aucune commande attendue"),
                _ => panic!("aucun événement attendu"),
            }
        }
    }

    #[test]
    fn every_shortcut_id_maps_to_a_command() {
        assert!(matches!(command_for("toggle"), Some(Command::Toggle)));
        assert!(matches!(command_for("edit"), Some(Command::Edit)));
        assert!(matches!(
            command_for("offset_plus"),
            Some(Command::Offset { delta_ms: 50 })
        ));
        assert!(matches!(
            command_for("offset_minus"),
            Some(Command::Offset { delta_ms: -50 })
        ));
        assert!(matches!(
            command_for("next_style"),
            Some(Command::StyleNext)
        ));
        assert!(matches!(
            command_for("next_lyrics"),
            Some(Command::LyricsNext)
        ));
        assert!(command_for("inconnu").is_none());
        // Every configurable shortcut is actionable.
        for id in SHORTCUT_IDS {
            assert!(command_for(id).is_some(), "raccourci sans commande : {id}");
            assert!(!ShortcutsConfig::description(id).is_empty());
        }
    }

    #[test]
    fn portal_requests_follow_config_and_trim_triggers() {
        let cfg = ShortcutsConfig {
            toggle: "  LOGO+SHIFT+F9  ".into(),
            edit: "   ".into(),
            ..ShortcutsConfig::default()
        };
        let reqs = requests_for(&cfg);
        assert_eq!(reqs.len(), SHORTCUT_IDS.len());
        for (i, id) in SHORTCUT_IDS.iter().enumerate() {
            assert_eq!(reqs[i].0, *id);
            assert_eq!(reqs[i].1, ShortcutsConfig::description(id));
        }
        assert_eq!(reqs[0].2.as_deref(), Some("LOGO+SHIFT+F9"));
        assert!(reqs[1].2.is_none(), "un déclencheur vide n'est pas envoyé");
        assert!(reqs[2].2.is_some());
        // Defaults match KDE's Meta+Shift+F7..F12 layout.
        let defaults = requests_for(&ShortcutsConfig::default());
        assert_eq!(defaults[0].2.as_deref(), Some("LOGO+SHIFT+F9"));
        assert_eq!(defaults[4].2.as_deref(), Some("LOGO+SHIFT+F7"));
    }

    #[test]
    fn statuses_prefer_portal_triggers_and_carry_errors() {
        let cfg = ShortcutsConfig::default();
        let bound = vec![
            ("toggle".to_string(), "Meta+Shift+F6".to_string()),
            ("edit".to_string(), "".to_string()),
            ("offset_plus".to_string(), "Meta+Alt+Up".to_string()),
        ];
        let list = statuses_from_config(&cfg, &bound, Some("erreur test".into()));
        assert_eq!(list.len(), SHORTCUT_IDS.len());
        let by_id = |id: &str| list.iter().find(|s| s.id == id).unwrap();
        // Portal description wins when non-empty.
        assert_eq!(by_id("toggle").trigger, "Meta+Shift+F6");
        assert!(by_id("toggle").bound);
        // Empty portal trigger falls back to the configured one, unbound.
        assert_eq!(by_id("edit").trigger, cfg.edit);
        assert!(!by_id("edit").bound);
        // Bound shortcut absent from config order still shows the portal trigger.
        assert_eq!(by_id("offset_plus").trigger, "Meta+Alt+Up");
        // Missing shortcut keeps its configured preferred trigger.
        assert_eq!(by_id("next_style").trigger, cfg.next_style);
        assert!(!by_id("next_style").bound);
        assert!(list
            .iter()
            .all(|s| s.error.as_deref() == Some("erreur test")));
        // Without error, every shortcut is listed in SHORTCUT_IDS order.
        let ids: Vec<&str> = list.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(ids, SHORTCUT_IDS);
    }

    #[test]
    fn session_object_path_is_extracted_from_debug() {
        assert_eq!(
            parse_session_debug("Session(\"/org/freedesktop/portal/desktop/session/1_42/tok\")"),
            Some("/org/freedesktop/portal/desktop/session/1_42/tok")
        );
        assert_eq!(parse_session_debug("Session()"), None);
        assert_eq!(parse_session_debug("autre"), None);
    }

    #[test]
    fn desktop_entry_matches_portal_app_id() {
        // KDE's portal identifies host apps by their desktop file basename.
        assert!(PORTAL_APP_ID.parse::<ashpd::AppID>().is_ok());
        let desktop = include_str!("../../../packaging/io.github.matheotaku4.Overlayrics.desktop");
        assert!(desktop.contains("Type=Application"));
        assert!(desktop.contains("Name=Overlayrics"));
        assert!(desktop.contains("Exec="));
        assert!(desktop.contains("StartupNotify=true"));
        assert_eq!(
            PORTAL_APP_ID, "io.github.matheotaku4.Overlayrics",
            "l'identifiant du portail doit correspondre au fichier .desktop"
        );
    }

    #[tokio::test]
    async fn disabled_shortcuts_report_statuses_without_binding() {
        let (portal, control) = FakePortal::new();
        let cfg = ShortcutsConfig {
            enabled: false,
            ..ShortcutsConfig::default()
        };
        let (rx, rebind_tx, handle) = spawn_runner(portal, cfg.clone(), Duration::from_millis(5));
        let list = wait_shortcuts(&rx).await;
        assert_eq!(list.len(), SHORTCUT_IDS.len());
        assert!(list.iter().all(|s| !s.bound));
        assert!(list.iter().all(|s| s.error.is_none()));
        assert_eq!(list[0].trigger, cfg.toggle);
        assert_eq!(control.attempts.load(Ordering::SeqCst), 0);
        // Re-enabling binds immediately.
        let mut enabled = cfg.clone();
        enabled.enabled = true;
        rebind_tx.send(enabled).unwrap();
        let list = wait_shortcuts(&rx).await;
        assert!(list.iter().all(|s| s.bound), "tous les raccourcis liés");
        assert_eq!(control.attempts.load(Ordering::SeqCst), 1);
        drop(rebind_tx);
        tokio::time::timeout(TIMEOUT, handle)
            .await
            .unwrap()
            .unwrap();
    }

    #[tokio::test]
    async fn activations_from_current_session_dispatch_commands() {
        let (portal, control) = FakePortal::new();
        let (rx, rebind_tx, handle) =
            spawn_runner(portal, ShortcutsConfig::default(), Duration::from_millis(5));
        let list = wait_shortcuts(&rx).await;
        assert!(list.iter().all(|s| s.bound));
        let session = "/org/freedesktop/portal/desktop/session/1_42/test";
        // Direct access to the fake portal for event injection: the runner
        // owns it, so use the shared sender stored by bind().
        {
            let tx = control.events_tx.lock().unwrap().clone().unwrap();
            tx.send(PortalEvent {
                session: "/org/freedesktop/portal/desktop/session/1_42/old".into(),
                shortcut_id: "toggle".into(),
            })
            .unwrap();
            // Stale session: ignored.
            wait_no_event(&rx, Duration::from_millis(30)).await;
            for (id, setup) in [
                ("toggle", 0),
                ("edit", 1),
                ("offset_plus", 2),
                ("offset_minus", 3),
                ("next_style", 4),
                ("next_lyrics", 5),
            ] {
                tx.send(PortalEvent {
                    session: session.into(),
                    shortcut_id: id.into(),
                })
                .unwrap();
                let cmd = wait_command(&rx).await;
                match (setup, cmd) {
                    (0, Command::Toggle) => {}
                    (1, Command::Edit) => {}
                    (2, Command::Offset { delta_ms: 50 }) => {}
                    (3, Command::Offset { delta_ms: -50 }) => {}
                    (4, Command::StyleNext) => {}
                    (5, Command::LyricsNext) => {}
                    _ => panic!("commande inattendue pour {id}"),
                }
            }
            // Unknown id: nothing sent.
            tx.send(PortalEvent {
                session: session.into(),
                shortcut_id: "inconnu".into(),
            })
            .unwrap();
            wait_no_event(&rx, Duration::from_millis(30)).await;
        }
        drop(rebind_tx);
        tokio::time::timeout(TIMEOUT, handle)
            .await
            .unwrap()
            .unwrap();
    }

    #[tokio::test]
    async fn bind_failure_is_reported_then_retried_until_success() {
        let (mut portal, control) = FakePortal::new();
        portal.fail_first = 1;
        let (rx, rebind_tx, handle) = spawn_runner(
            portal,
            ShortcutsConfig::default(),
            Duration::from_millis(10),
        );
        // First attempt fails: the error is published on every shortcut.
        let failed = wait_shortcuts(&rx).await;
        assert!(failed.iter().all(|s| !s.bound));
        assert!(failed.iter().all(|s| s
            .error
            .as_deref()
            .is_some_and(|e| e.contains("indisponible"))));
        // After the retry delay the portal accepts the binding.
        let bound = wait_shortcuts(&rx).await;
        assert!(bound.iter().all(|s| s.bound && s.error.is_none()));
        assert_eq!(control.attempts.load(Ordering::SeqCst), 2);
        assert_eq!(control.calls.lock().unwrap().len(), 2);
        drop(rebind_tx);
        tokio::time::timeout(TIMEOUT, handle)
            .await
            .unwrap()
            .unwrap();
    }

    #[tokio::test]
    async fn closed_stream_rebinds_automatically() {
        let (mut portal, control) = FakePortal::new();
        portal.close_stream = true;
        let (rx, rebind_tx, handle) = spawn_runner(
            portal,
            ShortcutsConfig::default(),
            Duration::from_millis(10),
        );
        // Each bind succeeds then closes its stream: the runner must retry.
        for _ in 0..3 {
            let list = wait_shortcuts(&rx).await;
            assert!(list.iter().all(|s| s.bound && s.error.is_none()));
        }
        let deadline = tokio::time::Instant::now() + TIMEOUT;
        while control.attempts.load(Ordering::SeqCst) < 3 {
            assert!(tokio::time::Instant::now() < deadline, "pas de reliaison");
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        drop(rebind_tx);
        tokio::time::timeout(TIMEOUT, handle)
            .await
            .unwrap()
            .unwrap();
    }

    #[tokio::test]
    async fn config_change_rebinds_with_new_triggers() {
        let (portal, control) = FakePortal::new();
        let (rx, rebind_tx, handle) =
            spawn_runner(portal, ShortcutsConfig::default(), Duration::from_millis(5));
        let first = wait_shortcuts(&rx).await;
        assert_eq!(first[0].trigger, "LOGO+SHIFT+F9");
        let updated = ShortcutsConfig {
            toggle: "LOGO+ALT+T".into(),
            ..ShortcutsConfig::default()
        };
        rebind_tx.send(updated.clone()).unwrap();
        let second = wait_shortcuts(&rx).await;
        assert_eq!(second[0].trigger, "LOGO+ALT+T");
        assert!(second.iter().all(|s| s.bound));
        {
            let calls = control.calls.lock().unwrap();
            assert_eq!(calls.len(), 2);
            assert_eq!(calls[1].toggle, "LOGO+ALT+T");
        }
        assert_eq!(control.attempts.load(Ordering::SeqCst), 2);
        // A burst of updates is drained to the last one before rebinding.
        let third_cfg = ShortcutsConfig {
            toggle: "LOGO+ALT+Y".into(),
            ..updated.clone()
        };
        rebind_tx.send(updated).unwrap();
        rebind_tx.send(third_cfg.clone()).unwrap();
        let third = wait_shortcuts(&rx).await;
        assert_eq!(third[0].trigger, "LOGO+ALT+Y");
        assert_eq!(
            control.calls.lock().unwrap().last().unwrap().toggle,
            "LOGO+ALT+Y"
        );
        drop(rebind_tx);
        tokio::time::timeout(TIMEOUT, handle)
            .await
            .unwrap()
            .unwrap();
    }

    #[tokio::test]
    async fn portal_triggers_override_status_text() {
        let (mut portal, _control) = FakePortal::new();
        // KDE may keep a trigger the user set in System Settings.
        portal.bound = vec![
            ("toggle".to_string(), "Meta+Shift+F6".to_string()),
            ("edit".to_string(), "Meta+Shift+F10".to_string()),
            ("offset_plus".to_string(), "Meta+Shift+F11".to_string()),
            ("offset_minus".to_string(), "Meta+Shift+F12".to_string()),
            ("next_style".to_string(), "Meta+Shift+F7".to_string()),
            ("next_lyrics".to_string(), "Meta+Shift+F8".to_string()),
        ];
        let (rx, rebind_tx, handle) =
            spawn_runner(portal, ShortcutsConfig::default(), Duration::from_millis(5));
        let list = wait_shortcuts(&rx).await;
        assert!(list.iter().all(|s| s.bound));
        assert_eq!(list[0].trigger, "Meta+Shift+F6");
        drop(rebind_tx);
        tokio::time::timeout(TIMEOUT, handle)
            .await
            .unwrap()
            .unwrap();
    }

    #[tokio::test]
    async fn closed_config_channel_stops_the_task() {
        let (portal, _control) = FakePortal::new();
        let (rx, rebind_tx, handle) =
            spawn_runner(portal, ShortcutsConfig::default(), Duration::from_millis(5));
        let _ = wait_shortcuts(&rx).await;
        drop(rebind_tx);
        tokio::time::timeout(TIMEOUT, handle)
            .await
            .unwrap()
            .unwrap();
    }

    #[tokio::test]
    async fn stop_while_a_shortcut_is_bound() {
        // Same as above, but closes while a stream is open.
        let (portal, control) = FakePortal::new();
        let (rx, rebind_tx, handle) =
            spawn_runner(portal, ShortcutsConfig::default(), Duration::from_millis(5));
        let _ = wait_shortcuts(&rx).await;
        assert!(control.events_tx.lock().unwrap().is_some());
        drop(rebind_tx);
        tokio::time::timeout(TIMEOUT, handle)
            .await
            .unwrap()
            .unwrap();
    }
}
