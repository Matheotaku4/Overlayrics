//! Unified lyrics model shared by every parser and by the renderer.

use serde::{Deserialize, Serialize};

/// Precision of the timings contained in a [`LyricsDoc`].
///
/// The order matters: a higher variant is always preferred over a lower one
/// when several providers return lyrics for the same track.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Default,
)]
#[serde(rename_all = "snake_case")]
pub enum SyncLevel {
    /// No timing at all.
    #[default]
    Plain,
    /// One timestamp per line.
    Line,
    /// One timestamp per word (enhanced LRC, TTML word timing).
    Word,
    /// Timestamps per syllable (TTML syllable timing).
    Syllable,
}

impl SyncLevel {
    pub fn label(self) -> &'static str {
        match self {
            SyncLevel::Plain => "texte simple",
            SyncLevel::Line => "ligne",
            SyncLevel::Word => "mot",
            SyncLevel::Syllable => "syllabe",
        }
    }

    pub fn is_synced(self) -> bool {
        self != SyncLevel::Plain
    }

    /// Higher is better. Used to sort candidates.
    pub fn rank(self) -> u8 {
        match self {
            SyncLevel::Plain => 0,
            SyncLevel::Line => 1,
            SyncLevel::Word => 2,
            SyncLevel::Syllable => 3,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum LyricsFormat {
    #[default]
    Plain,
    Lrc,
    EnhancedLrc,
    Ttml,
    /// Canonical JSON timeline of the LyricsPlus backend (YouLyPlus).
    Kpoe,
}

impl LyricsFormat {
    pub fn label(self) -> &'static str {
        match self {
            LyricsFormat::Plain => "texte",
            LyricsFormat::Lrc => "LRC",
            LyricsFormat::EnhancedLrc => "LRC enrichi",
            LyricsFormat::Ttml => "TTML",
            LyricsFormat::Kpoe => "KPoe",
        }
    }
}

/// Attribution that stays visible when lyrics come from Unison, YouLyPlus or
/// lrc.red.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceCredit {
    /// Service name, e.g. `Unison`.
    pub service: String,
    /// Public page of the lyrics on the service.
    pub url: String,
    /// Name of the contributor who submitted the lyrics.
    pub submitter: Option<String>,
    /// Public profile of the contributor.
    pub submitter_url: Option<String>,
}

impl SourceCredit {
    /// Text shown at the end of the lyrics, e.g. `Lyrics from Unison · submitted by boidu`.
    pub fn text(&self) -> String {
        match &self.submitter {
            Some(name) if !name.trim().is_empty() => {
                format!(
                    "Lyrics from {} · submitted by {}",
                    self.service,
                    name.trim()
                )
            }
            _ => format!("Lyrics from {}", self.service),
        }
    }
}

/// A timed musical break inserted between two lyric lines.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstrumentalGap {
    pub start_ms: u64,
    pub end_ms: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum LineKind {
    #[default]
    Lyrics,
    Instrumental,
}

/// A single timed syllable (or timed word when the provider has no syllables).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LyricPart {
    pub text: String,
    pub start_ms: u64,
    pub end_ms: u64,
    /// `false` for literal text that had no timestamp in the source (for
    /// example a closing parenthesis outside of the timed spans). Such a part
    /// inherits the timing of the word that contains it.
    #[serde(default = "default_true")]
    pub timed: bool,
}

fn default_true() -> bool {
    true
}

impl LyricPart {
    pub fn new(text: impl Into<String>, start_ms: u64, end_ms: u64) -> Self {
        Self {
            text: text.into(),
            start_ms,
            end_ms,
            timed: true,
        }
    }

    pub fn literal(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            start_ms: 0,
            end_ms: 0,
            timed: false,
        }
    }
}

/// A word made of one or more timed parts.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LyricWord {
    pub text: String,
    pub start_ms: u64,
    pub end_ms: u64,
    /// Empty when the source only has line-level timing. The renderer then
    /// treats the whole line as a single timed unit.
    #[serde(default)]
    pub parts: Vec<LyricPart>,
}

impl LyricWord {
    pub fn has_parts(&self) -> bool {
        self.parts.iter().any(|p| p.timed)
    }
}

