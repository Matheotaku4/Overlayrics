//! Global shortcuts through the XDG GlobalShortcuts portal (KDE Plasma 6).
//! Falls back gracefully when the portal is missing.

use ashpd::desktop::global_shortcuts::{BindShortcutsOptions, GlobalShortcuts, NewShortcut};
use ashpd::desktop::CreateSessionOptions;
use futures_util::StreamExt;
use overlayrics_core::config::{ShortcutsConfig, SHORTCUT_IDS};
use overlayrics_core::protocol::{Command, ShortcutStatus};
use tokio::sync::mpsc;

use crate::daemon::AppEvent;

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

fn publish_error(cfg: &ShortcutsConfig, tx: &calloop::channel::Sender<AppEvent>, msg: String) {
    tracing::warn!("raccourcis globaux : {msg}");
    let _ = tx.send(AppEvent::ShortcutsUpdated(statuses_from_config(
        cfg,
        &[],
        Some(msg),
    )));
}

/// Bind shortcuts from `cfg` and listen for activations. Returns the next
/// configuration to apply (sent by the daemon when the shortcut settings
/// change), or `None` when the channel is closed and the task must stop.
///
/// The portal session lives as long as this future: dropping it unbinds the
/// shortcuts, which is what happens when shortcuts are disabled or rebound.
async fn bind_session(
    cfg: ShortcutsConfig,
    tx: calloop::channel::Sender<AppEvent>,
    rebind: &mut mpsc::UnboundedReceiver<ShortcutsConfig>,
) -> Option<ShortcutsConfig> {
    if !cfg.enabled {
        let _ = tx.send(AppEvent::ShortcutsUpdated(statuses_from_config(
            &cfg,
            &[],
            None,
        )));
        // Stay idle until the settings change again.
        return rebind.recv().await;
    }
    // The portal needs an application id for host (non-sandboxed) apps. It must
    // match the basename of the installed desktop file
    // (`io.github.matheotaku4.Overlayrics.desktop`). Registration has to be the
    // first portal call on the shared session connection, so it comes before
    // `GlobalShortcuts::new()`.
    let mut app_id_note: Option<String> = None;
    if !APP_ID_REGISTERED.load(std::sync::atomic::Ordering::SeqCst) {
        match "io.github.matheotaku4.Overlayrics".parse::<ashpd::AppID>() {
            Ok(app_id) => match ashpd::register_host_app(app_id).await {
                Ok(()) => {
                    APP_ID_REGISTERED.store(true, std::sync::atomic::Ordering::SeqCst);
                }
                Err(e) => {
                    tracing::warn!(
                        "identifiant d'application non enregistré auprès du portail : {e}"
                    );
                    app_id_note = Some(e.to_string());
                }
            },
            Err(e) => {
                tracing::warn!("identifiant d'application invalide : {e}");
                app_id_note = Some(e.to_string());
            }
        }
    }
    let portal = match GlobalShortcuts::new().await {
        Ok(p) => p,
        Err(e) => {
            publish_error(
                &cfg,
                &tx,
                format!("portail GlobalShortcuts indisponible ({e})"),
            );
            return rebind.recv().await;
        }
    };
    let hint = match &app_id_note {
        Some(n) => format!(
            " ; identifiant d'application refusé ({n}) : installez io.github.matheotaku4.Overlayrics.desktop dans ~/.local/share/applications"
        ),
        None => String::new(),
    };
    let session = match portal.create_session(CreateSessionOptions::default()).await {
        Ok(s) => s,
        Err(e) => {
            publish_error(
                &cfg,
                &tx,
                format!("session de raccourcis refusée ({e}){hint}"),
            );
            return rebind.recv().await;
        }
    };
    let mut requests = Vec::new();
    for id in SHORTCUT_IDS {
        let trigger = cfg.trigger(id).trim();
        let mut ns = NewShortcut::new(id, ShortcutsConfig::description(id));
        if !trigger.is_empty() {
            ns = ns.preferred_trigger(Some(trigger));
        }
        requests.push(ns);
    }
    // ashpd 0.14: `bind_shortcuts` awaits the portal Response signal itself and
    // returns the completed request; `response()` extracts the result.
    let bound = match portal
        .bind_shortcuts(&session, &requests, None, BindShortcutsOptions::default())
        .await
    {
        Ok(request) => match request.response() {
            Ok(b) => b,
            Err(e) => {
                publish_error(&cfg, &tx, format!("raccourcis refusés ({e})"));
                return rebind.recv().await;
            }
        },
        Err(e) => {
            publish_error(
                &cfg,
                &tx,
                format!("liaison des raccourcis impossible ({e})"),
            );
            return rebind.recv().await;
        }
    };
    let bound_list: Vec<(String, String)> = bound
        .shortcuts()
        .iter()
        .map(|s| (s.id().to_string(), s.trigger_description().to_string()))
        .collect();
    tracing::info!(?bound_list, "raccourcis globaux liés");
    let _ = tx.send(AppEvent::ShortcutsUpdated(statuses_from_config(
        &cfg,
        &bound_list,
        None,
    )));

    let stream = match portal.receive_activated().await {
        Ok(s) => s,
        Err(e) => {
            publish_error(&cfg, &tx, format!("écoute des raccourcis impossible ({e})"));
            return rebind.recv().await;
        }
    };
    let mut stream = Box::pin(stream);
    loop {
        tokio::select! {
            activated = stream.next() => {
                match activated {
                    Some(act) => {
                        if let Some(cmd) = command_for(act.shortcut_id()) {
                            tracing::debug!(shortcut = act.shortcut_id(), "raccourci global activé");
                            let _ = tx.send(AppEvent::Command(cmd));
                        }
                    }
                    None => {
                        // Portal restarted or stream closed: wait for a config change to rebind.
                        return rebind.recv().await;
                    }
                }
            }
            new_cfg = rebind.recv() => {
                // Drop the portal session, then let the caller rebind with the new config.
                return new_cfg;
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
    let mut current = initial;
    loop {
        match bind_session(current, tx.clone(), rebind).await {
            Some(next) => {
                current = next;
                // Drain extra queued updates, keeping only the last one.
                while let Ok(newer) = rebind.try_recv() {
                    current = newer;
                }
            }
            None => return,
        }
    }
}
