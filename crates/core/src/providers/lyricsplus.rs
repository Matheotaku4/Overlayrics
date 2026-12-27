//! YouLyPlus provider: the open LyricsPlus backend (KPoe API).
//!
//! <https://github.com/ibratabian17/LyricsPlus> aggregates synchronized lyrics
//! from several catalogues for YouLy+. The canonical endpoint
//! `GET /v2/lyrics/get?title=&artist=&album=&duration=` returns a JSON
//! timeline whose `lyrics[]` entries carry line times in milliseconds and an
//! optional `syllabus[]` list of timed word or syllable tokens.
//!
//! Several community mirrors host the backend. The provider remembers the
//! last mirror that answered and falls back to the other mirrors when a host
//! is unreachable.

use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};

use serde::de::DeserializeOwned;
use serde::Deserialize;

use crate::clean::clean_artist;
use crate::model::{
    LyricLine, LyricPart, LyricWord, LyricsDoc, LyricsFormat, SourceCredit, SyncLevel, TrackInfo,
};
use crate::parse::stamp_source;
use crate::providers::{
    clean_query_title, duration_s, provider_label, throttle_ms, AutoOptions, FetchRef,
    FetchedLyrics, LyricsCandidate, ProviderCtx, ProviderError,
};

pub const SOURCE_ID: &str = "youlyplus";
/// Project page shown in the credit and in the documentation.
pub const WEB_URL: &str = "https://github.com/ibratabian17/LyricsPlus";

/// Public LyricsPlus backend mirrors, tried in order.
const HOSTS: [&str; 6] = [
    "https://lyricsplus.binimum.org",
    "https://lyricsplus.prjktla.my.id",
    "https://lyricsplus.prjktla.workers.dev",
    "https://lyricsplus.atomix.one",
    "https://lyricsplus-seven.vercel.app",
    "https://lyrics-plus-backend.vercel.app",
];

/// Index of the last mirror that answered correctly.
static GOOD_HOST: AtomicUsize = AtomicUsize::new(0);

#[derive(Debug, Clone, Default, Deserialize)]
struct KpoeResponse {
    #[serde(rename = "type", default)]
    kind: String,
    #[serde(default)]
    metadata: KpoeMetadata,
    #[serde(default)]
    lyrics: Vec<KpoeLine>,
}

#[derive(Debug, Clone, Default, Deserialize)]
struct KpoeMetadata {
    #[serde(default)]
    title: String,
    #[serde(default)]
    artist: String,
    #[serde(default)]
    album: String,
    #[serde(default, rename = "totalDuration", deserialize_with = "de_opt_f64")]
    total_duration: Option<f64>,
    #[serde(default)]
    language: Option<String>,
    #[serde(default)]
    agents: HashMap<String, KpoeAgent>,
}

/// The backend sends durations either as a number or as a decimal string.
fn de_opt_f64<'de, D>(deserializer: D) -> Result<Option<f64>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum NumOrStr {
        Num(f64),
        Str(String),
    }
    let value = Option::<NumOrStr>::deserialize(deserializer)?;
    Ok(value.and_then(|v| match v {
        NumOrStr::Num(n) => Some(n),
        NumOrStr::Str(s) => s.trim().parse().ok(),
    }))
}