/// One lyric line (or an instrumental break).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LyricLine {
    pub start_ms: u64,
    pub end_ms: u64,
    /// Raw agent identifier (`v1`, `v2`, `voice1`, ...).
    #[serde(default)]
    pub agent: Option<String>,
    /// Resolved singer name from TTML metadata, when available.
    #[serde(default)]
    pub singer: Option<String>,
    #[serde(default)]
    pub kind: LineKind,
    /// Main vocal words.
    #[serde(default)]
    pub words: Vec<LyricWord>,
    /// Background vocals attached to this line (TTML `ttm:role="x-bg"`).
    #[serde(default)]
    pub background: Vec<LyricWord>,
    /// Plain text of the main words.
    #[serde(default)]
    pub text: String,
    /// Plain text of the background words.
    #[serde(default)]
    pub bg_text: String,
}

impl LyricLine {
    pub fn instrumental(start_ms: u64, end_ms: u64) -> Self {
        Self {
            start_ms,
            end_ms,
            agent: None,
            singer: None,
            kind: LineKind::Instrumental,
            words: Vec::new(),
            background: Vec::new(),
            text: String::new(),
            bg_text: String::new(),
        }
    }

    pub fn is_instrumental(&self) -> bool {
        self.kind == LineKind::Instrumental
    }

    /// Returns the word containing `t_ms`, or the closest one.
    pub fn word_index_at(&self, t_ms: u64) -> Option<usize> {
        if self.words.is_empty() {
            return None;
        }
        let mut idx = 0;
        for (i, w) in self.words.iter().enumerate() {
            if w.start_ms <= t_ms {
                idx = i;
            } else {
                break;
            }
        }
        Some(idx)
    }
}

/// Complete lyrics document for one track.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LyricsDoc {
    /// Machine identifier of the source (`betterlyrics`, `unison`, `lrclib`,
    /// `youlyplus`, `lrcred`, `file`, `none`).
    pub source: String,
    /// Human readable source name.
    pub source_label: String,
    pub format: LyricsFormat,
    pub sync: SyncLevel,
    pub lines: Vec<LyricLine>,
    #[serde(default)]
    pub language: Option<String>,
    #[serde(default)]
    pub rtl: bool,
    #[serde(default)]
    pub credit: Option<SourceCredit>,
    /// The provider states that the track has no vocals at all.
    #[serde(default)]
    pub instrumental_only: bool,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub artist: Option<String>,
    #[serde(default)]
    pub album: Option<String>,
    #[serde(default)]
    pub duration_ms: Option<u64>,
    /// Detection of a duet: at least two different lead singers.
    #[serde(default)]
    pub duet: bool,
    /// Agent id used by the main singer (`v1` most of the time).
    #[serde(default)]
    pub primary_agent: Option<String>,
}

impl Default for LyricsDoc {
    fn default() -> Self {
        Self {
            source: String::new(),
            source_label: String::new(),
            format: LyricsFormat::Plain,
            sync: SyncLevel::Plain,
            lines: Vec::new(),
            language: None,
            rtl: false,
            credit: None,
            instrumental_only: false,
            title: None,
            artist: None,
            album: None,
            duration_ms: None,
            duet: false,
            primary_agent: None,
        }
    }
}

impl LyricsDoc {
    /// Index of the line that is being sung at `t_ms`, if any.
    ///
    /// Returns `None` before the first line. After the end of a line and
    /// before the next one, the line that just ended is still returned only
    /// while `t_ms` is inside its `[start_ms, end_ms]` range; in a gap, the
    /// previous line stays active so the overlay does not flicker between
    /// lines.
    pub fn active_line(&self, t_ms: u64) -> Option<usize> {
        if self.lines.is_empty() {
            return None;
        }
        let idx = self.lines.partition_point(|l| l.start_ms <= t_ms);
        if idx == 0 {
            return None;
        }
        let i = idx - 1;
        if !self.sync.is_synced() {
            return None;
        }
        Some(i)
    }

    /// Total duration covered by the lines.
    pub fn last_end_ms(&self) -> u64 {
        self.lines.iter().map(|l| l.end_ms).max().unwrap_or(0)
    }

