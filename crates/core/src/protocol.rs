//! JSON-lines IPC protocol between the CLI / settings window and the daemon.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::cache::CacheStats;
use crate::config::Config;
use crate::model::{SourceCredit, SyncLevel};
use crate::palette::Palette;
use crate::providers::LyricsCandidate;

/// Request sent by a client. The wire format is one JSON object per line:
/// `{"id":1,"cmd":"toggle"}`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum Command {
    Ping,
    /// Full state snapshot (also starts a subscription when `subscribe` is used).
    Status,
    Subscribe,
    Toggle,
    Show,
    Hide,
    /// Toggle edit mode (move/resize with the mouse, Escape leaves it).
    Edit,
    /// Shift the global offset by `delta_ms`.
    Offset {
        delta_ms: i32,
    },
    SetOffset {
        ms: i32,
    },
    /// Shift the offset of the current track only.
    TrackOffset {
        delta_ms: i32,
    },
    SetTrackOffset {
        ms: i32,
    },
    ResetTrackOffset,
    /// Forget the learned residual offset for the current audio output, or
    /// for every output when `all` is true.
    ResetLearnedOffset {
        #[serde(default)]
        all: bool,
    },
    StyleNext,
    SetStyle {
        style: String,
    },
    /// Apply a named appearance preset (`better_lyrics`, `size_small`,
    /// `size_normal`, `size_large`, `opacity_normal`, `opacity_light`,
    /// `opacity_none`, `minimal`).
    SetPreset {
        preset: String,
    },
    /// Apply the next candidate from the last manual search.
    LyricsNext,
    Search {
        query: String,
    },
    PreviewCandidate {
        candidate: Box<LyricsCandidate>,
    },
    Choose {
        candidate: Box<LyricsCandidate>,
    },
    /// Import a local `.lrc` or `.ttml` file for the current track.
    Import {
        path: String,
    },
    /// Mark the current track as having no lyrics.
    NoLyrics,
    ClearLyricsOverride,
    /// Replace the full configuration (used by the settings window for instant preview).
    SetConfig {
        config: Box<Config>,
    },
    ClearCache,
    Players,
    SelectPlayer {
        id: String,
    },
    SetAutostart {
        enabled: bool,
    },
    Diagnostics,
    /// Ask GitHub for the latest release (works even when automatic updates
    /// are off). The result is published in `StateSnapshot::update`.
    CheckUpdate,
    /// Download, verify and install the latest known release over the running
    /// executable. `Command::Restart` is then needed to use it.
    InstallUpdate,
    /// Stop the daemon and start a new one with the installed executable.
    Restart,
    Quit,
}

/// Envelope for client requests.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Request {
    #[serde(default)]
    pub id: Option<u64>,
    #[serde(flatten)]
    pub command: Command,
}

/// Envelope for daemon replies. A `Reply` with `state` and no `id` is an event
/// pushed to subscribed clients.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Reply {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<u64>,
    #[serde(default)]
    pub ok: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<Box<StateSnapshot>>,
}

impl Reply {
    pub fn ok(id: Option<u64>) -> Self {
        Self {
            id,
            ok: true,
            ..Default::default()
        }
    }

    pub fn ok_data(id: Option<u64>, data: Value) -> Self {
        Self {
            id,
            ok: true,
            data: Some(data),
            ..Default::default()
        }
    }

    pub fn err(id: Option<u64>, message: impl Into<String>) -> Self {
        Self {
            id,
            ok: false,
            error: Some(message.into()),
            ..Default::default()
        }
    }

