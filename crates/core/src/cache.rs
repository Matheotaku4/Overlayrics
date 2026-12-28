//! File cache for lyrics, covers, manual choices and per-track offsets.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::model::LyricsDoc;
use crate::paths::{hex_encode, Paths};
use crate::providers::LyricsCandidate;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CachedLyrics {
    pub doc: LyricsDoc,
    /// Unix timestamp of the cache write.
    pub cached_at: u64,
    /// ETag returned by Unison, when applicable.
    #[serde(default)]
    pub etag: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LyricsCache {
    dir: PathBuf,
}

impl LyricsCache {
    pub fn new(paths: &Paths) -> Self {
        Self {
            dir: paths.lyrics_cache_dir.clone(),
        }
    }

    fn entry_path(&self, key: &str) -> PathBuf {
        self.dir.join(format!("{key}.json"))
    }

    /// Load cached lyrics. A manual import or manual pick is cached the same
    /// way; corruption is treated as a cache miss.
    pub fn load(&self, key: &str) -> Option<CachedLyrics> {
        let path = self.entry_path(key);
        let text = std::fs::read_to_string(path).ok()?;
        match serde_json::from_str::<CachedLyrics>(&text) {
            Ok(c) => Some(c),
            Err(e) => {
                tracing::warn!("cache de paroles illisible pour {key} : {e}");
                None
            }
        }
    }

    pub fn save(&self, key: &str, doc: &LyricsDoc, etag: Option<&str>) -> std::io::Result<()> {
        std::fs::create_dir_all(&self.dir)?;
        let entry = CachedLyrics {
            doc: doc.clone(),
            cached_at: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0),
            etag: etag.map(str::to_string),
        };
        let text = serde_json::to_string(&entry).map_err(std::io::Error::other)?;
        let path = self.entry_path(key);
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, text)?;
        std::fs::rename(tmp, path)?;
        Ok(())
    }

    pub fn remove(&self, key: &str) {
        let _ = std::fs::remove_file(self.entry_path(key));
    }

    /// Delete every cached lyrics file. Returns the number of deleted files.
    pub fn clear(&self) -> usize {
        let mut n = 0;
        if let Ok(rd) = std::fs::read_dir(&self.dir) {
            for entry in rd.flatten() {
                let p = entry.path();
                if p.extension().and_then(|e| e.to_str()) == Some("json")
                    && std::fs::remove_file(&p).is_ok()
                {
                    n += 1;
                }
            }
        }
        n
    }

    pub fn cover_path(&self, key: &str) -> PathBuf {
        self.dir
            .parent()
            .unwrap_or(&self.dir)
            .join("covers")
            .join(format!("{key}.img"))
    }

    pub fn load_cover(&self, key: &str) -> Option<Vec<u8>> {
        std::fs::read(self.cover_path(key))
            .ok()
            .filter(|b| !b.is_empty())
    }

    pub fn save_cover(&self, key: &str, bytes: &[u8]) -> std::io::Result<()> {
        let path = self.cover_path(key);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let tmp = path.with_extension("img.tmp");
        std::fs::write(&tmp, bytes)?;
        std::fs::rename(tmp, path)?;
        Ok(())
    }

    pub fn stats(&self) -> CacheStats {
        let mut stats = CacheStats::default();
        if let Ok(rd) = std::fs::read_dir(&self.dir) {
            for entry in rd.flatten() {
                let p = entry.path();
                if p.extension().and_then(|e| e.to_str()) == Some("json") {
                    stats.lyrics_files += 1;
                    stats.bytes += entry.metadata().map(|m| m.len()).unwrap_or(0);
                }
            }
        }
        if let Some(covers) = self.dir.parent().map(|p| p.join("covers")) {
            count_dir(&covers, &mut stats.covers, &mut stats.bytes);
        }
        stats
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }
}