    /// Intro, interlude and outro gaps long enough to show animated dots.
    pub fn instrumental_gaps(
        &self,
        min_gap_ms: u64,
        track_duration_ms: Option<u64>,
    ) -> Vec<InstrumentalGap> {
        if !self.sync.is_synced() || self.instrumental_only {
            return Vec::new();
        }
        let mut gaps = Vec::new();
        let mut cursor = 0u64;
        for line in &self.lines {
            if line.is_instrumental() {
                cursor = cursor.max(line.end_ms);
                continue;
            }
            if line.start_ms > cursor && line.start_ms - cursor >= min_gap_ms {
                gaps.push(InstrumentalGap {
                    start_ms: cursor,
                    end_ms: line.start_ms,
                });
            }
            cursor = cursor.max(line.end_ms);
        }
        if let Some(dur) = track_duration_ms {
            if dur > cursor && dur - cursor >= min_gap_ms {
                gaps.push(InstrumentalGap {
                    start_ms: cursor,
                    end_ms: dur,
                });
            }
        }
        gaps
    }

    /// Short plain-text excerpt for candidate lists.
    pub fn preview(&self, max_lines: usize) -> String {
        let mut out = Vec::new();
        for line in &self.lines {
            if line.is_instrumental() {
                continue;
            }
            let t = line.text.trim();
            if t.is_empty() {
                continue;
            }
            out.push(t.to_string());
            if out.len() >= max_lines {
                break;
            }
        }
        out.join("\n")
    }

    /// Recompute derived fields (`text`, `bg_text`, word ranges, duet info).
    pub fn refresh_derived(&mut self) {
        for line in &mut self.lines {
            if line.is_instrumental() {
                continue;
            }
            for w in line.words.iter_mut().chain(line.background.iter_mut()) {
                if !w.parts.is_empty() {
                    w.text = w.parts.iter().map(|p| p.text.as_str()).collect::<String>();
                }
                if let Some(first) = w.parts.iter().find(|p| p.timed) {
                    w.start_ms = first.start_ms;
                    w.end_ms = w
                        .parts
                        .iter()
                        .filter(|p| p.timed)
                        .map(|p| p.end_ms)
                        .max()
                        .unwrap_or(first.end_ms);
                }
                if w.end_ms < w.start_ms {
                    w.end_ms = w.start_ms;
                }
            }
            let text = line
                .words
                .iter()
                .map(|w| w.text.as_str())
                .collect::<Vec<_>>()
                .join(" ");
            let bg_text = line
                .background
                .iter()
                .map(|w| w.text.as_str())
                .collect::<Vec<_>>()
                .join(" ");
            line.text = collapse_spaces(&text);
            line.bg_text = collapse_spaces(&bg_text);
        }
        self.detect_duet();
    }

    fn detect_duet(&mut self) {
        let mut counts: Vec<(String, usize)> = Vec::new();
        for line in &self.lines {
            let Some(agent) = &line.agent else { continue };
            if is_group_agent(agent) {
                continue;
            }
            match counts.iter_mut().find(|(a, _)| a == agent) {
                Some((_, n)) => *n += 1,
                None => counts.push((agent.clone(), 1)),
            }
        }
        // `v1` is the main singer by convention in TTML files.
        let primary = counts
            .iter()
            .find(|(a, _)| a == "v1")
            .or_else(|| counts.iter().max_by_key(|(_, n)| *n))
            .map(|(a, _)| a.clone());
        self.duet = counts.len() >= 2;
        self.primary_agent = primary;
    }

    pub fn is_secondary_singer(&self, line: &LyricLine) -> bool {
        if !self.duet {
            return false;
        }
        match (&line.agent, &self.primary_agent) {
            (Some(a), Some(p)) => a != p && !is_group_agent(a),
            _ => false,
        }
    }
}

/// Agent ids such as `v1000` (group) and `v2000` (other) sing together with
/// everyone else; they never trigger duet alignment on their own.
pub fn is_group_agent(agent: &str) -> bool {
    matches!(agent, "v1000" | "v2000")
}

pub fn collapse_spaces(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut last_space = false;
    for ch in s.trim().chars() {
        if ch.is_whitespace() {
            if !last_space {
                out.push(' ');
            }
            last_space = true;
        } else {
            out.push(ch);
            last_space = false;
        }
    }
    out
}