    pub fn event(state: StateSnapshot) -> Self {
        Self {
            id: None,
            ok: true,
            state: Some(Box::new(state)),
            ..Default::default()
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct TrackView {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration_ms: Option<u64>,
    pub art_url: Option<String>,
    pub player: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct LyricsView {
    pub source: String,
    pub source_label: String,
    pub format: String,
    pub sync: SyncLevel,
    pub line_count: usize,
    pub credit: Option<SourceCredit>,
    pub instrumental_only: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct PlayerInfo {
    /// Unique id (`mpris:<bus name>` or `bluez:<object path>`).
    pub id: String,
    pub name: String,
    pub bus: String,
    /// Playback status: `playing`, `paused`, `stopped`.
    pub status: String,
    pub is_playing: bool,
    /// True when this player drives the overlay.
    pub selected: bool,
    /// True when chosen manually in the settings.
    pub is_preferred: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ShortcutStatus {
    pub id: String,
    pub description: String,
    pub trigger: String,
    pub bound: bool,
    pub error: Option<String>,
}

/// State of the built-in updater (GitHub releases of Overlayrics).
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
#[serde(default)]
pub struct UpdateStatus {
    /// Version of the running daemon, without the leading `v`.
    pub current_version: String,
    /// Version of the latest published release, when known.
    pub latest_version: Option<String>,
    /// Release page URL of the latest release.
    pub release_url: Option<String>,
    /// True when the latest release is newer than the running version.
    pub available: bool,
    /// True while a check or an installation is running.
    pub busy: bool,
    /// A new executable was installed and the daemon must be restarted.
    pub restart_required: bool,
    /// Last status or error message, in French.
    pub message: Option<String>,
    /// Unix timestamp (seconds) of the last successful check.
    pub last_check_unix: Option<u64>,
    /// Release notes of the latest release (shortened).
    pub notes: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct PreviewView {
    pub key: String,
    pub text: String,
    pub error: Option<String>,
}

/// Full daemon state, sent to the CLI and the settings window.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct StateSnapshot {
    pub track: Option<TrackView>,
    pub playing: bool,
    pub position_ms: u64,
    pub duration_ms: Option<u64>,
    pub lyrics: Option<LyricsView>,
    pub lyrics_error: Option<String>,
    pub fetching: bool,
    pub config: Config,
    pub per_track_offset_ms: i32,
    /// Automatic output latency offset currently applied (ms, always >= 0).
    pub auto_offset_ms: i32,
    /// Learned residual offset currently applied on top of `auto_offset_ms`.
    pub learned_offset_ms: i32,
    /// Number of tracks kept in the learning for the current output.
    pub learned_tracks: usize,
    pub visible: bool,
    pub edit_mode: bool,
    pub overlay_error: Option<String>,
    pub palette: Palette,
    pub candidates: Vec<LyricsCandidate>,
    pub searching: bool,
    pub preview: Option<PreviewView>,
    pub players: Vec<PlayerInfo>,
    pub shortcuts: Vec<ShortcutStatus>,
    pub cache: CacheStats,
    pub autostart_installed: bool,
    pub gpu: Option<String>,
    /// Description of the remembered manual choice, when any.
    pub manual_choice: Option<String>,
    pub update: UpdateStatus,
}

/// Path of the IPC socket, shared by client and server.
pub fn socket_path() -> std::path::PathBuf {
    crate::paths::Paths::discover().socket_file
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_serialize_as_flat_json() {
        let req = Request {
            id: Some(7),
            command: Command::Offset { delta_ms: 50 },
        };
        let json = serde_json::to_string(&req).unwrap();
        assert!(json.contains("\"cmd\":\"offset\""), "{json}");
        assert!(json.contains("\"delta_ms\":50"));
        let back: Request = serde_json::from_str(&json).unwrap();
        assert!(matches!(back.command, Command::Offset { delta_ms: 50 }));
        assert_eq!(back.id, Some(7));

        let back: Request = serde_json::from_str("{\"id\":1,\"cmd\":\"toggle\"}").unwrap();
        assert!(matches!(back.command, Command::Toggle));
    }

    #[test]
    fn set_preset_roundtrip() {
        let req: Request =
            serde_json::from_str("{\"cmd\":\"set_preset\",\"preset\":\"minimal\"}").unwrap();
        match req.command {
            Command::SetPreset { preset } => assert_eq!(preset, "minimal"),
            other => panic!("mauvaise commande : {other:?}"),
        }
        let req = Request {
            id: Some(2),
            command: Command::SetPreset {
                preset: "better_lyrics".into(),
            },
        };
        let json = serde_json::to_string(&req).unwrap();
        assert!(json.contains("\"cmd\":\"set_preset\""), "{json}");
        assert!(json.contains("\"preset\":\"better_lyrics\""), "{json}");
    }

    #[test]
    fn set_config_roundtrip() {
        let req = Request {
            id: None,
            command: Command::SetConfig {
                config: Box::new(Config::default()),
            },
        };
        let json = serde_json::to_string(&req).unwrap();
        let back: Request = serde_json::from_str(&json).unwrap();
        assert!(matches!(back.command, Command::SetConfig { .. }));
    }

    #[test]
    fn update_commands_and_status_roundtrip() {
        for (json, expected) in [
            ("{\"cmd\":\"check_update\"}", "check"),
            ("{\"cmd\":\"install_update\"}", "install"),
            ("{\"cmd\":\"restart\"}", "restart"),
        ] {
            let req: Request = serde_json::from_str(json).unwrap();
            match (expected, req.command) {
                ("check", Command::CheckUpdate) => {}
                ("install", Command::InstallUpdate) => {}
                ("restart", Command::Restart) => {}
                (other, _) => panic!("mauvaise commande pour {json}: {other}"),
            }
        }
        let state = StateSnapshot {
            update: UpdateStatus {
                current_version: "0.2.0".into(),
                latest_version: Some("0.3.0".into()),
                available: true,
                ..Default::default()
            },
            ..Default::default()
        };
        let back: StateSnapshot =
            serde_json::from_str(&serde_json::to_string(&state).unwrap()).unwrap();
        assert!(back.update.available);
        assert_eq!(back.update.latest_version.as_deref(), Some("0.3.0"));
        // Older snapshots without the field still deserialize.
        let old: StateSnapshot = serde_json::from_str("{}").unwrap();
        assert_eq!(old.update, UpdateStatus::default());
    }

    #[test]
    fn reply_event_has_no_id() {
        let ev = Reply::event(StateSnapshot::default());
        let json = serde_json::to_string(&ev).unwrap();
        assert!(json.contains("\"state\""));
        assert!(json.contains("\"ok\":true"));
        let back: Reply = serde_json::from_str(&json).unwrap();
        assert!(back.id.is_none());
        assert!(back.state.is_some());
        let err = Reply::err(Some(3), "nope");
        assert!(!err.ok);
        assert_eq!(err.error.as_deref(), Some("nope"));
    }
}