fn count_dir(dir: &Path, files: &mut usize, bytes: &mut u64) {
    if let Ok(rd) = std::fs::read_dir(dir) {
        for entry in rd.flatten() {
            let meta = entry.metadata().ok();
            if meta.as_ref().map(|m| m.is_file()).unwrap_or(false) {
                *files += 1;
                *bytes += meta.map(|m| m.len()).unwrap_or(0);
            }
        }
    }
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct CacheStats {
    pub lyrics_files: usize,
    pub covers: usize,
    pub bytes: u64,
}

/// Remembered manual choice for a track.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TrackChoice {
    /// The user picked this candidate.
    Candidate { candidate: Box<LyricsCandidate> },
    /// The user marked the track as "no lyrics".
    NoLyrics,
    /// The user imported a local file.
    File { path: String },
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ChoiceStore {
    #[serde(default)]
    pub choices: HashMap<String, TrackChoice>,
}

impl ChoiceStore {
    pub fn load(path: &Path) -> Self {
        let Ok(text) = std::fs::read_to_string(path) else {
            return Self::default();
        };
        serde_json::from_str(&text).unwrap_or_else(|e| {
            tracing::warn!("choix manuels illisibles : {e}");
            Self::default()
        })
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let text = serde_json::to_string_pretty(self).map_err(std::io::Error::other)?;
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, text)?;
        std::fs::rename(tmp, path)?;
        Ok(())
    }

    pub fn get(&self, key: &str) -> Option<&TrackChoice> {
        self.choices.get(key)
    }

    pub fn set(&mut self, key: &str, choice: TrackChoice) {
        self.choices.insert(key.to_string(), choice);
    }

    pub fn remove(&mut self, key: &str) -> bool {
        self.choices.remove(key).is_some()
    }
}

/// Per-track latency offsets, in milliseconds.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct OffsetStore {
    #[serde(default)]
    pub offsets_ms: HashMap<String, i32>,
}

impl OffsetStore {
    pub fn load(path: &Path) -> Self {
        let Ok(text) = std::fs::read_to_string(path) else {
            return Self::default();
        };
        serde_json::from_str(&text).unwrap_or_else(|e| {
            tracing::warn!("décalages par morceau illisibles : {e}");
            Self::default()
        })
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let text = serde_json::to_string_pretty(self).map_err(std::io::Error::other)?;
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, text)?;
        std::fs::rename(tmp, path)?;
        Ok(())
    }

    pub fn get(&self, key: &str) -> i32 {
        self.offsets_ms.get(key).copied().unwrap_or(0)
    }

    pub fn add(&mut self, key: &str, delta_ms: i32) -> i32 {
        let v = (self.get(key) + delta_ms).clamp(-60_000, 60_000);
        self.offsets_ms.insert(key.to_string(), v);
        v
    }

    pub fn set(&mut self, key: &str, value_ms: i32) -> i32 {
        let v = value_ms.clamp(-60_000, 60_000);
        self.offsets_ms.insert(key.to_string(), v);
        v
    }

    pub fn reset(&mut self, key: &str) -> bool {
        self.offsets_ms.remove(key).is_some()
    }
}

/// Learning of the manual global offset per audio output.
///
/// While a track plays on an output, the manual global offset value the user
/// settles on (after a manual change) is kept as one sample for that track.
/// The median of the last coherent tracks becomes the learned value for the
/// output. At the next latch, the daemon writes that value into the global
/// offset (it replaces the global offset, it is never added on top of it).
///
/// - at least [`LEARN_MIN_TRACKS`] distinct tracks are needed;
/// - only the last [`LEARN_MAX_TRACKS`] tracks are kept;
/// - at least [`LEARN_MIN_TRACKS`] samples must sit within
///   [`LEARN_COHERENCE_MS`] of the median, otherwise nothing is learned;
/// - a median smaller than [`LEARN_MIN_MS`] is treated as noise (value zero,
///   but still an active learned value);
/// - the learned value is capped to ±[`LEARN_MAX_MS`] milliseconds.
pub const LEARN_MIN_TRACKS: usize = 3;
pub const LEARN_MAX_TRACKS: usize = 5;
pub const LEARN_MAX_MS: i32 = 500;
pub const LEARN_COHERENCE_MS: i32 = 150;
pub const LEARN_MIN_MS: i32 = 10;
pub const LEARN_MAX_SAMPLE_MS: i32 = 5_000;

