//! JSON-lines IPC over a Unix socket: sync client for the CLI and a tokio
//! server run inside the daemon.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream as StdUnixStream;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{bail, Context, Result};
use overlayrics_core::protocol::{socket_path, Command, Reply, Request, StateSnapshot};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt};
use tokio::net::{UnixListener, UnixStream};
use tokio::sync::{mpsc, oneshot};

use crate::daemon::AppEvent;

/// Subscribed IPC clients (settings window, `overlayrics watch`).
pub type Subscribers = Arc<Mutex<Vec<mpsc::UnboundedSender<Reply>>>>;

/// Push a state snapshot to every subscribed client, dropping closed ones.
pub fn broadcast(subscribers: &Subscribers, state: &StateSnapshot) {
    let mut list = subscribers.lock().unwrap_or_else(|e| e.into_inner());
    list.retain(|tx| !tx.is_closed());
    let event = Reply::event(state.clone());
    for tx in list.iter() {
        let _ = tx.send(event.clone());
    }
}

/// True when a daemon answers on the IPC socket.
pub fn is_running() -> bool {
    StdUnixStream::connect(socket_path()).is_ok()
}

/// Send one command to the running daemon and wait for its reply.
pub fn send(command: Command) -> Result<Reply> {
    let path = socket_path();
    let stream = StdUnixStream::connect(&path).with_context(|| {
        format!(
            "impossible de joindre le démon Overlayrics (socket {}). Démarrez-le avec `overlayrics run`.",
            path.display()
        )
    })?;
    stream.set_read_timeout(Some(Duration::from_secs(60)))?;
    stream.set_write_timeout(Some(Duration::from_secs(10)))?;
    let mut writer = stream.try_clone()?;
    let request = Request {
        id: Some(1),
        command,
    };
    let mut text = serde_json::to_string(&request)?;
    text.push('\n');
    writer.write_all(text.as_bytes())?;
    writer.flush()?;
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    reader.read_line(&mut line)?;
    if line.trim().is_empty() {
        bail!("le démon a fermé la connexion sans répondre");
    }
    let reply: Reply = serde_json::from_str(line.trim()).context("réponse du démon illisible")?;
    if !reply.ok {
        bail!(reply
            .error
            .unwrap_or_else(|| "commande refusée".to_string()));
    }
    Ok(reply)
}

/// Serve IPC connections until the process exits.
pub async fn serve(
    path: PathBuf,
    events: calloop::channel::Sender<AppEvent>,
    subscribers: Subscribers,
) {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    // Remove a stale socket left by a previous crash.
    let _ = std::fs::remove_file(&path);
    let listener = match UnixListener::bind(&path) {
        Ok(l) => l,
        Err(e) => {
            tracing::error!("impossible de créer le socket IPC {} : {e}", path.display());
            return;
        }
    };
    let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
    tracing::info!("socket IPC prêt : {}", path.display());
    loop {
        match listener.accept().await {
            Ok((stream, _)) => {
                let events = events.clone();
                let subscribers = subscribers.clone();
                tokio::spawn(async move {
                    handle_conn(stream, events, subscribers).await;
                });
            }
            Err(e) => {
                tracing::warn!("acceptation IPC impossible : {e}");
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        }
    }
}

async fn handle_conn(
    stream: UnixStream,
    events: calloop::channel::Sender<AppEvent>,
    subscribers: Subscribers,
) {
    let (read_half, mut write_half) = stream.into_split();
    let mut reader = tokio::io::BufReader::new(read_half);
    let mut line = String::new();
    loop {
        line.clear();
        match reader.read_line(&mut line).await {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let request: Request = match serde_json::from_str(trimmed) {
            Ok(r) => r,
            Err(e) => {
                let reply = Reply::err(None, format!("requête invalide : {e}"));
                if write_reply(&mut write_half, &reply).await.is_err() {
                    break;
                }
                continue;
            }
        };
        if matches!(request.command, Command::Subscribe) {
            let (tx, mut rx) = mpsc::unbounded_channel::<Reply>();
            {
                let mut list = subscribers.lock().unwrap_or_else(|e| e.into_inner());
                list.retain(|s| !s.is_closed());
                list.push(tx);
            }
            // Send the current state immediately.
            let (rtx, rrx) = oneshot::channel();
            let status = Request {
                id: None,
                command: Command::Status,
            };
            if events
                .send(AppEvent::Ipc {
                    request: status,
                    responder: rtx,
                })
                .is_err()
            {
                break;
            }
            if let Ok(reply) = rrx.await {
                if let Some(state) = reply.state {
                    if write_reply(&mut write_half, &Reply::event(*state))
                        .await
                        .is_err()
                    {
                        return;
                    }
                }
            }
            while let Some(event) = rx.recv().await {
                if write_reply(&mut write_half, &event).await.is_err() {
                    break;
                }
            }
            return;
        }
        let id = request.id;
        let is_quit = matches!(request.command, Command::Quit);
        let (tx, rx) = oneshot::channel();
        let event = AppEvent::Ipc {
            request,
            responder: tx,
        };
        if events.send(event).is_err() {
            let _ = write_reply(&mut write_half, &Reply::err(id, "démon arrêté")).await;
            break;
        }
        let reply = match rx.await {
            Ok(r) => r,
            Err(_) => Reply::err(id, "démon arrêté"),
        };
        if write_reply(&mut write_half, &reply).await.is_err() {
            break;
        }
        if is_quit {
            break;
        }
    }
}

async fn write_reply<W: AsyncWriteExt + Unpin>(
    writer: &mut W,
    reply: &Reply,
) -> std::io::Result<()> {
    let mut text = serde_json::to_string(reply).map_err(std::io::Error::other)?;
    text.push('\n');
    writer.write_all(text.as_bytes()).await?;
    writer.flush().await
}
