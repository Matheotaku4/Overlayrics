//! Automatic offset from the audio output latency.
//!
//! Two sources are combined:
//! - BlueZ: the `Delay` property (in 1/10 ms) of the active
//!   `org.bluez.MediaTransport1` transport, collected by `media` from the
//!   system D-Bus;
//! - PipeWire: the `Latency` parameter of the default audio sink, read from
//!   the PipeWire graph with the official `pw-dump` tool (part of PipeWire; no
//!   link against libpipewire, and the daemon keeps working when the tool or
//!   PipeWire is absent).
//!
//! Values are estimates: they are applied at track start, on pause/resume and
//! when the output device changes, and the manual global offset stays
//! available on top.

use std::collections::HashMap;
use std::io::Read;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::Value;

/// Upper bound for the automatic offset (ms): even a broken report cannot
/// push the lyrics more than 2 s away.
pub const MAX_AUTO_OFFSET_MS: u32 = 2000;

/// Active BlueZ media transport (A2DP) with a reported delay.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BluezTransport {
    /// D-Bus object path of the BlueZ device (`/org/bluez/hci0/dev_...`).
    pub device: String,
    /// Human name of the device (alias or name).
    pub name: String,
    /// Transport delay in milliseconds (`Delay` is in 1/10 ms).
    pub delay_ms: u32,
}

/// Latency of the PipeWire default audio sink.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PipeWireOutput {
    /// `node.name` of the default sink.
    pub sink: String,
    /// Human description (`node.description`, or the node name).
    pub label: String,
    /// Sink latency in milliseconds, rounded from the `Latency` parameter.
    pub latency_ms: u32,
    /// True when the sink is a Bluetooth output.
    pub bluetooth: bool,
}

/// Playback stream of a player found in the PipeWire graph.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PipeWireStream {
    /// `node.name` of the stream node.
    pub node: String,
    /// `application.name` declared by the client.
    pub app: String,
    /// `application.process.binary` declared by the client.
    pub binary: String,
    /// State of the stream node (`running`, `idle`, ...).
    pub state: String,
    /// Real sink node name reached through a link, when known.
    pub sink: Option<String>,
}

/// Snapshot of the PipeWire audio graph: default sink, every sink with a
/// usable latency, and the playback streams with the sink they are linked to.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PipeWireGraph {
    pub default_output: Option<PipeWireOutput>,
    pub sinks: HashMap<String, PipeWireOutput>,
    pub streams: Vec<PipeWireStream>,
}

fn player_token(player_id: &str) -> Option<String> {
    let bus = player_id.strip_prefix("mpris:")?;
    let short = bus.strip_prefix("org.mpris.MediaPlayer2.").unwrap_or(bus);
    let short = short.split('.').next().unwrap_or(short).trim();
    if short.is_empty() {
        None
    } else {
        Some(short.to_ascii_lowercase())
    }
}

fn matches_token(haystack: &str, token: &str) -> bool {
    let h = haystack.trim().to_ascii_lowercase();
    if h.is_empty() || token.is_empty() {
        return false;
    }
    h == token || h.contains(token) || (h.len() >= 3 && token.contains(&h))
}

impl PipeWireGraph {
    /// Real sink used by the stream of `player_id`, found by matching the
    /// MPRIS bus name with the stream's application name, binary or node name,
    /// then following the PipeWire link to its sink. `None` when the player is
    /// a BlueZ player, is not found or is not linked to a known sink; the
    /// caller then falls back to the default sink.
    pub fn sink_for_player(&self, player_id: &str) -> Option<PipeWireOutput> {
        let token = player_token(player_id)?;
        let mut fallback = None;
        for stream in &self.streams {
            if !(matches_token(&stream.app, &token)
                || matches_token(&stream.binary, &token)
                || matches_token(&stream.node, &token))
            {
                continue;
            }
            let Some(sink) = stream.sink.as_ref().and_then(|name| self.sinks.get(name)) else {
                continue;
            };
            if stream.state == "running" {
                return Some(sink.clone());
            }
            if fallback.is_none() {
                fallback = Some(sink.clone());
            }
        }
        fallback
    }
}

/// What is known about the current audio output.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OutputLatency {
    pub bluez: Option<BluezTransport>,
    pub pipewire: Option<PipeWireOutput>,
    /// Full PipeWire graph (sinks and streams) used to route the player.
    pub graph: Option<PipeWireGraph>,
    /// Sink actually linked to the selected player's stream, when known.
    pub routed: Option<PipeWireOutput>,
}