#[derive(Debug, Clone, Default, Deserialize)]
struct KpoeAgent {
    #[serde(default)]
    name: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
struct KpoeLine {
    #[serde(default)]
    time: i64,
    #[serde(default)]
    duration: i64,
    #[serde(default)]
    text: String,
    #[serde(default)]
    syllabus: Vec<KpoeToken>,
    #[serde(default)]
    element: Option<KpoeElement>,
}

#[derive(Debug, Clone, Default, Deserialize)]
struct KpoeToken {
    #[serde(default)]
    time: i64,
    #[serde(default)]
    duration: i64,
    #[serde(default)]
    text: String,
    #[serde(default, rename = "isBackground")]
    is_background: bool,
}

#[derive(Debug, Clone, Default, Deserialize)]
struct KpoeElement {
    #[serde(default)]
    singer: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
struct SearchResponse {
    #[serde(default)]
    results: Vec<SearchItem>,
}

/// Some search results carry `null` for text fields (for example a song
/// without ISRC): `#[serde(default)]` only covers missing fields, so null is
/// mapped to an empty string explicitly.
fn de_null_string<'de, D>(deserializer: D) -> Result<String, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Ok(Option::<String>::deserialize(deserializer)?.unwrap_or_default())
}

#[derive(Debug, Clone, Default, Deserialize)]
struct SearchItem {
    #[serde(default)]
    id: Option<serde_json::Value>,
    #[serde(default, deserialize_with = "de_null_string")]
    isrc: String,
    #[serde(default, deserialize_with = "de_null_string")]
    title: String,
    #[serde(default, deserialize_with = "de_null_string")]
    artist: String,
    #[serde(default, deserialize_with = "de_null_string")]
    album: String,
    #[serde(default, rename = "durationMs")]
    duration_ms: Option<u64>,
}

fn truncate(s: String, max: usize) -> String {
    let mut out: String = s.chars().take(max).collect();
    if s.chars().count() > max {
        out.push('…');
    }
    out
}

/// Push the current word to the main or background list.
fn flush_word(
    parts: &mut Vec<LyricPart>,
    bg: bool,
    main: &mut Vec<LyricWord>,
    back: &mut Vec<LyricWord>,
) {
    if parts.is_empty() {
        return;
    }
    let parts = std::mem::take(parts);
    let text: String = parts.iter().map(|p| p.text.as_str()).collect();
    let start = parts.iter().map(|p| p.start_ms).min().unwrap_or(0);
    let end = parts.iter().map(|p| p.end_ms).max().unwrap_or(start);
    let word = LyricWord {
        text,
        start_ms: start,
        end_ms: end.max(start),
        parts,
    };
    if bg {
        back.push(word);
    } else {
        main.push(word);
    }
}

/// Convert `syllabus[]` tokens into words. Tokens split inside a word
/// (`be` + `fore`) are merged into one word with several timed parts; a token
/// holding spaces (`you were `) is split into several words, and its duration
/// is shared by character count. Background tokens go to the second list.
fn words_from_syllabus(tokens: &[KpoeToken], line_start: u64) -> (Vec<LyricWord>, Vec<LyricWord>) {
    let mut main_words: Vec<LyricWord> = Vec::new();
    let mut bg_words: Vec<LyricWord> = Vec::new();
    let mut cur: Vec<LyricPart> = Vec::new();
    let mut cur_bg = false;
    for tok in tokens {
        let raw = tok.text.as_str();
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            flush_word(&mut cur, cur_bg, &mut main_words, &mut bg_words);
            cur_bg = tok.is_background;
            continue;
        }
        if raw.starts_with(char::is_whitespace) || tok.is_background != cur_bg {
            flush_word(&mut cur, cur_bg, &mut main_words, &mut bg_words);
            cur_bg = tok.is_background;
        }
        let pieces: Vec<&str> = trimmed.split_whitespace().collect();
        let chars: usize = pieces
            .iter()
            .map(|p| p.chars().count())
            .sum::<usize>()
            .max(1);
        let start = (tok.time.max(0) as u64).max(line_start);
        let end = start
            .saturating_add(tok.duration.max(0) as u64)
            .max(start + 1);
        let total_ms = end.saturating_sub(start).max(1);
        let mut acc = 0usize;
        for (j, piece) in pieces.iter().enumerate() {
            if j > 0 {
                flush_word(&mut cur, cur_bg, &mut main_words, &mut bg_words);
            }
            let len = piece.chars().count().max(1);
            let p_start = start + (total_ms as u128 * acc as u128 / chars as u128) as u64;
            acc += len;
            let p_end = start + (total_ms as u128 * acc as u128 / chars as u128) as u64;
            cur.push(LyricPart::new(*piece, p_start, p_end.max(p_start)));
        }
        if raw.ends_with(char::is_whitespace) {
            flush_word(&mut cur, cur_bg, &mut main_words, &mut bg_words);
        }
    }
    flush_word(&mut cur, cur_bg, &mut main_words, &mut bg_words);
    (main_words, bg_words)
}

