//! Media watcher: MPRIS players on the session bus and BlueZ `MediaPlayer1`
//! objects (phones/headsets). Polling is deliberate: many players do not emit
//! reliable `PropertiesChanged` or `Seeked` signals, and a single
//! `GetManagedObjects`/`GetAll` round trip every 600 ms is cheap and robust.

use std::collections::HashMap;
use std::time::Duration;

use overlayrics_core::model::TrackInfo;
use zbus::{Connection, OwnedObjectPath, OwnedVariant};

use crate::daemon::AppEvent;

/// A detected media player with its current track and position.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct MediaPlayer {
    /// Unique id: `mpris:<bus name>` or `bluez:<object path>`.
    pub id: String,
    pub name: String,
    /// `mpris` or `bluez`.
    pub bus: String,
    pub status: String,
    pub track: TrackInfo,
    pub position_ms: u64,
}

impl MediaPlayer {
    pub fn is_playing(&self) -> bool {
        self.status == "playing"
    }
}

/// Snapshot of every player seen during one poll.
#[derive(Debug, Clone, Default)]
pub struct MediaSnapshot {
    pub players: Vec<MediaPlayer>,
}

// ---------------------------------------------------------------------------
// OwnedVariant helpers (zbus 6 merged zvariant into `zbus::wire`)
// ---------------------------------------------------------------------------

fn ov_string(v: &OwnedVariant) -> Option<String> {
    if let Ok(s) = <&str>::try_from(v) {
        return Some(s.to_string());
    }
    if let Ok(clone) = v.try_clone() {
        if let Ok(s) = String::try_from(clone) {
            return Some(s);
        }
    }
    if let Ok(clone) = v.try_clone() {
        if let Ok(p) = OwnedObjectPath::try_from(clone) {
            return Some(p.to_string());
        }
    }
    None
}

fn ov_u64(v: &OwnedVariant) -> Option<u64> {
    if let Ok(n) = <u64>::try_from(v) {
        return Some(n);
    }
    if let Ok(n) = <i64>::try_from(v) {
        return u64::try_from(n).ok();
    }
    if let Ok(n) = <u32>::try_from(v) {
        return Some(n as u64);
    }
    if let Ok(n) = <i32>::try_from(v) {
        return u64::try_from(n).ok();
    }
    None
}

fn ov_i64(v: &OwnedVariant) -> Option<i64> {
    if let Ok(n) = <i64>::try_from(v) {
        return Some(n);
    }
    if let Ok(n) = <u64>::try_from(v) {
        return i64::try_from(n).ok();
    }
    if let Ok(n) = <i32>::try_from(v) {
        return Some(n as i64);
    }
    if let Ok(n) = <u32>::try_from(v) {
        return Some(n as i64);
    }
    if let Ok(n) = <i16>::try_from(v) {
        return Some(n as i64);
    }
    None
}

fn ov_string_list(v: &OwnedVariant) -> Vec<String> {
    if let Ok(clone) = v.try_clone() {
        if let Ok(list) = Vec::<String>::try_from(clone) {
            return list;
        }
    }
    if let Some(s) = ov_string(v) {
        return vec![s];
    }
    Vec::new()
}

fn ov_dict(v: &OwnedVariant) -> Option<HashMap<String, OwnedVariant>> {
    let clone = v.try_clone().ok()?;
    HashMap::<String, OwnedVariant>::try_from(clone).ok()
}

// ---------------------------------------------------------------------------
// MPRIS
// ---------------------------------------------------------------------------

const MPRIS_PLAYER_IFACE: &str = "org.mpris.MediaPlayer2.Player";
const MPRIS_ROOT_IFACE: &str = "org.mpris.MediaPlayer2";
const PROPS_IFACE: &str = "org.freedesktop.DBus.Properties";
const MPRIS_PATH: &str = "/org/mpris/MediaPlayer2";

async fn get_all_props(
    conn: &Connection,
    dest: &str,
    path: &str,
    iface: &str,
) -> Option<HashMap<String, OwnedVariant>> {
    let reply = conn
        .call_method(Some(dest), path, Some(PROPS_IFACE), "GetAll", &(iface,))
        .await
        .ok()?;
    reply
        .body()
        .deserialize::<HashMap<String, OwnedVariant>>()
        .ok()
}