/// Manual global offset (ms) chosen by the user on one track.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TrackSample {
    pub track: String,
    pub value_ms: i32,
}

/// What was learned for one audio output.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct LearnedOutput {
    /// Per-track manual global offsets, oldest first (at most
    /// [`LEARN_MAX_TRACKS`]).
    #[serde(default)]
    pub samples: Vec<TrackSample>,
    /// Median value currently retained (ms, zero when not coherent).
    #[serde(default)]
    pub learned_ms: i32,
    /// True when the samples are coherent enough to produce a learned value
    /// (even when that value is zero after the noise floor).
    #[serde(default)]
    pub active: bool,
}

/// Learned output offsets, stored in `output-offsets.json`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct OutputLearning {
    #[serde(default)]
    pub outputs: HashMap<String, LearnedOutput>,
}

fn median(values: &[i32]) -> i32 {
    let n = values.len();
    if n == 0 {
        return 0;
    }
    if n % 2 == 1 {
        values[n / 2]
    } else {
        ((values[n / 2 - 1] as i64 + values[n / 2] as i64) / 2) as i32
    }
}

/// Median learned value and whether the samples are coherent enough to learn
/// anything.
fn compute_learned(samples: &[TrackSample]) -> (i32, bool) {
    if samples.len() < LEARN_MIN_TRACKS {
        return (0, false);
    }
    let mut values: Vec<i32> = samples.iter().map(|s| s.value_ms).collect();
    values.sort_unstable();
    let med = median(&values);
    let coherent = values
        .iter()
        .filter(|v| (**v - med).abs() <= LEARN_COHERENCE_MS)
        .count();
    if coherent < LEARN_MIN_TRACKS {
        return (0, false);
    }
    let value = if med.abs() < LEARN_MIN_MS {
        0
    } else {
        med.clamp(-LEARN_MAX_MS, LEARN_MAX_MS)
    };
    (value, true)
}