impl OutputLatency {
    /// Resolve the sink actually used by the selected player from the PipeWire
    /// links. BlueZ players are heard through the local output and keep the
    /// default sink / BlueZ delay logic.
    pub fn resolve_routed(&mut self, selected_player: Option<&str>) {
        self.routed = selected_player
            .filter(|id| !id.starts_with("bluez:"))
            .and_then(|id| self.graph.as_ref()?.sink_for_player(id));
    }

    /// Best estimate of the audio output latency in milliseconds, with an
    /// identifier of the source that wins (used to detect device changes).
    ///
    /// - Ordinary players (MPRIS) play through PipeWire: use the default sink
    ///   latency, which already includes the Bluetooth transport for a
    ///   Bluetooth sink; fall back to the BlueZ delay when PipeWire is absent.
    /// - A BlueZ player (phone streaming to this computer) is heard through
    ///   the local output: keep the largest of the BlueZ delay and the
    ///   PipeWire latency rather than summing two measures of the same path.
    pub fn effective(&self, bluez_player: bool) -> (u32, String) {
        // For an MPRIS player, the sink found through the stream links wins
        // over the default sink; the default sink remains the fallback.
        let pw = self
            .routed
            .as_ref()
            .or(self.pipewire.as_ref())
            .map(|p| (p.latency_ms, format!("pipewire:{}", p.sink)));
        let bz = self
            .bluez
            .as_ref()
            .map(|b| (b.delay_ms, format!("bluez:{}", b.device)));
        let chosen = if bluez_player {
            match (bz, pw) {
                (Some(b), Some(p)) => Some(if b.0 >= p.0 { b } else { p }),
                (Some(b), None) => Some(b),
                (None, Some(p)) => Some(p),
                (None, None) => None,
            }
        } else {
            pw.or(bz)
        };
        match chosen {
            Some((ms, source)) => (ms.min(MAX_AUTO_OFFSET_MS), source),
            None => (0, String::new()),
        }
    }
}

fn json_u64(v: &Value) -> Option<u64> {
    if let Some(n) = v.as_u64() {
        return Some(n);
    }
    if let Some(n) = v.as_i64() {
        return u64::try_from(n).ok();
    }
    if let Some(f) = v.as_f64() {
        if f.is_finite() && f >= 0.0 {
            return Some(f.round() as u64);
        }
    }
    v.as_str().and_then(|s| s.trim().parse::<u64>().ok())
}

fn metadata_sink_name(value: Option<&Value>) -> Option<String> {
    let value = value?;
    let name = match value {
        Value::Object(map) => map.get("name").and_then(Value::as_str).map(str::to_string),
        Value::String(s) => {
            let s = s.trim();
            if s.starts_with('{') {
                serde_json::from_str::<Value>(s)
                    .ok()
                    .and_then(|v| v.get("name").and_then(Value::as_str).map(str::to_string))
            } else {
                Some(s.to_string())
            }
        }
        _ => None,
    }?;
    let name = name.trim();
    if name.is_empty() {
        None
    } else {
        Some(name.to_string())
    }
}

/// Latency in milliseconds from a node's `Latency` parameter (input
/// direction for a sink: time between a graph cycle and the rendered sample).
fn node_latency_ms(node: &Value) -> Option<u32> {
    let list = node.pointer("/info/params/Latency")?.as_array()?;
    let mut fallback = None;
    for entry in list {
        let is_input = match entry.get("direction") {
            Some(Value::String(s)) => s.eq_ignore_ascii_case("input"),
            Some(Value::Number(n)) => n.as_u64() == Some(0),
            _ => false,
        };
        let ns = entry
            .get("maxNs")
            .and_then(json_u64)
            .filter(|n| *n > 0)
            .or_else(|| entry.get("minNs").and_then(json_u64).filter(|n| *n > 0));
        let Some(ns) = ns else { continue };
        if is_input {
            return ms_from_ns(ns);
        }
        fallback.get_or_insert(ns);
    }
    fallback.and_then(ms_from_ns)
}

fn ms_from_ns(ns: u64) -> Option<u32> {
    let ms = (ns as f64 / 1_000_000.0).round() as u32;
    if ms == 0 {
        None
    } else {
        Some(ms.min(MAX_AUTO_OFFSET_MS))
    }
}

