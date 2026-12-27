//! Metadata cleanup and matching between what the player exposes and what
//! lyrics databases return.

use crate::model::TrackInfo;

/// Keywords that mark a bracketed segment of a title as noise.
const NOISE_KEYWORDS: &[&str] = &[
    "official",
    "video",
    "vidéo",
    "audio",
    "lyric",
    "lyrics",
    "paroles",
    "visualizer",
    "visualiser",
    "music video",
    "clip officiel",
    "clip",
    "m/v",
    "mv",
    "hd",
    "hq",
    "4k",
    "8k",
    "1080p",
    "720p",
    "remaster",
    "remastered",
    "remasterisé",
    "topic",
    "explicit",
    "clean",
    "censored",
    "color coded",
    "lyric video",
    "full song",
    "full audio",
    "audio only",
    "mono",
    "stereo",
    "feat",
    "ft.",
    "ft ",
    "featuring",
    "with ",
];

/// Trailing decorations after a ` - ` separator.
const DASH_NOISE: &[&str] = &[
    "official video",
    "official music video",
    "official audio",
    "official lyric video",
    "lyric video",
    "lyrics",
    "audio",
    "visualizer",
    "remaster",
    "remastered",
    "remastered 2011",
    "topic",
    "vevo",
    "clip officiel",
    "music video",
    "mv",
];

/// Clean a track title: removes `(Official Video)`, `[Remastered]`, `feat. …`,
/// `- Topic`, etc. Keeps meaningful qualifiers such as `(Live)` or `(Acoustic)`
/// because they lead to different recordings and different lyrics.
pub fn clean_title(raw: &str) -> String {
    let mut s = raw.trim().to_string();

    // Remove bracketed noise segments, innermost first, for (), [] and full-width （）.
    loop {
        let before = s.clone();
        s = remove_noise_brackets(&s, '(', ')');
        s = remove_noise_brackets(&s, '[', ']');
        s = remove_noise_brackets(&s, '（', '）');
        if s == before {
            break;
        }
    }

    // Remove trailing "feat. X" without brackets.
    s = strip_trailing_feat(&s);

    // Remove " - Topic", " - Remastered 2011", " - Official Video", etc.
    s = strip_dash_noise(&s);

    // Remove a trailing VEVO / Topic glued to the artist or title.
    for suffix in [" - Topic", " - topic", "- Topic", "VEVO"] {
        if let Some(stripped) = s.strip_suffix(suffix) {
            s = stripped.trim().to_string();
        }
    }

    s = collapse_ws(&s);
    s = s
        .trim_matches(|c: char| {
            c.is_whitespace() || matches!(c, '-' | '–' | '—' | '|' | ':' | ',' | '.')
        })
        .to_string();
    collapse_ws(&s)
}

/// Clean an artist name: `Artist - Topic` becomes `Artist`.
pub fn clean_artist(raw: &str) -> String {
    let mut s = raw.trim().to_string();
    for suffix in [
        " - Topic", " - topic", "- Topic", " - VEVO", " VEVO", "VEVO",
    ] {
        if let Some(stripped) = s.strip_suffix(suffix) {
            s = stripped.trim().to_string();
        }
    }
    collapse_ws(&s)
}

fn remove_noise_brackets(s: &str, open: char, close: char) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    loop {
        let Some(start) = rest.find(open) else {
            out.push_str(rest);
            break;
        };
        let after = &rest[start + open.len_utf8()..];
        let Some(rel_end) = after.find(close) else {
            // Unbalanced bracket: keep the text as is.
            out.push_str(rest);
            break;
        };
        let inner = &after[..rel_end];
        let end = start + open.len_utf8() + rel_end + close.len_utf8();
        let lower = inner.to_lowercase();
        let is_noise = NOISE_KEYWORDS.iter().any(|k| lower.contains(k));
        out.push_str(&rest[..start]);
        if !is_noise {
            out.push_str(&rest[start..end]);
        }
        rest = &rest[end..];
    }
    out
}

fn strip_trailing_feat(s: &str) -> String {
    let lower = s.to_lowercase();
    let markers = [
        " feat. ",
        " feat ",
        " ft. ",
        " ft ",
        " featuring ",
        " with ",
        " x ",
    ];
    // Only strip when the marker is in the second half of the title: an artist
    // named "With Confidence" should not lose its name.
    let mut best: Option<usize> = None;
    for m in markers {
        if let Some(pos) = lower.rfind(m) {
            if pos > lower.len() / 3 {
                best = Some(best.map_or(pos, |b: usize| b.min(pos)));
            }
        }
    }
    match best {
        Some(pos) => s[..pos].trim().to_string(),
        None => s.to_string(),
    }
}

