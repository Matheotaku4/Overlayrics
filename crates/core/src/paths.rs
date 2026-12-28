//! XDG paths for configuration, cache and runtime socket.

use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct Paths {
    pub config_dir: PathBuf,
    pub cache_dir: PathBuf,
    pub runtime_dir: PathBuf,
    pub config_file: PathBuf,
    pub lyrics_cache_dir: PathBuf,
    pub covers_cache_dir: PathBuf,
    pub offsets_file: PathBuf,
    pub output_offsets_file: PathBuf,
    pub choices_file: PathBuf,
    pub socket_file: PathBuf,
}

impl Paths {
    /// Discover XDG directories. `OVERLAYRICS_CONFIG_DIR` and
    /// `OVERLAYRICS_CACHE_DIR` override the default locations (handy for tests
    /// and portable runs).
    pub fn discover() -> Self {
        let config_dir = std::env::var_os("OVERLAYRICS_CONFIG_DIR")
            .map(PathBuf::from)
            .or_else(|| dirs::config_dir().map(|d| d.join("overlayrics")))
            .unwrap_or_else(|| PathBuf::from(".config/overlayrics"));
        let cache_dir = std::env::var_os("OVERLAYRICS_CACHE_DIR")
            .map(PathBuf::from)
            .or_else(|| dirs::cache_dir().map(|d| d.join("overlayrics")))
            .unwrap_or_else(|| PathBuf::from(".cache/overlayrics"));
        let runtime_dir = runtime_base(&config_dir);
        Self::from_dirs(config_dir, cache_dir, runtime_dir)
    }

    pub fn from_dirs(config_dir: PathBuf, cache_dir: PathBuf, runtime_dir: PathBuf) -> Self {
        let config_file = config_dir.join("config.toml");
        let lyrics_cache_dir = cache_dir.join("lyrics");
        let covers_cache_dir = cache_dir.join("covers");
        let offsets_file = cache_dir.join("track-offsets.json");
        let output_offsets_file = cache_dir.join("output-offsets.json");
        let choices_file = cache_dir.join("choices.json");
        let socket_file = runtime_dir.join("daemon.sock");
        Self {
            config_dir,
            cache_dir,
            runtime_dir,
            config_file,
            lyrics_cache_dir,
            covers_cache_dir,
            offsets_file,
            output_offsets_file,
            choices_file,
            socket_file,
        }
    }

    /// Create the directories that must exist before running.
    pub fn ensure_dirs(&self) -> std::io::Result<()> {
        std::fs::create_dir_all(&self.config_dir)?;
        std::fs::create_dir_all(&self.cache_dir)?;
        std::fs::create_dir_all(&self.lyrics_cache_dir)?;
        std::fs::create_dir_all(&self.covers_cache_dir)?;
        std::fs::create_dir_all(&self.runtime_dir)?;
        Ok(())
    }

    /// Autostart desktop file (`$XDG_CONFIG_HOME/autostart/overlayrics.desktop`).
    pub fn autostart_file(&self) -> PathBuf {
        self.config_dir
            .parent()
            .map(|p| p.join("autostart"))
            .unwrap_or_else(|| self.config_dir.clone())
            .join("overlayrics.desktop")
    }
}

fn runtime_base(_config_dir: &Path) -> PathBuf {
    if let Some(dir) = std::env::var_os("XDG_RUNTIME_DIR") {
        let p = PathBuf::from(dir);
        if !p.as_os_str().is_empty() {
            return p.join("overlayrics");
        }
    }
    let uid = unsafe { libc_getuid() };
    std::env::temp_dir().join(format!("overlayrics-{uid}"))
}

extern "C" {
    #[link_name = "getuid"]
    fn libc_getuid() -> u32;
}

pub fn hex_encode(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        s.push_str(&format!("{b:02x}"));
    }
    s
}

pub fn hex_decode(s: &str) -> Option<Vec<u8>> {
    if s.len() % 2 != 0 {
        return None;
    }
    let mut out = Vec::with_capacity(s.len() / 2);
    let bytes = s.as_bytes();
    for i in (0..bytes.len()).step_by(2) {
        let hi = (bytes[i] as char).to_digit(16)?;
        let lo = (bytes[i + 1] as char).to_digit(16)?;
        out.push((hi * 16 + lo) as u8);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_layout() {
        let p = Paths::from_dirs(
            PathBuf::from("/c"),
            PathBuf::from("/k"),
            PathBuf::from("/r"),
        );
        assert_eq!(p.config_file, PathBuf::from("/c/config.toml"));
        assert_eq!(p.socket_file, PathBuf::from("/r/daemon.sock"));
        assert_eq!(
            p.output_offsets_file,
            PathBuf::from("/k/output-offsets.json")
        );
        assert_eq!(p.lyrics_cache_dir, PathBuf::from("/k/lyrics"));
        assert_eq!(
            p.autostart_file(),
            PathBuf::from("/autostart/overlayrics.desktop")
        );
    }

    #[test]
    fn hex_roundtrip() {
        let data = b"hello\x00\xff";
        let s = hex_encode(data);
        assert_eq!(hex_decode(&s).unwrap(), data);
        assert!(hex_decode("abc").is_none());
    }
}