/// Insertion of instrumental markers when building a document.
pub fn insert_instrumental_lines(lines: &mut Vec<LyricLine>, min_gap_ms: u64) {
    if lines.is_empty() || min_gap_ms == 0 {
        return;
    }
    let mut out: Vec<LyricLine> = Vec::with_capacity(lines.len() + 4);
    let mut cursor = lines[0].start_ms;
    for line in lines.drain(..) {
        if line.is_instrumental() {
            out.push(line);
            continue;
        }
        if line.start_ms > cursor && line.start_ms - cursor >= min_gap_ms {
            out.push(LyricLine::instrumental(cursor, line.start_ms));
        }
        cursor = cursor.max(line.end_ms);
        out.push(line);
    }
    *lines = out;
}

/// Information about the currently playing track, as seen by the UI.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct TrackInfo {
    pub title: String,
    pub artist: String,
    #[serde(default)]
    pub album: String,
    #[serde(default)]
    pub duration_ms: Option<u64>,
    /// Cover URL reported by the player (`mpris:artUrl` or BlueZ `Image`).
    #[serde(default)]
    pub art_url: Option<String>,
    /// Player bus name or BlueZ object path, used to remember manual choices.
    #[serde(default)]
    pub player: String,
}

impl TrackInfo {
    pub fn is_empty(&self) -> bool {
        self.title.trim().is_empty() && self.artist.trim().is_empty()
    }

    /// Stable identity used for caches, manual choices and per-track offsets.
    pub fn key(&self) -> String {
        crate::clean::track_key(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn active_line_tracks_start_times() {
        let mut doc = LyricsDoc {
            sync: SyncLevel::Line,
            ..Default::default()
        };
        doc.lines = vec![
            LyricLine::instrumental(0, 0),
            LyricLine {
                start_ms: 1000,
                end_ms: 2000,
                kind: LineKind::Lyrics,
                words: vec![LyricWord {
                    text: "a".into(),
                    start_ms: 1000,
                    end_ms: 2000,
                    parts: vec![],
                }],
                text: "a".into(),
                agent: Some("v1".into()),
                singer: None,
                background: vec![],
                bg_text: String::new(),
            },
            LyricLine {
                start_ms: 3000,
                end_ms: 4000,
                kind: LineKind::Lyrics,
                words: vec![LyricWord {
                    text: "b".into(),
                    start_ms: 3000,
                    end_ms: 4000,
                    parts: vec![],
                }],
                text: "b".into(),
                agent: Some("v2".into()),
                singer: None,
                background: vec![],
                bg_text: String::new(),
            },
        ];
        doc.lines.remove(0);
        doc.refresh_derived();
        assert_eq!(doc.active_line(500), None);
        assert_eq!(doc.active_line(1000), Some(0));
        assert_eq!(doc.active_line(2999), Some(0));
        assert_eq!(doc.active_line(3000), Some(1));
        assert!(doc.duet);
        assert_eq!(doc.primary_agent.as_deref(), Some("v1"));
        assert!(doc.is_secondary_singer(&doc.lines[1]));
        assert!(!doc.is_secondary_singer(&doc.lines[0]));
    }

    #[test]
    fn instrumental_gaps_cover_intro_interlude_and_outro() {
        let mut doc = LyricsDoc {
            sync: SyncLevel::Line,
            ..Default::default()
        };
        doc.lines = vec![
            LyricLine {
                start_ms: 9_000,
                end_ms: 12_000,
                text: "a".into(),
                ..LyricLine::instrumental(0, 0)
            },
            LyricLine {
                start_ms: 20_000,
                end_ms: 23_000,
                text: "b".into(),
                ..LyricLine::instrumental(0, 0)
            },
        ];
        doc.lines[0].kind = LineKind::Lyrics;
        doc.lines[1].kind = LineKind::Lyrics;
        let gaps = doc.instrumental_gaps(6_000, Some(32_000));
        assert_eq!(
            gaps,
            vec![
                InstrumentalGap {
                    start_ms: 0,
                    end_ms: 9_000
                },
                InstrumentalGap {
                    start_ms: 12_000,
                    end_ms: 20_000
                },
                InstrumentalGap {
                    start_ms: 23_000,
                    end_ms: 32_000
                },
            ]
        );
    }
}