async fn get_prop(
    conn: &Connection,
    dest: &str,
    path: &str,
    iface: &str,
    prop: &str,
) -> Option<OwnedVariant> {
    let reply = conn
        .call_method(Some(dest), path, Some(PROPS_IFACE), "Get", &(iface, prop))
        .await
        .ok()?;
    reply.body().deserialize::<OwnedVariant>().ok()
}

fn pretty_name(bus_name: &str) -> String {
    let short = bus_name
        .strip_prefix("org.mpris.MediaPlayer2.")
        .unwrap_or(bus_name);
    let short = short.split('.').next().unwrap_or(short);
    let mut chars = short.chars();
    match chars.next() {
        Some(c) => c.to_uppercase().collect::<String>() + chars.as_str(),
        None => "Lecteur".to_string(),
    }
}

async fn mpris_players(conn: &Connection) -> Vec<MediaPlayer> {
    let Ok(reply) = conn
        .call_method(
            Some("org.freedesktop.DBus"),
            "/org/freedesktop/DBus",
            Some("org.freedesktop.DBus"),
            "ListNames",
            &(),
        )
        .await
    else {
        return Vec::new();
    };
    let names: Vec<String> = reply.body().deserialize().unwrap_or_default();
    let mut out = Vec::new();
    for name in names {
        if !name.starts_with("org.mpris.MediaPlayer2.") || name.starts_with(':') {
            continue;
        }
        let Some(props) = get_all_props(conn, &name, MPRIS_PATH, MPRIS_PLAYER_IFACE).await else {
            continue;
        };
        let status = props
            .get("PlaybackStatus")
            .and_then(ov_string)
            .map(|s| s.to_ascii_lowercase())
            .unwrap_or_else(|| "stopped".into());
        let mut track = TrackInfo {
            player: name.clone(),
            ..TrackInfo::default()
        };
        if let Some(meta) = props.get("Metadata").and_then(ov_dict) {
            if let Some(t) = meta.get("xesam:title").and_then(ov_string) {
                track.title = t;
            }
            if let Some(a) = meta.get("xesam:artist").map(ov_string_list) {
                track.artist = a.join(", ");
            }
            if let Some(al) = meta.get("xesam:album").and_then(ov_string) {
                track.album = al;
            }
            if let Some(len) = meta.get("mpris:length").and_then(ov_i64) {
                if len > 0 {
                    track.duration_ms = Some((len / 1000) as u64);
                }
            }
            if let Some(art) = meta.get("mpris:artUrl").and_then(ov_string) {
                if !art.trim().is_empty() {
                    track.art_url = Some(art);
                }
            }
        }
        let position_ms = if let Some(pos) = props.get("Position").and_then(ov_i64) {
            (pos.max(0) / 1000) as u64
        } else if let Some(pos) = get_prop(conn, &name, MPRIS_PATH, MPRIS_PLAYER_IFACE, "Position")
            .await
            .and_then(|v| ov_i64(&v))
        {
            (pos.max(0) / 1000) as u64
        } else {
            0
        };
        let mut display = pretty_name(&name);
        if let Some(root) = get_all_props(conn, &name, MPRIS_PATH, MPRIS_ROOT_IFACE).await {
            if let Some(identity) = root.get("Identity").and_then(ov_string) {
                if !identity.trim().is_empty() {
                    display = identity;
                }
            }
        }
        out.push(MediaPlayer {
            id: format!("mpris:{name}"),
            name: display,
            bus: "mpris".into(),
            status,
            track,
            position_ms,
        });
    }
    out
}

// ---------------------------------------------------------------------------
// BlueZ MediaPlayer1 (phones, headsets)
// ---------------------------------------------------------------------------

type ManagedObjects = HashMap<OwnedObjectPath, HashMap<String, HashMap<String, OwnedVariant>>>;

