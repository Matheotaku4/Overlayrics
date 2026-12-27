//! StatusNotifierItem tray icon (ksni): show/hide, edit mode, lyrics chooser,
//! settings and quit.

use ksni::menu::{CheckmarkItem, MenuItem, StandardItem};
use ksni::TrayMethods;
use overlayrics_core::protocol::Command;

use crate::daemon::AppEvent;

struct OverlayTray {
    tx: calloop::channel::Sender<AppEvent>,
}

fn send(tx: &calloop::channel::Sender<AppEvent>, command: Command) {
    let _ = tx.send(AppEvent::Command(command));
}

impl ksni::Tray for OverlayTray {
    fn id(&self) -> String {
        "overlayrics".into()
    }

    fn icon_name(&self) -> String {
        "audio-x-generic".into()
    }

    fn title(&self) -> String {
        "Overlayrics".into()
    }

    fn activate(&mut self, _x: i32, _y: i32, _token: Option<String>) {
        send(&self.tx, Command::Toggle);
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        let tx = self.tx.clone();
        let tx_edit = self.tx.clone();
        let tx_lyrics = self.tx.clone();
        let tx_quit = self.tx.clone();
        vec![
            StandardItem {
                label: "Afficher / masquer l’overlay".into(),
                icon_name: "view-conceal".into(),
                activate: Box::new(move |_this: &mut Self, _| send(&tx, Command::Toggle)),
                ..Default::default()
            }
            .into(),
            CheckmarkItem {
                label: "Mode édition".into(),
                icon_name: "transform-move".into(),
                checked: false,
                activate: Box::new(move |_this: &mut Self, _| send(&tx_edit, Command::Edit)),
                ..Default::default()
            }
            .into(),
            MenuItem::Separator,
            StandardItem {
                label: "Choisir des paroles…".into(),
                icon_name: "document-edit".into(),
                activate: Box::new(move |_this: &mut Self, _| {
                    send(&tx_lyrics, Command::Show);
                    crate::settings::spawn_settings(Some("lyrics"));
                }),
                ..Default::default()
            }
            .into(),
            StandardItem {
                label: "Réglages…".into(),
                icon_name: "preferences-system".into(),
                activate: Box::new(move |_this: &mut Self, _| {
                    crate::settings::spawn_settings(None);
                }),
                ..Default::default()
            }
            .into(),
            MenuItem::Separator,
            StandardItem {
                label: "Quitter".into(),
                icon_name: "application-exit".into(),
                activate: Box::new(move |_this: &mut Self, _| send(&tx_quit, Command::Quit)),
                ..Default::default()
            }
            .into(),
        ]
    }
}

/// Register the tray icon. If the StatusNotifierWatcher is not ready yet
/// (for example when Overlayrics starts before the Plasma panel), retry every
/// few seconds instead of giving up for the whole session.
pub async fn run(tx: calloop::channel::Sender<AppEvent>) {
    let mut warned = false;
    loop {
        let tray = OverlayTray { tx: tx.clone() };
        match tray.spawn().await {
            Ok(handle) => {
                tracing::info!("icône de la zone de notification enregistrée");
                let _handle = handle;
                std::future::pending::<()>().await;
            }
            Err(e) => {
                if !warned {
                    warned = true;
                    tracing::warn!(
                        "zone de notification indisponible : {e} (nouvel essai dans 5 s)"
                    );
                }
                tokio::time::sleep(std::time::Duration::from_secs(5)).await;
            }
        }
    }
}