/// Build a lyrics document from a KPoe v2 payload. Returns `None` when the
/// backend has no lyrics (`type: "None"` or an empty timeline).
fn build_doc(body: &KpoeResponse) -> Option<LyricsDoc> {
    if body.kind.eq_ignore_ascii_case("none") {
        return None;
    }
    let mut lines: Vec<LyricLine> = Vec::new();
    for raw in &body.lyrics {
        let start = raw.time.max(0) as u64;
        let dur = raw.duration.max(0) as u64;
        let end = start.saturating_add(dur);
        let (words, background) = if raw.syllabus.is_empty() {
            let text = raw.text.trim();
            if text.is_empty() {
                continue;
            }
            let word = LyricWord {
                text: text.to_string(),
                start_ms: start,
                end_ms: end.max(start + 800),
                parts: Vec::new(),
            };
            (vec![word], Vec::new())
        } else {
            words_from_syllabus(&raw.syllabus, start)
        };
        if words.is_empty() && background.is_empty() {
            continue;
        }
        let text = if raw.text.trim().is_empty() {
            words
                .iter()
                .map(|w| w.text.as_str())
                .collect::<Vec<_>>()
                .join(" ")
        } else {
            raw.text.trim().to_string()
        };
        let agent = raw
            .element
            .as_ref()
            .and_then(|e| e.singer.as_deref())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let singer = agent
            .as_ref()
            .and_then(|a| body.metadata.agents.get(a))
            .map(|a| a.name.trim().to_string())
            .filter(|s| !s.is_empty());
        lines.push(LyricLine {
            start_ms: start,
            end_ms: end,
            agent,
            singer,
            kind: crate::model::LineKind::Lyrics,
            words,
            background,
            text,
            bg_text: String::new(),
        });
    }
    if lines.is_empty() {
        return None;
    }
    lines.sort_by_key(|l| l.start_ms);
    // A line without a usable duration lasts until the next line (or 4 s).
    let count = lines.len();
    for i in 0..count {
        if lines[i].end_ms <= lines[i].start_ms {
            let next = lines
                .get(i + 1)
                .map(|l| l.start_ms)
                .filter(|n| *n > lines[i].start_ms);
            lines[i].end_ms = next.unwrap_or(lines[i].start_ms + 4000);
        }
    }
    let sync = if lines.iter().any(|l| {
        l.words
            .iter()
            .chain(l.background.iter())
            .any(|w| w.has_parts())
    }) {
        SyncLevel::Word
    } else {
        SyncLevel::Line
    };
    let meta = &body.metadata;
    let mut doc = LyricsDoc {
        format: LyricsFormat::Kpoe,
        sync,
        lines,
        ..LyricsDoc::default()
    };
    doc.title = (!meta.title.trim().is_empty()).then(|| meta.title.trim().to_string());
    doc.artist = (!meta.artist.trim().is_empty()).then(|| meta.artist.trim().to_string());
    doc.album = (!meta.album.trim().is_empty()).then(|| meta.album.trim().to_string());
    doc.duration_ms = meta
        .total_duration
        .filter(|d| *d > 0.0)
        .map(|d| (d * 1000.0).round() as u64);
    doc.language = meta
        .language
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    stamp_source(&mut doc, SOURCE_ID, provider_label(SOURCE_ID));
    doc.credit = Some(SourceCredit {
        service: "YouLyPlus".into(),
        url: WEB_URL.into(),
        submitter: None,
        submitter_url: None,
    });
    Some(doc)
}

fn candidate_for(
    doc: &LyricsDoc,
    id: String,
    title: String,
    artist: String,
    album: String,
    duration_ms: Option<u64>,
    fetch: FetchRef,
) -> LyricsCandidate {
    LyricsCandidate {
        source: SOURCE_ID.into(),
        source_label: provider_label(SOURCE_ID).into(),
        id,
        title,
        artist,
        album,
        duration_ms,
        sync: doc.sync,
        format_label: doc.format.label().into(),
        preview: doc.preview(3),
        score: 0.9,
        fetch,
    }
}