impl OutputLearning {
    pub fn load(path: &Path) -> Self {
        let Ok(text) = std::fs::read_to_string(path) else {
            return Self::default();
        };
        let mut store: Self = serde_json::from_str(&text).unwrap_or_else(|e| {
            tracing::warn!("décalages appris illisibles : {e}");
            Self::default()
        });
        // Recompute the derived fields from the samples so a hand-edited or
        // partially written file can never inject an inconsistent value.
        for entry in store.outputs.values_mut() {
            if entry.samples.len() > LEARN_MAX_TRACKS {
                let drop = entry.samples.len() - LEARN_MAX_TRACKS;
                entry.samples.drain(0..drop);
            }
            let (learned_ms, active) = compute_learned(&entry.samples);
            entry.learned_ms = learned_ms;
            entry.active = active;
        }
        store
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let text = serde_json::to_string_pretty(self).map_err(std::io::Error::other)?;
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, text)?;
        std::fs::rename(&tmp, path)?;
        Ok(())
    }

    pub fn learned_for(&self, output: &str) -> i32 {
        self.outputs
            .get(output.trim())
            .map(|o| o.learned_ms)
            .unwrap_or(0)
    }

    /// Learned global offset for `output`, when at least
    /// [`LEARN_MIN_TRACKS`] coherent tracks were observed. `Some(0)` is a
    /// valid learned value (the samples agree on no manual offset).
    pub fn learned_value_for(&self, output: &str) -> Option<i32> {
        self.outputs
            .get(output.trim())
            .filter(|o| o.active)
            .map(|o| o.learned_ms)
    }

    pub fn tracks_for(&self, output: &str) -> usize {
        self.outputs
            .get(output.trim())
            .map(|o| o.samples.len())
            .unwrap_or(0)
    }

    pub fn samples_for(&self, output: &str) -> &[TrackSample] {
        self.outputs
            .get(output.trim())
            .map(|o| o.samples.as_slice())
            .unwrap_or(&[])
    }

    /// Record the manual global offset `value_ms` chosen by the user on
    /// `track` for `output`. A later change on the same track replaces the
    /// sample instead of accumulating it. Zero is a valid value. Returns the
    /// learned value after the update.
    pub fn record(&mut self, output: &str, track: &str, value_ms: i32) -> i32 {
        let output = output.trim();
        let track = track.trim();
        if output.is_empty() || track.is_empty() {
            return self.learned_for(output);
        }
        let value = value_ms.clamp(-LEARN_MAX_SAMPLE_MS, LEARN_MAX_SAMPLE_MS);
        let entry = self.outputs.entry(output.to_string()).or_default();
        if let Some(sample) = entry.samples.iter_mut().find(|s| s.track == track) {
            sample.value_ms = value;
        } else {
            entry.samples.push(TrackSample {
                track: track.to_string(),
                value_ms: value,
            });
            if entry.samples.len() > LEARN_MAX_TRACKS {
                let drop = entry.samples.len() - LEARN_MAX_TRACKS;
                entry.samples.drain(0..drop);
            }
        }
        let (learned_ms, active) = compute_learned(&entry.samples);
        entry.learned_ms = learned_ms;
        entry.active = active;
        entry.learned_ms
    }

    /// Drop the sample of `track` on `output` (used when a per-track offset is
    /// set: the track correction is track-specific and must not be learned).
    /// Returns true when a sample was removed.
    pub fn remove_track(&mut self, output: &str, track: &str) -> bool {
        let output = output.trim();
        let track = track.trim();
        let Some(entry) = self.outputs.get_mut(output) else {
            return false;
        };
        let before = entry.samples.len();
        entry.samples.retain(|s| s.track != track);
        if entry.samples.len() == before {
            return false;
        }
        if entry.samples.is_empty() {
            self.outputs.remove(output);
        } else {
            let (learned_ms, active) = compute_learned(&entry.samples);
            entry.learned_ms = learned_ms;
            entry.active = active;
        }
        true
    }

    /// Forget what was learned for one output. Returns true when an entry was
    /// removed.
    pub fn reset(&mut self, output: &str) -> bool {
        self.outputs.remove(output.trim()).is_some()
    }

    /// Forget everything (all outputs).
    pub fn clear(&mut self) {
        self.outputs.clear();
    }
}

