//! Media watcher: MPRIS players on the session bus and BlueZ `MediaPlayer1`
//! objects (phones/headsets). Polling is deliberate: many players do not emit
//! reliable `PropertiesChanged` or `Seeked` signals, and a single
//! `GetManagedObjects`/`GetAll` round trip every 600 ms is cheap and robust.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use overlayrics_core::model::TrackInfo;
use zbus::{Connection, OwnedObjectPath, OwnedVariant};

use crate::daemon::AppEvent;
use crate::output::{query_pipewire, BluezTransport, PipeWireGraph};

/// A detected media player with its current track and position.
#[derive(Debug, Clone, PartialEq)]
pub struct MediaPlayer {
    /// Unique id: `mpris:<bus name>` or `bluez:<object path>`.
    pub id: String,
    pub name: String,
    /// `mpris` or `bluez`.
    pub bus: String,
    pub status: String,
    pub track: TrackInfo,
    pub position_ms: u64,
    /// Playback rate reported by the player (MPRIS `Rate`, 1.0 = normal).
    pub rate: f64,
}

impl Default for MediaPlayer {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            bus: String::new(),
            status: String::new(),
            track: TrackInfo::default(),
            position_ms: 0,
            rate: 1.0,
        }
    }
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
    /// Active BlueZ media transport with its reported delay, when any.
    pub bluez_transport: Option<BluezTransport>,
}

/// Normalize an MPRIS `Rate` value into the range accepted by the clock.
fn normalize_rate(rate: f64) -> f64 {
    if rate.is_finite() && rate > 0.0 {
        rate.clamp(0.25, 4.0)
    } else {
        1.0
    }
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
    if let Ok(n) = <u16>::try_from(v) {
        return Some(n as u64);
    }
    if let Ok(n) = <i16>::try_from(v) {
        return u64::try_from(n).ok();
    }
    None
}

fn ov_f64(v: &OwnedVariant) -> Option<f64> {
    if let Ok(x) = <f64>::try_from(v) {
        return Some(x);
    }
    if let Ok(n) = <i64>::try_from(v) {
        return Some(n as f64);
    }
    if let Ok(n) = <u64>::try_from(v) {
        return Some(n as f64);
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
        let rate = props
            .get("Rate")
            .and_then(ov_f64)
            .map(normalize_rate)
            .unwrap_or(1.0);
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
            rate,
        });
    }
    out
}

// ---------------------------------------------------------------------------
// BlueZ MediaPlayer1 (phones, headsets)
// ---------------------------------------------------------------------------

type ManagedObjects = HashMap<OwnedObjectPath, HashMap<String, HashMap<String, OwnedVariant>>>;

/// Choose the active BlueZ transport with the largest delay. `Delay` uses
/// 1/10 ms units; missing or zero delays are ignored.
fn pick_bluez_transport(candidates: &[(String, String, String, u64)]) -> Option<BluezTransport> {
    candidates
        .iter()
        .filter(|(_, _, state, delay)| state.eq_ignore_ascii_case("active") && *delay > 0)
        .max_by_key(|(_, _, _, delay)| *delay)
        .map(|(device, name, _, delay)| BluezTransport {
            device: device.clone(),
            name: name.clone(),
            delay_ms: ((*delay + 5) / 10).min(u32::MAX as u64) as u32,
        })
}