/// GET a JSON document from the LyricsPlus mirrors. The last mirror that
/// answered is tried first; a mirror that fails at the transport level, or
/// answers with a non-JSON error page, hands over to the next mirror. A JSON
/// `404` answer from a working mirror means "not found" and stops there.
async fn request_json<T: DeserializeOwned>(
    ctx: &ProviderCtx,
    path: &str,
    query: &[(&str, String)],
) -> Result<T, ProviderError> {
    let start = GOOD_HOST.load(Ordering::Relaxed) % HOSTS.len();
    let mut last_err: Option<ProviderError> = None;
    for offset in 0..HOSTS.len() {
        let idx = (start + offset) % HOSTS.len();
        let url = format!("{}{}", HOSTS[idx], path);
        ctx.throttle("youlyplus", throttle_ms("youlyplus")).await;
        let resp = match ctx.http.get(&url).query(query).send().await {
            Ok(r) => r,
            Err(e) => {
                last_err = Some(ProviderError::from_reqwest(e));
                continue;
            }
        };
        let status = resp.status();
        if status.is_success() {
            match resp.json::<T>().await {
                Ok(v) => {
                    GOOD_HOST.store(idx, Ordering::Relaxed);
                    return Ok(v);
                }
                Err(e) => {
                    last_err = Some(ProviderError::Format(e.to_string()));
                    continue;
                }
            }
        }
        let code = status.as_u16();
        let body = resp.text().await.unwrap_or_default();
        if code == 404 {
            if body.trim_start().starts_with('{') {
                return Err(ProviderError::NotFound);
            }
            last_err = Some(ProviderError::Http {
                status: 404,
                message: truncate(body, 120),
            });
            continue;
        }
        if code == 429 || code == 503 {
            last_err = Some(ProviderError::RateLimited);
            continue;
        }
        last_err = Some(ProviderError::Http {
            status: code,
            message: truncate(body, 120),
        });
    }
    Err(last_err.unwrap_or(ProviderError::NotFound))
}

/// Fetch lyrics for a song signature.
pub async fn fetch_lyrics(
    ctx: &ProviderCtx,
    title: &str,
    artist: &str,
    album: &str,
    duration_s: u64,
) -> Result<FetchedLyrics, ProviderError> {
    let title = title.trim();
    let artist = artist.trim();
    let album = album.trim();
    if title.is_empty() || artist.is_empty() {
        return Err(ProviderError::NotFound);
    }
    let mut query: Vec<(&str, String)> =
        vec![("title", title.to_string()), ("artist", artist.to_string())];
    if !album.is_empty() {
        query.push(("album", album.to_string()));
    }
    if (1..=3600).contains(&duration_s) {
        query.push(("duration", duration_s.to_string()));
    }
    let body: KpoeResponse = request_json(ctx, "/v2/lyrics/get", &query).await?;
    let Some(mut doc) = build_doc(&body) else {
        return Err(ProviderError::NotFound);
    };
    let out_title = doc
        .title
        .clone()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| title.to_string());
    let out_artist = doc
        .artist
        .clone()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| artist.to_string());
    let out_album = doc.album.clone().unwrap_or_else(|| album.to_string());
    if doc.title.is_none() {
        doc.title = Some(out_title.clone());
    }
    if doc.artist.is_none() {
        doc.artist = Some(out_artist.clone());
    }
    if doc.album.is_none() && !out_album.is_empty() {
        doc.album = Some(out_album.clone());
    }
    if doc.duration_ms.is_none() && (1..=3600).contains(&duration_s) {
        doc.duration_ms = Some(duration_s * 1000);
    }
    let duration_ms = doc.duration_ms;
    let candidate = candidate_for(
        &doc,
        format!("{out_title} — {out_artist}"),
        out_title.clone(),
        out_artist.clone(),
        out_album.clone(),
        duration_ms,
        FetchRef::YouLyPlus {
            title: out_title,
            artist: out_artist,
            album: out_album,
            duration_s,
        },
    );
    Ok(FetchedLyrics {
        doc,
        etag: None,
        candidate,
    })
}

/// Automatic lookup for the playing track.
pub async fn auto(
    ctx: &ProviderCtx,
    track: &TrackInfo,
    _opts: &AutoOptions,
) -> Result<Option<FetchedLyrics>, ProviderError> {
    let song = clean_query_title(track);
    let artist = clean_artist(&track.artist);
    if song.is_empty() || artist.is_empty() {
        return Ok(None);
    }
    let d = duration_s(track.duration_ms);
    match fetch_lyrics(ctx, &song, &artist, track.album.trim(), d).await {
        Ok(fetched) => Ok(Some(fetched)),
        Err(ProviderError::NotFound) => Ok(None),
        Err(e) => Err(e),
    }
}

/// Pick a usable id from the backend's `id` object (`{"db":"1187"}`,
/// `{"qq":"..."}`…): prefer the database id, else the first value.
fn item_id(id: &Option<serde_json::Value>) -> Option<String> {
    let map = id.as_ref()?.as_object()?;
    let value = map.get("db").or_else(|| map.values().next())?;
    let s = match value {
        serde_json::Value::String(s) => s.trim().to_string(),
        serde_json::Value::Number(n) => n.to_string(),
        _ => return None,
    };
    (!s.is_empty()).then_some(s)
}