fn strip_dash_noise(s: &str) -> String {
    let lower = s.to_lowercase();
    let mut cut: Option<usize> = None;
    for sep in [" - ", " – ", " — ", " | "] {
        if let Some(pos) = lower.rfind(sep) {
            let tail = lower[pos + sep.len()..].trim();
            let noisy = DASH_NOISE.iter().any(|n| {
                tail == *n
                    || tail.starts_with(&format!("{n} "))
                    || tail.starts_with(&format!("{n} 20"))
            });
            if noisy {
                cut = Some(cut.map_or(pos, |c: usize| c.min(pos)));
            }
        }
    }
    match cut {
        Some(pos) => s[..pos].trim().to_string(),
        None => s.to_string(),
    }
}

pub fn collapse_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Comparison form: lowercase, without punctuation or diacritics on Latin
/// letters, whitespace collapsed. Non-Latin scripts are kept intact.
pub fn normalize(s: &str) -> String {
    let lower = s.to_lowercase();
    let mut out = String::with_capacity(lower.len());
    let mut last_space = true;
    for ch in lower.chars() {
        let mapped = deaccent(ch);
        if mapped.is_alphanumeric() {
            for c in mapped.to_lowercase() {
                out.push(c);
            }
            last_space = false;
        } else if !last_space {
            out.push(' ');
            last_space = true;
        }
    }
    out.trim().to_string()
}

fn deaccent(ch: char) -> char {
    match ch {
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' => 'a',
        'ç' => 'c',
        'è' | 'é' | 'ê' | 'ë' | 'ē' => 'e',
        'ì' | 'í' | 'î' | 'ï' | 'ī' => 'i',
        'ñ' => 'n',
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'ō' => 'o',
        'ù' | 'ú' | 'û' | 'ü' | 'ū' => 'u',
        'ý' | 'ÿ' => 'y',
        'ł' => 'l',
        'œ' => 'o',
        'æ' => 'a',
        other => other,
    }
}

fn tokens(s: &str) -> Vec<String> {
    normalize(s)
        .split_whitespace()
        .map(|t| t.to_string())
        .collect()
}

/// Similarity between two strings in `[0, 1]`.
pub fn text_similarity(a: &str, b: &str) -> f32 {
    let na = normalize(a);
    let nb = normalize(b);
    if na.is_empty() || nb.is_empty() {
        return 0.0;
    }
    if na == nb {
        return 1.0;
    }
    // One contains the other as a whole phrase.
    if na.starts_with(&nb) || nb.starts_with(&na) || na.contains(&nb) || nb.contains(&na) {
        let ratio = na.len().min(nb.len()) as f32 / na.len().max(nb.len()) as f32;
        if ratio > 0.6 {
            return 0.95;
        }
    }
    let ta = tokens(&na);
    let tb = tokens(&nb);
    if ta.is_empty() || tb.is_empty() {
        return 0.0;
    }
    let mut inter = 0usize;
    let mut used = vec![false; tb.len()];
    for x in &ta {
        if let Some(pos) = tb.iter().enumerate().position(|(i, y)| !used[i] && y == x) {
            used[pos] = true;
            inter += 1;
        }
    }
    let union = ta.len() + tb.len() - inter;
    if union == 0 {
        return 0.0;
    }
    // Token Dice coefficient is gentler than Jaccard for long titles.
    2.0 * inter as f32 / (ta.len() + tb.len()) as f32
}