/// Small helper to read/write opaque bytes as hex in JSON.
pub fn bytes_to_hex_opt(bytes: &[u8]) -> String {
    hex_encode(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{LyricsDoc, LyricsFormat, SyncLevel};
    use crate::paths::Paths;
    use std::path::PathBuf;

    fn temp_paths(tag: &str) -> Paths {
        let root =
            std::env::temp_dir().join(format!("overlayrics-cache-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let p = Paths::from_dirs(root.join("config"), root.join("cache"), root.join("run"));
        p.ensure_dirs().unwrap();
        p
    }

    #[test]
    fn lyrics_cache_roundtrip_and_clear() {
        let paths = temp_paths("lyrics");
        let cache = LyricsCache::new(&paths);
        let mut doc = LyricsDoc {
            source: "lrclib".into(),
            format: LyricsFormat::Lrc,
            sync: SyncLevel::Line,
            ..Default::default()
        };
        doc.lines = vec![];
        cache.save("abc", &doc, Some("etag-1")).unwrap();
        let loaded = cache.load("abc").unwrap();
        assert_eq!(loaded.doc.source, "lrclib");
        assert_eq!(loaded.etag.as_deref(), Some("etag-1"));
        assert_eq!(cache.stats().lyrics_files, 1);
        assert_eq!(cache.clear(), 1);
        assert!(cache.load("abc").is_none());
        std::fs::write(cache.dir().join("broken.json"), "{not json").unwrap();
        assert!(cache.load("broken").is_none());
        let _ = std::fs::remove_dir_all(paths.config_dir.parent().unwrap());
    }

    #[test]
    fn cover_cache_roundtrip() {
        let paths = temp_paths("covers");
        let cache = LyricsCache::new(&paths);
        cache.save_cover("k1", b"fakeimage").unwrap();
        assert_eq!(cache.load_cover("k1").unwrap(), b"fakeimage");
        assert_eq!(cache.stats().covers, 1);
        assert!(cache.load_cover("other").is_none());
        let _ = std::fs::remove_dir_all(paths.config_dir.parent().unwrap());
    }

    #[test]
    fn offset_store_persists() {
        let dir = std::env::temp_dir().join(format!("overlayrics-offsets-{}", std::process::id()));
        let path = dir.join("offsets.json");
        let _ = std::fs::remove_dir_all(&dir);
        let mut store = OffsetStore::load(&path);
        assert_eq!(store.add("k", 50), 50);
        assert_eq!(store.add("k", -100), -50);
        assert_eq!(store.set("j", 999_999), 60_000);
        store.save(&path).unwrap();
        let back = OffsetStore::load(&path);
        assert_eq!(back.get("k"), -50);
        assert_eq!(back.get("j"), 60_000);
        let mut back = back;
        assert!(back.reset("k"));
        assert_eq!(back.get("k"), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn choice_store_roundtrip() {
        let dir = std::env::temp_dir().join(format!("overlayrics-choices-{}", std::process::id()));
        let path = dir.join("choices.json");
        let _ = std::fs::remove_dir_all(&dir);
        let mut store = ChoiceStore::load(&path);
        store.set("t1", TrackChoice::NoLyrics);
        store.set(
            "t2",
            TrackChoice::File {
                path: "/tmp/x.lrc".into(),
            },
        );
        store.save(&path).unwrap();
        let back = ChoiceStore::load(&path);
        assert!(matches!(back.get("t1"), Some(TrackChoice::NoLyrics)));
        assert!(matches!(back.get("t2"), Some(TrackChoice::File { .. })));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn output_learning_needs_three_coherent_tracks() {
        let mut learn = OutputLearning::default();
        assert_eq!(learn.learned_value_for("pipewire:sink"), None);
        // Two tracks are not enough.
        assert_eq!(learn.record("pipewire:sink", "t1", 40), 0);
        assert_eq!(learn.record("pipewire:sink", "t2", 50), 0);
        assert_eq!(learn.learned_value_for("pipewire:sink"), None);
        // Third coherent track: median of 40, 50, 60.
        assert_eq!(learn.record("pipewire:sink", "t3", 60), 50);
        assert_eq!(learn.learned_value_for("pipewire:sink"), Some(50));
        assert_eq!(learn.learned_for("pipewire:sink"), 50);
        assert_eq!(learn.tracks_for("pipewire:sink"), 3);
        // A later value on the same track replaces its sample.
        assert_eq!(learn.record("pipewire:sink", "t3", 70), 50);
        assert_eq!(learn.tracks_for("pipewire:sink"), 3);
        assert_eq!(learn.samples_for("pipewire:sink")[2].value_ms, 70);
        assert_eq!(learn.record("pipewire:sink", "t3", 60), 50);
        // Other outputs are independent; zero is a valid manual offset.
        assert_eq!(learn.learned_value_for("pipewire:other"), None);
        learn.record("pipewire:other", "t1", 0);
        learn.record("pipewire:other", "t2", 0);
        assert_eq!(learn.learned_value_for("pipewire:other"), None);
        learn.record("pipewire:other", "t3", 0);
        assert_eq!(learn.learned_value_for("pipewire:other"), Some(0));
        // Empty outputs or tracks are ignored.
        assert_eq!(learn.record("", "t1", 50), 0);
        assert_eq!(learn.record("pipewire:sink", "", 50), 50);
        assert_eq!(learn.tracks_for("pipewire:sink"), 3);
        assert!(learn.reset("pipewire:sink"));
        assert_eq!(learn.learned_value_for("pipewire:sink"), None);
        assert_eq!(learn.learned_for("pipewire:sink"), 0);
        assert!(!learn.reset("pipewire:sink"));
        learn.clear();
        assert_eq!(learn.learned_value_for("pipewire:other"), None);
    }

    #[test]
    fn output_learning_rejects_noise_incoherent_caps_and_removes_tracks() {
        let mut learn = OutputLearning::default();
        // Small values are coherent but collapse to zero after the noise floor.
        for (i, v) in [4, 6, 8].iter().enumerate() {
            learn.record("o", &format!("n{i}"), *v);
        }
        assert_eq!(learn.learned_value_for("o"), Some(0));
        assert_eq!(learn.learned_for("o"), 0);
        // Incoherent tracks: nothing learned.
        learn.clear();
        learn.record("o", "a", 300);
        learn.record("o", "b", -200);
        learn.record("o", "c", 20);
        assert_eq!(learn.learned_value_for("o"), None);
        // The median is capped to ±500 ms.
        learn.clear();
        learn.record("o", "a", 700);
        learn.record("o", "b", 800);
        learn.record("o", "c", 900);
        assert_eq!(learn.learned_value_for("o"), Some(LEARN_MAX_MS));
        learn.clear();
        learn.record("o", "a", -700);
        learn.record("o", "b", -800);
        learn.record("o", "c", -900);
        assert_eq!(learn.learned_value_for("o"), Some(-LEARN_MAX_MS));
        // Only the last five tracks are kept.
        learn.clear();
        learn.record("o", "a", 100);
        learn.record("o", "b", 100);
        learn.record("o", "c", 100);
        assert_eq!(learn.learned_value_for("o"), Some(100));
        learn.record("o", "d", 1);
        learn.record("o", "e", 2);
        learn.record("o", "f", 3);
        assert_eq!(learn.tracks_for("o"), LEARN_MAX_TRACKS);
        assert_eq!(learn.samples_for("o")[0].track, "b");
        // Samples b=100, c=100, d=1, e=2, f=3: median 3 -> noise floor,
        // still an active zero learned value.
        assert_eq!(learn.learned_value_for("o"), Some(0));
        // Removing a track recomputes the median (or clears the entry).
        assert!(learn.remove_track("o", "c"));
        assert_eq!(learn.tracks_for("o"), 4);
        assert!(!learn.remove_track("o", "c"));
        assert!(learn.remove_track("o", "b"));
        assert_eq!(learn.learned_value_for("o"), Some(0));
        assert!(learn.remove_track("o", "d"));
        assert_eq!(learn.learned_value_for("o"), None);
        assert!(learn.remove_track("o", "e"));
        assert!(learn.remove_track("o", "f"));
        assert!(!learn.remove_track("o", "f"));
        assert_eq!(learn.tracks_for("o"), 0);
    }

    #[test]
    fn output_learning_persists_and_tolerates_corruption() {
        let dir = std::env::temp_dir().join(format!("overlayrics-learn-{}", std::process::id()));
        let path = dir.join("output-offsets.json");
        let _ = std::fs::remove_dir_all(&dir);
        let mut learn = OutputLearning::load(&path);
        learn.record("pipewire:sink", "t1", 45);
        learn.record("pipewire:sink", "t2", 55);
        learn.record("pipewire:sink", "t3", 50);
        learn.save(&path).unwrap();
        let back = OutputLearning::load(&path);
        assert_eq!(back.learned_value_for("pipewire:sink"), Some(50));
        assert_eq!(back.tracks_for("pipewire:sink"), 3);
        assert_eq!(back.samples_for("pipewire:sink")[2].value_ms, 50);
        // Derived fields are recomputed from the samples on load.
        std::fs::write(
            &path,
            r#"{"outputs":{"o":{"learned_ms":999,"samples":[{"track":"a","value_ms":40},{"track":"b","value_ms":50},{"track":"c","value_ms":60}]}}}"#,
        )
        .unwrap();
        let rebuilt = OutputLearning::load(&path);
        assert_eq!(rebuilt.learned_value_for("o"), Some(50));
        std::fs::write(&path, "{broken").unwrap();
        let broken = OutputLearning::load(&path);
        assert_eq!(broken.learned_value_for("pipewire:sink"), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn bytes_hex_helper() {
        assert_eq!(bytes_to_hex_opt(&[0, 255]), "00ff");
        let _ = PathBuf::new();
    }
}
