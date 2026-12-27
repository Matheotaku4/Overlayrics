//! Global shortcuts through the XDG GlobalShortcuts portal (KDE Plasma 6).
//! Falls back gracefully when the portal is missing.

use ashpd::desktop::global_shortcuts::{BindShortcutsOptions, GlobalShortcuts, NewShortcut};
use ashpd::desktop::CreateSessionOptions;
use futures_util::StreamExt;
use overlayrics_core::config::{ShortcutsConfig, SHORTCUT_IDS};
use overlayrics_core::protocol::{Command, ShortcutStatus};
use tokio::sync::mpsc;

use crate::daemon::AppEvent;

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

/// Bind shortcuts from `cfg` and listen for activations. Returns when a new
/// configuration arrives on `rebind`.
async fn bind_session(
    cfg: ShortcutsConfig,
    tx: calloop::channel::Sender<AppEvent>,
    rebind: &mut mpsc::UnboundedReceiver<ShortcutsConfig>,
) {
    if !cfg.enabled {
        let _ = tx.send(AppEvent::ShortcutsUpdated(statuses_from_config(
            &cfg,
            &[],
            None,
        )));
        // Wait for a new configuration, then let the caller loop restart binding.
        let _ = rebind.recv().await;
    }
    let report_error = |tx: &calloop::channel::Sender<AppEvent>, msg: String| {
        tracing::warn!("raccourcis globaux : {msg}");
        let _ = tx.send(AppEvent::ShortcutsUpdated(statuses_from_config(
            &cfg,
            &[],
            Some(msg),
        )));
    };
    let portal = match GlobalShortcuts::new().await {
        Ok(p) => p,
        Err(e) => {
            report_error(&tx, format!("portail GlobalShortcuts indisponible ({e})"));
            wait_for_rebind(rebind).await;
            return;
        }
    };
    let session = match portal.create_session(CreateSessionOptions::default()).await {
        Ok(s) => s,
        Err(e) => {
            report_error(&tx, format!("session de raccourcis refusée ({e})"));
            wait_for_rebind(rebind).await;
            return;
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
                report_error(&tx, format!("raccourcis refusés ({e})"));
                wait_for_rebind(rebind).await;
                return;
            }
        },
        Err(e) => {
            report_error(&tx, format!("liaison des raccourcis impossible ({e})"));
            wait_for_rebind(rebind).await;
            return;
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
            report_error(&tx, format!("écoute des raccourcis impossible ({e})"));
            wait_for_rebind(rebind).await;
            return;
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
                        wait_for_rebind(rebind).await;
                        return;
                    }
                }
            }
            _ = rebind.recv() => {
                return;
            }
        }
    }
}

async fn wait_for_rebind(rebind: &mut mpsc::UnboundedReceiver<ShortcutsConfig>) {
    let _ = rebind.recv().await;
}

/// Own the shortcut portal task. `initial` is the current shortcut config;
/// any later configuration sent through `rebind` triggers a rebind.
pub async fn run(
    tx: calloop::channel::Sender<AppEvent>,
    initial: ShortcutsConfig,
    rebind: &mut mpsc::UnboundedReceiver<ShortcutsConfig>,
) {
    let mut current = initial;
    loop {
        bind_session(current.clone(), tx.clone(), rebind).await;
        match rebind.try_recv() {
            Ok(new_cfg) => current = new_cfg,
            Err(mpsc::error::TryRecvError::Empty) => {
                // Wait until the daemon sends a new configuration.
                match rebind.recv().await {
                    Some(new_cfg) => current = new_cfg,
                    None => return,
                }
            }
            Err(mpsc::error::TryRecvError::Disconnected) => return,
        }
        // Drain extra queued updates, keeping the last one.
        while let Ok(new_cfg) = rebind.try_recv() {
            current = new_cfg;
        }
    }
}