/// Similarity between two artist strings. Handles featured artists and lists:
/// `Justice, Connan Mockasin` matches `Justice`.
pub fn artist_similarity(a: &str, b: &str) -> f32 {
    let parts_a = split_artists(a);
    let parts_b = split_artists(b);
    if parts_a.is_empty() || parts_b.is_empty() {
        return 0.0;
    }
    let na = parts_a.join(" ");
    let nb = parts_b.join(" ");
    if na == nb {
        return 1.0;
    }
    let mut best = text_similarity(&na, &nb);
    // Compare every credited artist of one side with every artist of the other
    // side: "Justice" matches "Justice, Connan Mockasin".
    for pa in &parts_a {
        for pb in &parts_b {
            let sim = if pa == pb {
                1.0
            } else {
                text_similarity(pa, pb)
            };
            if sim > best {
                best = sim;
            }
        }
    }
    // Token overlap across the whole credit list ("Daft Punk" in
    // "Daft Punk, Pharrell Williams").
    let tokens_b: Vec<&str> = nb.split_whitespace().collect();
    let tokens_a: Vec<&str> = na.split_whitespace().collect();
    let shared = tokens_a.iter().filter(|t| tokens_b.contains(t)).count();
    let token_score = shared as f32 / tokens_a.len().max(tokens_b.len()).max(1) as f32;
    best.max(token_score * 0.9)
}

/// Split an artist credit into normalized individual artists.
fn split_artists(raw: &str) -> Vec<String> {
    let cleaned = clean_artist(raw).to_lowercase();
    // Everything after a feature marker is a separate artist.
    let mut base = cleaned.as_str();
    for marker in [
        " feat. ",
        " feat ",
        " ft. ",
        " ft ",
        " featuring ",
        " with ",
    ] {
        if let Some(pos) = base.find(marker) {
            base = &base[..pos];
        }
    }
    let mut out = Vec::new();
    for chunk in base.split([',', '&', '/', ';', '|']) {
        for sub in chunk.split(" x ") {
            let n = normalize(sub);
            if !n.is_empty() && !out.contains(&n) {
                out.push(n);
            }
        }
    }
    out
}

/// Duration tolerance policy.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum DurationFit {
    /// Within 2 seconds (LRCLIB `/api/get` rule).
    Close,
    /// Within 5 seconds.
    Acceptable,
    /// Within 10 seconds.
    Loose,
    /// More than 10 seconds apart, or unknown.
    Bad,
    /// One side has no duration.
    Unknown,
}

pub fn duration_fit(a_ms: Option<u64>, b_ms: Option<u64>) -> DurationFit {
    match (a_ms, b_ms) {
        (Some(a), Some(b)) if b > 0 => {
            let diff = a.abs_diff(b);
            if diff <= 2_000 {
                DurationFit::Close
            } else if diff <= 5_000 {
                DurationFit::Acceptable
            } else if diff <= 10_000 {
                DurationFit::Loose
            } else {
                DurationFit::Bad
            }
        }
        _ => DurationFit::Unknown,
    }
}

/// Result of comparing a lyrics candidate with the playing track.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MatchScore {
    pub title: f32,
    pub artist: f32,
    pub duration: f32,
    pub total: f32,
    pub valid: bool,
}

/// Score a candidate. A candidate is rejected when the title is unrelated, when
/// the artist clearly differs, or when the duration is more than 10 s away.
pub fn match_score(
    track: &TrackInfo,
    title: &str,
    artist: &str,
    duration_ms: Option<u64>,
) -> MatchScore {
    let title_sim = text_similarity(&clean_title(title), &clean_title(&track.title));
    let artist_sim = artist_similarity(artist, &track.artist);
    let fit = duration_fit(track.duration_ms, duration_ms);
    let duration_score = match fit {
        DurationFit::Close => 1.0,
        DurationFit::Acceptable => 0.75,
        DurationFit::Loose => 0.35,
        DurationFit::Bad => 0.0,
        DurationFit::Unknown => 0.6,
    };
    let duration_ok = !matches!(fit, DurationFit::Bad);
    let artist_ok = if track.artist.trim().is_empty() || artist.trim().is_empty() {
        true
    } else {
        artist_sim >= 0.34
    };
    let title_ok = title_sim >= 0.6;
    let valid = title_ok && artist_ok && duration_ok;
    let total = 0.45 * title_sim + 0.25 * artist_sim + 0.30 * duration_score;
    MatchScore {
        title: title_sim,
        artist: artist_sim,
        duration: duration_score,
        total,
        valid,
    }
}

/// File-system friendly cache key for a track.
pub fn track_key(track: &TrackInfo) -> String {
    let title = normalize(&clean_title(&track.title));
    let artist = normalize(&clean_artist(&track.artist));
    let album = normalize(&track.album);
    let dur_bucket = track.duration_ms.unwrap_or(0) / 2000;
    let raw = format!("{title}|{artist}|{album}|{dur_bucket}");
    let hash = fnv1a64(raw.as_bytes());
    let slug_src = if title.is_empty() { "track" } else { &title };
    let mut slug: String = slug_src
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .take(28)
        .collect();
    if slug.is_empty() {
        slug.push_str("track");
    }
    let artist_slug: String = artist
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .take(14)
        .collect();
    if artist_slug.is_empty() {
        format!("{slug}-{hash:016x}")
    } else {
        format!("{slug}-{artist_slug}-{hash:016x}")
    }
}

