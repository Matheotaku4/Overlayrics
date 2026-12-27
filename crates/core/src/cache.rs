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
    fn bytes_hex_helper() {
        assert_eq!(bytes_to_hex_opt(&[0, 255]), "00ff");
        let _ = PathBuf::new();
    }
}