async fn bluez_players(conn: &Connection) -> Vec<MediaPlayer> {
    let Ok(reply) = conn
        .call_method(
            Some("org.bluez"),
            "/",
            Some("org.freedesktop.DBus.ObjectManager"),
            "GetManagedObjects",
            &(),
        )
        .await
    else {
        return Vec::new();
    };
    let Ok(objects) = reply.body().deserialize::<ManagedObjects>() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (path, ifaces) in &objects {
        let Some(props) = ifaces.get("org.bluez.MediaPlayer1") else {
            continue;
        };
        let status = props
            .get("Status")
            .and_then(ov_string)
            .map(|s| s.to_ascii_lowercase())
            .unwrap_or_else(|| "stopped".into());
        let position_ms = props.get("Position").and_then(ov_u64).unwrap_or(0);
        let mut track = TrackInfo {
            player: path.to_string(),
            ..TrackInfo::default()
        };
        if let Some(tp) = props.get("Track").and_then(ov_dict) {
            if let Some(t) = tp.get("Title").and_then(ov_string) {
                track.title = t;
            }
            if let Some(a) = tp.get("Artist").and_then(ov_string) {
                track.artist = a;
            }
            if let Some(al) = tp.get("Album").and_then(ov_string) {
                track.album = al;
            }
            if let Some(dur) = tp.get("Duration").and_then(ov_u64) {
                if dur > 0 {
                    track.duration_ms = Some(dur);
                }
            }
            if let Some(art) = tp.get("Image").and_then(ov_string) {
                if !art.trim().is_empty() {
                    track.art_url = Some(art);
                }
            }
        }
        // Device name from the parent Device1 object when available.
        let mut name = "Bluetooth".to_string();
        if let Some(dev_path) = props.get("Device").and_then(ov_string) {
            if let Ok(dev_path) = OwnedObjectPath::try_from(dev_path) {
                if let Some(dev) = objects
                    .get(&dev_path)
                    .and_then(|m| m.get("org.bluez.Device1"))
                {
                    if let Some(alias) = dev
                        .get("Alias")
                        .or_else(|| dev.get("Name"))
                        .and_then(ov_string)
                    {
                        name = alias;
                    }
                }
            }
        }
        if name == "Bluetooth" {
            // Last resort: the player name exposed by BlueZ (when present).
            if let Some(n) = props.get("Name").and_then(ov_string) {
                if !n.trim().is_empty() {
                    name = n;
                }
            }
        }
        out.push(MediaPlayer {
            id: format!("bluez:{path}"),
            name,
            bus: "bluez".into(),
            status,
            track,
            position_ms,
        });
    }
    out
}

// ---------------------------------------------------------------------------
// Watcher
// ---------------------------------------------------------------------------

struct Bus {
    session: Option<Connection>,
    system: Option<Connection>,
}

async fn ensure(
    conn: &mut Option<Connection>,
    system: bool,
    warned: &mut bool,
) -> Option<Connection> {
    if let Some(c) = conn.as_ref() {
        return Some(c.clone());
    }
    let res = if system {
        Connection::system().await
    } else {
        Connection::session().await
    };
    match res {
        Ok(c) => {
            tracing::info!(
                "bus D-Bus {} connecté",
                if system { "système" } else { "session" }
            );
            *conn = Some(c.clone());
            Some(c)
        }
        Err(e) => {
            if !*warned {
                *warned = true;
                tracing::warn!(
                    "bus D-Bus {} indisponible : {e}",
                    if system { "système" } else { "session" }
                );
            }
            None
        }
    }
}

/// Poll MPRIS and BlueZ players and forward a snapshot to the daemon.
pub async fn run(tx: calloop::channel::Sender<AppEvent>) {
    let mut bus = Bus {
        session: None,
        system: None,
    };
    let mut warned_session = false;
    let mut warned_system = false;
    let mut interval = tokio::time::interval(Duration::from_millis(600));
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        interval.tick().await;
        let mut players: Vec<MediaPlayer> = Vec::new();

        // The session connection is kept once established (no reconnect loop
        // when no MPRIS player is currently running); `ensure` only leaves
        // `bus.session` empty when the connection itself failed.
        if let Some(conn) = ensure(&mut bus.session, false, &mut warned_session).await {
            players.extend(mpris_players(&conn).await);
            // Some BlueZ builds export MediaPlayer1 on the session bus.
            players.extend(bluez_players(&conn).await);
        }
        if let Some(conn) = ensure(&mut bus.system, true, &mut warned_system).await {
            let list = bluez_players(&conn).await;
            if !list.is_empty() || bus.system.is_some() {
                players.extend(list);
            }
        }
        // Drop players without any track information (stopped, idle).
        players.retain(|p| !p.track.is_empty() || p.is_playing());
        // Deduplicate by id.
        players.sort_by(|a, b| a.id.cmp(&b.id));
        players.dedup_by(|a, b| a.id == b.id);
        let _ = tx.send(AppEvent::Media(MediaSnapshot { players }));
    }
}