fn search_hit_to_candidate(item: &SearchItem, hint: Option<&TrackInfo>) -> Option<LyricsCandidate> {
    let title = item.title.trim().to_string();
    let artist = item.artist.trim().to_string();
    if title.is_empty() || artist.is_empty() {
        return None;
    }
    let album = item.album.trim().to_string();
    let duration_ms = item.duration_ms.filter(|d| *d > 0);
    let db_id = item_id(&item.id);
    let isrc = item.isrc.trim();
    let id = if isrc.is_empty() {
        db_id
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| format!("{title} — {artist}"))
    } else {
        isrc.to_string()
    };
    let preview = if isrc.is_empty() {
        String::new()
    } else {
        format!("ISRC {isrc}")
    };
    let score = hint
        .map(|t| crate::clean::match_score(t, &title, &artist, duration_ms).total * 0.5)
        .unwrap_or(0.5);
    Some(LyricsCandidate {
        source: SOURCE_ID.into(),
        source_label: provider_label(SOURCE_ID).into(),
        id,
        title,
        artist,
        album: album.clone(),
        duration_ms,
        sync: SyncLevel::Word,
        format_label: LyricsFormat::Kpoe.label().into(),
        preview,
        score,
        fetch: FetchRef::YouLyPlus {
            title: item.title.trim().to_string(),
            artist: item.artist.trim().to_string(),
            album,
            duration_s: duration_ms.map(|d| (d + 500) / 1000).unwrap_or(0),
        },
    })
}