/// Parse a `pw-dump` JSON snapshot into the PipeWire audio graph: the default
/// sink (with its latency), every sink and every playback stream with the
/// sink it is linked to. Returns `None` when the JSON is not a usable graph or
/// when no default sink with a latency can be found.
pub fn parse_pw_graph(text: &str) -> Option<PipeWireGraph> {
    let root: Value = serde_json::from_str(text).ok()?;
    let objects = root.as_array()?;
    let mut default_sink: Option<String> = None;
    let mut configured_sink: Option<String> = None;
    for obj in objects {
        if obj.get("type").and_then(Value::as_str) != Some("PipeWire:Interface:Metadata") {
            continue;
        }
        let is_default = obj
            .pointer("/props/metadata.name")
            .and_then(Value::as_str)
            .map(|n| n == "default")
            .unwrap_or(true);
        if !is_default {
            continue;
        }
        let Some(entries) = obj.get("metadata").and_then(Value::as_array) else {
            continue;
        };
        for entry in entries {
            let key = entry.get("key").and_then(Value::as_str).unwrap_or("");
            let name = metadata_sink_name(entry.get("value"));
            match key {
                "default.audio.sink" if name.is_some() => default_sink = name,
                "default.configured.audio.sink" if name.is_some() => configured_sink = name,
                _ => {}
            }
        }
    }
    let want = default_sink.or(configured_sink);

    // 1. Every audio sink with a usable latency, indexed by node name and id.
    let mut sinks: HashMap<String, PipeWireOutput> = HashMap::new();
    let mut sink_ids: HashMap<u64, String> = HashMap::new();
    let mut first_running: Option<String> = None;
    let mut first_any: Option<String> = None;
    for obj in objects {
        if obj.get("type").and_then(Value::as_str) != Some("PipeWire:Interface:Node") {
            continue;
        }
        let Some(props) = obj.pointer("/info/props") else {
            continue;
        };
        let class = props
            .get("media.class")
            .and_then(Value::as_str)
            .unwrap_or("");
        if class != "Audio/Sink" && !class.starts_with("Audio/Sink/") {
            continue;
        }
        let state = obj
            .pointer("/info/state")
            .and_then(Value::as_str)
            .unwrap_or("");
        if state == "error" {
            continue;
        }
        let Some(latency_ms) = node_latency_ms(obj) else {
            continue;
        };
        let node_name = props
            .get("node.name")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let label = props
            .get("node.description")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .or_else(|| props.get("media.name").and_then(Value::as_str))
            .unwrap_or(&node_name);
        let bluetooth = node_name.starts_with("bluez_output")
            || props.get("device.bus").and_then(Value::as_str) == Some("bluetooth");
        let out = PipeWireOutput {
            sink: node_name.clone(),
            label: label.to_string(),
            latency_ms,
            bluetooth,
        };
        if let Some(id) = obj.get("id").and_then(json_u64) {
            sink_ids.entry(id).or_insert_with(|| node_name.clone());
        }
        if state == "running" && first_running.is_none() {
            first_running = Some(node_name.clone());
        }
        if first_any.is_none() {
            first_any = Some(node_name.clone());
        }
        sinks.entry(node_name).or_insert(out);
    }

    // When the configured default sink has no usable latency (or vanished),
    // keep the graph and fall back to a running sink: the streams and links
    // are still useful for routing a player to its real sink.
    let default_name = match &want {
        Some(w) if sinks.contains_key(w) => Some(w.clone()),
        _ => first_running.or(first_any),
    };
    let default_output = default_name.and_then(|name| sinks.get(&name).cloned())?;

    // 2. Links between a playback stream (output node) and a sink (input
    //    node). An active link wins over any other state.
    let mut links: HashMap<u64, (u64, bool)> = HashMap::new();
    for obj in objects {
        if obj.get("type").and_then(Value::as_str) != Some("PipeWire:Interface:Link") {
            continue;
        }
        let Some(info) = obj.get("info") else {
            continue;
        };
        let Some(out_id) = info.get("output-node-id").and_then(json_u64) else {
            continue;
        };
        let Some(in_id) = info.get("input-node-id").and_then(json_u64) else {
            continue;
        };
        if !sink_ids.contains_key(&in_id) {
            continue;
        }
        let active = info
            .get("state")
            .and_then(Value::as_str)
            .map(|s| s.eq_ignore_ascii_case("active"))
            .unwrap_or(false);
        match links.get(&out_id) {
            Some((_, true)) => {}
            Some((_, false)) if !active => {}
            _ => {
                links.insert(out_id, (in_id, active));
            }
        }
    }

    // 3. Playback streams and the real sink they are linked to.
    let mut streams = Vec::new();
    for obj in objects {
        if obj.get("type").and_then(Value::as_str) != Some("PipeWire:Interface:Node") {
            continue;
        }
        let Some(props) = obj.pointer("/info/props") else {
            continue;
        };
        let class = props
            .get("media.class")
            .and_then(Value::as_str)
            .unwrap_or("");
        if class != "Stream/Output/Audio" && !class.starts_with("Stream/Output/Audio/") {
            continue;
        }
        let sink = obj
            .get("id")
            .and_then(json_u64)
            .and_then(|id| links.get(&id))
            .and_then(|(sink_id, _)| sink_ids.get(sink_id))
            .cloned();
        let text_prop = |key: &str| {
            props
                .get(key)
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string()
        };
        streams.push(PipeWireStream {
            node: text_prop("node.name"),
            app: text_prop("application.name"),
            binary: text_prop("application.process.binary"),
            state: obj
                .pointer("/info/state")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            sink,
        });
    }

    Some(PipeWireGraph {
        default_output: Some(default_output),
        sinks,
        streams,
    })
}