/// Extract the active A2DP transport and its delay from BlueZ managed objects.
fn active_bluez_transport(objects: &ManagedObjects) -> Option<BluezTransport> {
    let mut candidates: Vec<(String, String, String, u64)> = Vec::new();
    for (path, ifaces) in objects {
        let Some(props) = ifaces.get("org.bluez.MediaTransport1") else {
            continue;
        };
        let state = props.get("State").and_then(ov_string).unwrap_or_default();
        let delay = props.get("Delay").and_then(ov_u64).unwrap_or(0);
        let device_path = props.get("Device").and_then(ov_string).unwrap_or_default();
        let mut name = "Bluetooth".to_string();
        if let Ok(dev_path) = OwnedObjectPath::try_from(device_path.clone()) {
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
        let device = if device_path.is_empty() {
            path.to_string()
        } else {
            device_path
        };
        candidates.push((device, name, state, delay));
    }
    pick_bluez_transport(&candidates)
}

fn merge_transport(current: &mut Option<BluezTransport>, next: Option<BluezTransport>) {
    match (&*current, next) {
        (_, None) => {}
        (None, Some(t)) => *current = Some(t),
        (Some(cur), Some(t)) if t.delay_ms > cur.delay_ms => *current = Some(t),
        _ => {}
    }
}

async fn bluez_players(conn: &Connection) -> (Vec<MediaPlayer>, Option<BluezTransport>) {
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
        return (Vec::new(), None);
    };
    let Ok(objects) = reply.body().deserialize::<ManagedObjects>() else {
        return (Vec::new(), None);
    };
    let transport = active_bluez_transport(&objects);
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
            rate: 1.0,
        });
    }
    (out, transport)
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
    let mut last_pipewire: Option<Instant> = None;
    let mut current_pipewire: Option<PipeWireGraph> = None;
    let mut pipewire_sent = false;
    loop {
        interval.tick().await;
        let mut players: Vec<MediaPlayer> = Vec::new();
        let mut bluez_transport: Option<BluezTransport> = None;

        // The session connection is kept once established (no reconnect loop
        // when no MPRIS player is currently running); `ensure` only leaves
        // `bus.session` empty when the connection itself failed.
        if let Some(conn) = ensure(&mut bus.session, false, &mut warned_session).await {
            players.extend(mpris_players(&conn).await);
            // Some BlueZ builds export MediaPlayer1 on the session bus.
            let (list, transport) = bluez_players(&conn).await;
            players.extend(list);
            merge_transport(&mut bluez_transport, transport);
        }
        if let Some(conn) = ensure(&mut bus.system, true, &mut warned_system).await {
            let (list, transport) = bluez_players(&conn).await;
            if !list.is_empty() || bus.system.is_some() {
                players.extend(list);
            }
            merge_transport(&mut bluez_transport, transport);
        }
        // Drop players without any track information (stopped, idle).
        players.retain(|p| !p.track.is_empty() || p.is_playing());
        // Deduplicate by id.
        players.sort_by(|a, b| a.id.cmp(&b.id));
        players.dedup_by(|a, b| a.id == b.id);
        let any_playing = players.iter().any(|p| p.is_playing());
        let _ = tx.send(AppEvent::Media(MediaSnapshot {
            players,
            bluez_transport,
        }));

        // PipeWire audio graph (default sink, sinks and player streams with
        // their real sink), via `pw-dump` (every 10 s while music plays, every
        // 60 s at rest). Sent only when it changes.
        let period = if any_playing {
            Duration::from_secs(10)
        } else {
            Duration::from_secs(60)
        };
        let due = last_pipewire.map(|t| t.elapsed() >= period).unwrap_or(true);
        if due {
            last_pipewire = Some(Instant::now());
            let res = tokio::task::spawn_blocking(query_pipewire)
                .await
                .ok()
                .flatten();
            if !pipewire_sent || res != current_pipewire {
                current_pipewire = res;
                pipewire_sent = true;
                let _ = tx.send(AppEvent::PipeWire(current_pipewire.clone()));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rate_is_normalized() {
        assert_eq!(normalize_rate(1.0), 1.0);
        assert_eq!(normalize_rate(1.5), 1.5);
        assert_eq!(normalize_rate(0.0), 1.0);
        assert_eq!(normalize_rate(-2.0), 1.0);
        assert_eq!(normalize_rate(f64::NAN), 1.0);
        assert_eq!(normalize_rate(10.0), 4.0);
        assert_eq!(normalize_rate(0.01), 0.25);
    }

    #[test]
    fn picks_active_bluez_transport_with_largest_delay() {
        let none = pick_bluez_transport(&[]);
        assert!(none.is_none());
        // Idle transports expose a stale delay and must be ignored.
        let idle = vec![(
            "/org/bluez/hci0/dev_AA".to_string(),
            "Casque".to_string(),
            "idle".to_string(),
            300u64,
        )];
        assert!(pick_bluez_transport(&idle).is_none());
        let list = vec![
            (
                "/org/bluez/hci0/dev_AA".to_string(),
                "Casque".to_string(),
                "active".to_string(),
                185u64,
            ),
            (
                "/org/bluez/hci0/dev_BB".to_string(),
                "Enceinte".to_string(),
                "pending".to_string(),
                900u64,
            ),
            (
                "/org/bluez/hci0/dev_CC".to_string(),
                "Écouteurs".to_string(),
                "active".to_string(),
                0u64,
            ),
        ];
        let t = pick_bluez_transport(&list).unwrap();
        assert_eq!(t.device, "/org/bluez/hci0/dev_AA");
        assert_eq!(t.name, "Casque");
        // 185 tenths of a millisecond -> 18.5 ms -> 19 ms.
        assert_eq!(t.delay_ms, 19);
        let mut current = None;
        merge_transport(&mut current, Some(t));
        assert_eq!(current.as_ref().unwrap().delay_ms, 19);
        merge_transport(
            &mut current,
            Some(BluezTransport {
                device: "/org/bluez/hci0/dev_DD".into(),
                name: "Autre".into(),
                delay_ms: 12,
            }),
        );
        assert_eq!(current.as_ref().unwrap().device, "/org/bluez/hci0/dev_AA");
    }
}