/// Catalogue search for the manual chooser.
pub async fn search(
    ctx: &ProviderCtx,
    query: &str,
    hint: Option<&TrackInfo>,
) -> Result<Vec<LyricsCandidate>, ProviderError> {
    let q = query.trim();
    if q.is_empty() {
        return Ok(Vec::new());
    }
    let params = vec![("q", q.to_string())];
    let body: SearchResponse = request_json(ctx, "/v1/songlist/search", &params).await?;
    Ok(body
        .results
        .iter()
        .take(12)
        .filter_map(|item| search_hit_to_candidate(item, hint))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_word_json() -> &'static str {
        r#"{
          "type": "Word",
          "metadata": {
            "source": "Apple",
            "title": "Creep",
            "artist": "Radiohead",
            "album": "Pablo Honey",
            "language": "en",
            "totalDuration": "238.64",
            "agents": { "v1": { "type": "person", "name": "Radiohead", "alias": "v1" } }
          },
          "lyrics": [
            {
              "time": 19764,
              "duration": 2136,
              "text": "When you were here before",
              "syllabus": [
                { "time": 19764, "duration": 341, "text": "When " },
                { "time": 20105, "duration": 221, "text": "you were " },
                { "time": 20326, "duration": 281, "text": "here " },
                { "time": 20607, "duration": 234, "text": "be" },
                { "time": 20841, "duration": 1059, "text": "fore" },
                { "time": 21000, "duration": 300, "text": "(ooh) ", "isBackground": true }
              ],
              "element": { "key": "L1", "singer": "v1", "songPartIndex": 0 }
            },
            {
              "time": 24594,
              "duration": 2304,
              "text": "Second line",
              "syllabus": [
                { "time": 24594, "duration": 1000, "text": "Second " },
                { "time": 25594, "duration": 1304, "text": "line" }
              ]
            }
          ]
        }"#
    }

    #[test]
    fn parses_word_level_kpoe_timeline() {
        let body: KpoeResponse = serde_json::from_str(sample_word_json()).unwrap();
        let doc = build_doc(&body).unwrap();
        assert_eq!(doc.source, "youlyplus");
        assert_eq!(doc.source_label, "YouLyPlus");
        assert_eq!(doc.format, LyricsFormat::Kpoe);
        assert_eq!(doc.sync, SyncLevel::Word);
        assert_eq!(doc.lines.len(), 2);
        assert_eq!(doc.title.as_deref(), Some("Creep"));
        assert_eq!(doc.artist.as_deref(), Some("Radiohead"));
        assert_eq!(doc.album.as_deref(), Some("Pablo Honey"));
        assert_eq!(doc.duration_ms, Some(238_640));
        assert_eq!(doc.language.as_deref(), Some("en"));
        let line = &doc.lines[0];
        assert_eq!(line.start_ms, 19_764);
        assert_eq!(line.end_ms, 21_900);
        assert_eq!(line.agent.as_deref(), Some("v1"));
        assert_eq!(line.singer.as_deref(), Some("Radiohead"));
        assert_eq!(line.text, "When you were here before");
        // "you were " is split into two words; "be" + "fore" merge into one
        // word with two timed syllables; "(ooh) " is a background word.
        let texts: Vec<&str> = line.words.iter().map(|w| w.text.as_str()).collect();
        assert_eq!(texts, vec!["When", "you", "were", "here", "before"]);
        let before = &line.words[4];
        assert_eq!(before.parts.len(), 2);
        assert_eq!(before.parts[0].text, "be");
        assert_eq!(before.parts[1].text, "fore");
        assert_eq!(before.start_ms, 20_607);
        assert_eq!(before.end_ms, 21_900);
        assert_eq!(line.background.len(), 1);
        assert_eq!(line.background[0].text, "(ooh)");
        assert_eq!(line.bg_text, "(ooh)");
        let credit = doc.credit.as_ref().unwrap();
        assert_eq!(credit.service, "YouLyPlus");
        assert_eq!(credit.text(), "Lyrics from YouLyPlus");
        // Second line is word-timed too and has no singer.
        assert!(doc.lines[1].agent.is_none());
    }

    #[test]
    fn parses_line_level_and_empty_kpoe() {
        let body: KpoeResponse = serde_json::from_str(
            r#"{"type":"Line","metadata":{"title":"T","artist":"A"},
                "lyrics":[{"time":1000,"duration":2000,"text":"Hello world"},
                          {"time":4000,"duration":0,"text":"Later"}]}"#,
        )
        .unwrap();
        let doc = build_doc(&body).unwrap();
        assert_eq!(doc.sync, SyncLevel::Line);
        assert_eq!(doc.lines.len(), 2);
        assert_eq!(doc.lines[0].words.len(), 1);
        assert_eq!(doc.lines[0].end_ms, 3000);
        // Zero duration: the line lasts until the next line.
        assert_eq!(doc.lines[1].end_ms, 8000);

        let none: KpoeResponse = serde_json::from_str(r#"{"type":"None","lyrics":[]}"#).unwrap();
        assert!(build_doc(&none).is_none());
        let empty: KpoeResponse = serde_json::from_str("{}").unwrap();
        assert!(build_doc(&empty).is_none());
    }

    #[test]
    fn parses_search_results_into_candidates() {
        let body: SearchResponse = serde_json::from_str(
            r#"{"results":[
                {"id":{"db":"1187"},"sourceId":"","title":"Creep","artist":"Radiohead",
                 "album":"","albumArtUrl":null,"durationMs":238640,"isrc":"GBAYE9200070"},
                {"id":{"db":"51973"},"title":"Creep (Acoustic)","artist":"Radiohead",
                 "album":"Creep - EP","durationMs":258692,"isrc":""},
                {"id":{"qq":"000ybVWz3FP6fu"},"title":"Creep","artist":"Radiohead",
                 "album":"","durationMs":0,"isrc":null}
            ]}"#,
        )
        .unwrap();
        let c = search_hit_to_candidate(&body.results[0], None).unwrap();
        assert_eq!(c.source, "youlyplus");
        assert_eq!(c.id, "GBAYE9200070");
        assert_eq!(c.duration_ms, Some(238_640));
        assert_eq!(c.preview, "ISRC GBAYE9200070");
        match c.fetch {
            FetchRef::YouLyPlus {
                title,
                artist,
                duration_s,
                ..
            } => {
                assert_eq!(title, "Creep");
                assert_eq!(artist, "Radiohead");
                assert_eq!(duration_s, 239);
            }
            other => panic!("mauvais fetch : {other:?}"),
        }
        let c = search_hit_to_candidate(&body.results[1], None).unwrap();
        assert_eq!(c.id, "51973");
        assert_eq!(c.album, "Creep - EP");
        // A null ISRC must not fail the whole search response; the result
        // falls back to its database id.
        assert_eq!(body.results.len(), 3);
        let c = search_hit_to_candidate(&body.results[2], None).unwrap();
        assert_eq!(c.id, "000ybVWz3FP6fu");
        assert_eq!(c.duration_ms, None);
    }
}