/// Run `pw-dump` (part of PipeWire) and read the audio graph: default sink
/// latency, sinks and playback streams. Returns `None` when the tool is
/// missing, fails, hangs for more than 3 s or does not report a usable
/// default sink latency.
pub fn query_pipewire() -> Option<PipeWireGraph> {
    let mut child = Command::new("pw-dump")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut stdout = child.stdout.take()?;
    let reader = std::thread::spawn(move || {
        let mut buf = String::new();
        let _ = stdout.read_to_string(&mut buf);
        buf
    });
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let text = reader.join().unwrap_or_default();
                if !status.success() {
                    return None;
                }
                return parse_pw_graph(&text);
            }
            Ok(None) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(10));
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Default sink latency only (the graph parser is the single entry point).
    fn parse_pw_dump(text: &str) -> Option<PipeWireOutput> {
        parse_pw_graph(text).and_then(|g| g.default_output)
    }

    const DUMP: &str = r#"[
      {"id": 0, "type": "PipeWire:Interface:Metadata", "props": {"metadata.name": "default"},
       "metadata": [
         {"subject": 0, "key": "default.configured.audio.sink", "type": "Spa:String:JSON", "value": {"name": "alsa_output.speakers"}},
         {"subject": 0, "key": "default.audio.sink", "type": "Spa:String:JSON", "value": {"name": "alsa_output.usb_headset"}}
       ]},
      {"id": 40, "type": "PipeWire:Interface:Node",
       "info": {"state": "running",
                "props": {"node.name": "alsa_output.speakers", "media.class": "Audio/Sink", "node.description": "Speakers"},
                "params": {"Latency": [{"direction": "Input", "minNs": 1000000, "maxNs": 5000000}]}}},
      {"id": 41, "type": "PipeWire:Interface:Node",
       "info": {"state": "running",
                "props": {"node.name": "alsa_output.usb_headset", "media.class": "Audio/Sink", "node.description": "USB Headset"},
                "params": {"Latency": [{"direction": "Input", "minNs": 12000000, "maxNs": 24000000},
                                       {"direction": "Output", "minNs": 1, "maxNs": 2}]}}}
    ]"#;

    #[test]
    fn parses_default_sink_latency() {
        let out = parse_pw_dump(DUMP).unwrap();
        assert_eq!(out.sink, "alsa_output.usb_headset");
        assert_eq!(out.label, "USB Headset");
        assert_eq!(out.latency_ms, 24);
        assert!(!out.bluetooth);
    }

    #[test]
    fn parses_bluetooth_sink_and_string_metadata() {
        let json = r#"[
          {"type": "PipeWire:Interface:Metadata", "props": {"metadata.name": "default"},
           "metadata": [{"key": "default.audio.sink", "type": "Spa:String:JSON", "value": "{\"name\":\"bluez_output.AA_BB\"}"}]},
          {"type": "PipeWire:Interface:Node",
           "info": {"state": "running",
                    "props": {"node.name": "bluez_output.AA_BB", "media.class": "Audio/Sink", "node.description": "WH-1000XM5", "device.bus": "bluetooth"},
                    "params": {"Latency": [{"direction": "Input", "minNs": 150000000, "maxNs": 184500000}]}}}
        ]"#;
        let out = parse_pw_dump(json).unwrap();
        assert_eq!(out.sink, "bluez_output.AA_BB");
        assert_eq!(out.label, "WH-1000XM5");
        assert_eq!(out.latency_ms, 185);
        assert!(out.bluetooth);
    }

    #[test]
    fn falls_back_to_configured_sink_and_running_node() {
        let json = r#"[
          {"type": "PipeWire:Interface:Metadata", "props": {"metadata.name": "default"},
           "metadata": [{"key": "default.configured.audio.sink", "value": {"name": "sink_a"}}]},
          {"type": "PipeWire:Interface:Node",
           "info": {"state": "suspended", "props": {"node.name": "sink_b", "media.class": "Audio/Sink"},
                    "params": {"Latency": [{"direction": "Input", "maxNs": 9000000}]}}},
          {"type": "PipeWire:Interface:Node",
           "info": {"state": "running", "props": {"node.name": "sink_a", "media.class": "Audio/Sink"},
                    "params": {"Latency": [{"direction": "Input", "maxNs": 3000000}]}}}
        ]"#;
        let out = parse_pw_dump(json).unwrap();
        assert_eq!(out.sink, "sink_a");
        assert_eq!(out.latency_ms, 3);
        // No metadata at all: first running sink with a latency.
        let json = r#"[
          {"type": "PipeWire:Interface:Node",
           "info": {"state": "suspended", "props": {"node.name": "sink_b", "media.class": "Audio/Sink"},
                    "params": {"Latency": [{"direction": "Input", "maxNs": 9000000}]}}},
          {"type": "PipeWire:Interface:Node",
           "info": {"state": "running", "props": {"node.name": "sink_c", "media.class": "Audio/Sink"},
                    "params": {"Latency": [{"direction": "Input", "maxNs": 7000000}]}}}
        ]"#;
        let out = parse_pw_dump(json).unwrap();
        assert_eq!(out.sink, "sink_c");
        assert_eq!(out.latency_ms, 7);
    }

    #[test]
    fn keeps_graph_and_routing_when_default_sink_has_no_latency() {
        let json = r#"[
          {"id": 0, "type": "PipeWire:Interface:Metadata", "props": {"metadata.name": "default"},
           "metadata": [{"key": "default.audio.sink", "value": {"name": "sink_missing"}}]},
          {"id": 41, "type": "PipeWire:Interface:Node",
           "info": {"state": "running", "props": {"node.name": "sink_missing", "media.class": "Audio/Sink"},
                    "params": {"Latency": []}}},
          {"id": 40, "type": "PipeWire:Interface:Node",
           "info": {"state": "running", "props": {"node.name": "sink_a", "media.class": "Audio/Sink", "node.description": "Working sink"},
                    "params": {"Latency": [{"direction": "Input", "maxNs": 5000000}]}}},
          {"id": 60, "type": "PipeWire:Interface:Node",
           "info": {"state": "running", "props": {"node.name": "spotify", "media.class": "Stream/Output/Audio", "application.name": "Spotify"}}},
          {"id": 80, "type": "PipeWire:Interface:Link",
           "info": {"output-node-id": 60, "input-node-id": 40, "state": "active"}}
        ]"#;
        let graph = parse_pw_graph(json).unwrap();
        assert_eq!(graph.default_output.as_ref().unwrap().sink, "sink_a");
        assert_eq!(graph.streams.len(), 1);
        let routed = graph
            .sink_for_player("mpris:org.mpris.MediaPlayer2.spotify")
            .unwrap();
        assert_eq!(routed.sink, "sink_a");
        assert_eq!(routed.latency_ms, 5);
        // A dump with no usable sink at all is still rejected.
        let none = r#"[{"id": 0, "type": "PipeWire:Interface:Metadata", "props": {"metadata.name": "default"},
          "metadata": [{"key": "default.audio.sink", "value": {"name": "gone"}}]}]"#;
        assert!(parse_pw_graph(none).is_none());
    }

    #[test]
    fn rejects_unusable_dumps() {
        assert!(parse_pw_dump("not json").is_none());
        assert!(parse_pw_dump("[]").is_none());
        assert!(parse_pw_dump(r#"{"type":"Node"}"#).is_none());
        // A zero latency is not a usable measure.
        let json = r#"[{"type": "PipeWire:Interface:Node",
          "info": {"state": "running", "props": {"node.name": "s", "media.class": "Audio/Sink"},
                   "params": {"Latency": [{"direction": "Input", "minNs": 0, "maxNs": 0}]}}}]"#;
        assert!(parse_pw_dump(json).is_none());
        // Nodes that are not audio sinks are ignored.
        let json = r#"[{"type": "PipeWire:Interface:Node",
          "info": {"state": "running", "props": {"node.name": "mic", "media.class": "Audio/Source"},
                   "params": {"Latency": [{"direction": "Input", "maxNs": 5000000}]}}}]"#;
        assert!(parse_pw_dump(json).is_none());
    }

    fn pw(sink: &str, latency_ms: u32) -> PipeWireOutput {
        PipeWireOutput {
            sink: sink.to_string(),
            label: "Sortie".to_string(),
            latency_ms,
            bluetooth: sink.starts_with("bluez_output"),
        }
    }

    fn bluez(device: &str, delay_ms: u32) -> BluezTransport {
        BluezTransport {
            device: device.to_string(),
            name: "Casque".to_string(),
            delay_ms,
        }
    }

    #[test]
    fn effective_output_latency_prefers_the_relevant_source() {
        let empty = OutputLatency::default();
        assert_eq!(empty.effective(false), (0, String::new()));
        let pw_only = OutputLatency {
            bluez: None,
            pipewire: Some(pw("bluez_output.AA", 180)),
            ..Default::default()
        };
        assert_eq!(
            pw_only.effective(false),
            (180, "pipewire:bluez_output.AA".to_string())
        );
        let bz_only = OutputLatency {
            bluez: Some(bluez("/org/bluez/hci0/dev_AA", 150)),
            pipewire: None,
            ..Default::default()
        };
        assert_eq!(
            bz_only.effective(false),
            (150, "bluez:/org/bluez/hci0/dev_AA".to_string())
        );
        let both = OutputLatency {
            bluez: Some(bluez("/org/bluez/hci0/dev_AA", 150)),
            pipewire: Some(pw("bluez_output.AA", 180)),
            ..Default::default()
        };
        // MPRIS player: PipeWire is the output path and already includes BT latency.
        assert_eq!(
            both.effective(false),
            (180, "pipewire:bluez_output.AA".to_string())
        );
        // BlueZ player: largest of the two measures, never the sum.
        assert_eq!(
            both.effective(true),
            (180, "pipewire:bluez_output.AA".to_string())
        );
        let slower_bluez = OutputLatency {
            bluez: Some(bluez("/org/bluez/hci0/dev_AA", 240)),
            pipewire: Some(pw("bluez_output.AA", 180)),
            ..Default::default()
        };
        assert_eq!(
            slower_bluez.effective(true),
            (240, "bluez:/org/bluez/hci0/dev_AA".to_string())
        );
        // Clamp to 2 s.
        let huge = OutputLatency {
            bluez: None,
            pipewire: Some(pw("alsa_output.huge", 9000)),
            ..Default::default()
        };
        assert_eq!(
            huge.effective(false),
            (MAX_AUTO_OFFSET_MS, "pipewire:alsa_output.huge".to_string())
        );
    }

    const GRAPH: &str = r#"[
      {"id": 0, "type": "PipeWire:Interface:Metadata", "props": {"metadata.name": "default"},
       "metadata": [{"key": "default.audio.sink", "value": {"name": "alsa_output.speakers"}}]},
      {"id": 40, "type": "PipeWire:Interface:Node",
       "info": {"state": "running",
                "props": {"node.name": "alsa_output.speakers", "media.class": "Audio/Sink", "node.description": "Speakers"},
                "params": {"Latency": [{"direction": "Input", "maxNs": 3000000}]}}},
      {"id": 41, "type": "PipeWire:Interface:Node",
       "info": {"state": "suspended",
                "props": {"node.name": "alsa_output.headset", "media.class": "Audio/Sink", "node.description": "USB Headset"},
                "params": {"Latency": [{"direction": "Input", "maxNs": 24000000}]}}},
      {"id": 60, "type": "PipeWire:Interface:Node",
       "info": {"state": "running",
                "props": {"node.name": "firefox", "media.class": "Stream/Output/Audio", "application.name": "Firefox", "application.process.binary": "firefox"}}},
      {"id": 61, "type": "PipeWire:Interface:Node",
       "info": {"state": "running",
                "props": {"node.name": "spotify", "media.class": "Stream/Output/Audio", "application.name": "Spotify", "application.process.binary": "spotify"}}},
      {"id": 70, "type": "PipeWire:Interface:Node",
       "info": {"state": "idle", "props": {"node.name": "mic", "media.class": "Audio/Source"}}},
      {"id": 80, "type": "PipeWire:Interface:Link",
       "info": {"output-node-id": 60, "input-node-id": 40, "state": "paused"}},
      {"id": 81, "type": "PipeWire:Interface:Link",
       "info": {"output-node-id": 60, "input-node-id": 41, "state": "active"}},
      {"id": 82, "type": "PipeWire:Interface:Link",
       "info": {"output-node-id": 61, "input-node-id": 41, "state": "active"}},
      {"id": 83, "type": "PipeWire:Interface:Link",
       "info": {"output-node-id": 61, "input-node-id": 70, "state": "active"}}
    ]"#;

    #[test]
    fn parses_graph_streams_and_links() {
        let graph = parse_pw_graph(GRAPH).unwrap();
        assert_eq!(graph.sinks.len(), 2);
        assert_eq!(
            graph.default_output.as_ref().unwrap().sink,
            "alsa_output.speakers"
        );
        assert_eq!(graph.streams.len(), 2);
        let firefox = graph.streams.iter().find(|s| s.node == "firefox").unwrap();
        assert_eq!(firefox.app, "Firefox");
        assert_eq!(firefox.binary, "firefox");
        // The active link to the headset wins over the paused link to the
        // speakers, and the link to the microphone source is ignored.
        assert_eq!(firefox.sink.as_deref(), Some("alsa_output.headset"));
        let spotify = graph.streams.iter().find(|s| s.node == "spotify").unwrap();
        assert_eq!(spotify.sink.as_deref(), Some("alsa_output.headset"));
    }

    #[test]
    fn routes_player_to_its_real_sink_with_default_fallback() {
        let graph = parse_pw_graph(GRAPH).unwrap();
        // Instance suffixes and case do not matter.
        let routed = graph
            .sink_for_player("mpris:org.mpris.MediaPlayer2.firefox.instance42")
            .unwrap();
        assert_eq!(routed.sink, "alsa_output.headset");
        assert_eq!(routed.latency_ms, 24);
        // Unknown player: no route, the caller keeps the default sink.
        assert!(graph
            .sink_for_player("mpris:org.mpris.MediaPlayer2.vlc")
            .is_none());
        // BlueZ players are handled by the BlueZ logic.
        assert!(graph
            .sink_for_player("bluez:/org/bluez/hci0/dev_AA")
            .is_none());
        // A stream without any link is not routed.
        let mut g2 = graph.clone();
        for s in &mut g2.streams {
            s.sink = None;
        }
        assert!(g2
            .sink_for_player("mpris:org.mpris.MediaPlayer2.spotify")
            .is_none());
        // OutputLatency uses the routed sink for MPRIS players and falls back
        // to the default sink otherwise.
        let mut lat = OutputLatency {
            bluez: None,
            pipewire: graph.default_output.clone(),
            graph: Some(graph),
            routed: None,
        };
        lat.resolve_routed(Some("mpris:org.mpris.MediaPlayer2.firefox"));
        assert_eq!(
            lat.effective(false),
            (24, "pipewire:alsa_output.headset".to_string())
        );
        lat.resolve_routed(Some("mpris:org.mpris.MediaPlayer2.vlc"));
        assert_eq!(
            lat.effective(false),
            (3, "pipewire:alsa_output.speakers".to_string())
        );
        lat.resolve_routed(Some("bluez:/org/bluez/hci0/dev_AA"));
        assert_eq!(
            lat.effective(true),
            (3, "pipewire:alsa_output.speakers".to_string())
        );
    }
}