pub fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for b in bytes {
        hash ^= *b as u64;
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::TrackInfo;

    #[test]
    fn cleans_noisy_titles() {
        assert_eq!(
            clean_title("Never Gonna Give You Up (Official Video)"),
            "Never Gonna Give You Up"
        );
        assert_eq!(
            clean_title("Blinding Lights [Official Audio]"),
            "Blinding Lights"
        );
        assert_eq!(clean_title("Levitating (feat. DaBaby)"), "Levitating");
        assert_eq!(
            clean_title("Bohemian Rhapsody (Remastered 2011)"),
            "Bohemian Rhapsody"
        );
        assert_eq!(
            clean_title("Daft Punk - Get Lucky (Official Audio) ft. Pharrell Williams"),
            "Daft Punk - Get Lucky"
        );
        assert_eq!(clean_title("Some Song (Live)"), "Some Song (Live)");
        assert_eq!(clean_title("日本歌曲 (Official Video)"), "日本歌曲");
        assert_eq!(clean_title("Song - Remastered 2015"), "Song");
        assert_eq!(clean_title("Song - Topic"), "Song");
    }

    #[test]
    fn cleans_artists() {
        assert_eq!(clean_artist("Daft Punk - Topic"), "Daft Punk");
        assert_eq!(clean_artist("BeyoncéVEVO"), "Beyoncé");
        assert_eq!(
            clean_artist("Justice, Connan Mockasin"),
            "Justice, Connan Mockasin"
        );
    }

    #[test]
    fn key_is_stable_and_unique() {
        let a = TrackInfo {
            title: "Explorer (Official Video)".into(),
            artist: "Justice".into(),
            album: "Hyperdrama".into(),
            duration_ms: Some(249_000),
            ..Default::default()
        };
        let b = TrackInfo {
            title: "Explorer".into(),
            artist: "Justice - Topic".into(),
            album: "Hyperdrama".into(),
            duration_ms: Some(249_400),
            ..Default::default()
        };
        let c = TrackInfo {
            title: "Explorer".into(),
            artist: "Justice".into(),
            album: "Other".into(),
            duration_ms: Some(249_000),
            ..Default::default()
        };
        assert_eq!(a.key(), b.key());
        assert_ne!(a.key(), c.key());
        assert!(a
            .key()
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '-'));
    }

    #[test]
    fn scores_metadata() {
        let track = TrackInfo {
            title: "I Want to Live".into(),
            artist: "Borislav Slavov".into(),
            album: "Baldur's Gate 3".into(),
            duration_ms: Some(233_000),
            ..Default::default()
        };
        let good = match_score(&track, "I Want to Live", "Borislav Slavov", Some(233_000));
        assert!(good.valid);
        assert!(good.total > 0.9);

        let wrong_artist = match_score(&track, "I Want to Live", "Somebody Else", Some(233_000));
        assert!(!wrong_artist.valid);

        let wrong_duration =
            match_score(&track, "I Want to Live", "Borislav Slavov", Some(120_000));
        assert!(!wrong_duration.valid);

        let other_song = match_score(
            &track,
            "Completely Different",
            "Borislav Slavov",
            Some(233_000),
        );
        assert!(!other_song.valid);

        let featured = match_score(
            &TrackInfo {
                title: "Get Lucky".into(),
                artist: "Daft Punk".into(),
                ..Default::default()
            },
            "Get Lucky (feat. Pharrell Williams)",
            "Daft Punk, Pharrell Williams",
            None,
        );
        assert!(featured.valid);
    }

    #[test]
    fn artists_lists_and_main_names() {
        assert!(artist_similarity("Justice", "Justice, Connan Mockasin") > 0.7);
        assert!(artist_similarity("Daft Punk", "Daft Punk feat. Pharrell Williams") > 0.7);
        assert!(artist_similarity("Taylor Swift", "Taylor Swift") == 1.0);
        assert!(artist_similarity("Taylor Swift", "Ed Sheeran") < 0.2);
    }
}
