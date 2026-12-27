//! Better Lyrics API provider (<https://api.betterlyrics.org>).
//!
//! `GET /getLyrics?s=&a=&al=&d=` returns cached TTML without any key. A fresh
//! (uncached) lookup needs an `X-API-Key` header; keys are currently not being
//! issued, so a 401 simply moves on to the next source. The API has no search
//! endpoint: the manual chooser can only target the current track.

use serde::Deserialize;

use crate::clean::{clean_artist, normalize};
use crate::model::{LyricsDoc, TrackInfo};
use crate::parse::ttml::parse_ttml;
use crate::parse::{stamp_source, ParseError};
use crate::providers::{
    clean_query_title, duration_s, get_with_retry, provider_label, AutoOptions, FetchRef,
    FetchedLyrics, LyricsCandidate, ProviderCtx, ProviderError,
};

pub const SOURCE_ID: &str = "betterlyrics";
const BASE: &str = "https://api.betterlyrics.org";

#[derive(Debug, Deserialize)]
struct LyricsResponse {
    #[serde(default)]
    ttml: Option<String>,
    #[serde(default)]
    score: Option<f64>,
}

fn format_label() -> &'static str {
    "TTML"
}

fn truncate(s: String, max: usize) -> String {
    let mut out: String = s.chars().take(max).collect();
    if s.chars().count() > max {
        out.push('…');
    }
    out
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
    let album = track.album.trim().to_string();
    let d = duration_s(track.duration_ms);
    // The cache key includes album and duration: always send all four
    // parameters, even when album or duration are empty.
    fetch_lyrics(ctx, &song, &artist, &album, d).await.map(Some)
}

/// Fetch TTML lyrics for a song signature.
pub async fn fetch_lyrics(
    ctx: &ProviderCtx,
    song: &str,
    artist: &str,
    album: &str,
    duration_secs: u64,
) -> Result<FetchedLyrics, ProviderError> {
    let query = vec![
        ("s", song.to_string()),
        ("a", artist.to_string()),
        ("al", album.to_string()),
        ("d", duration_secs.to_string()),
    ];
    let headers: Vec<(&str, String)> = if ctx.api_key.is_empty() {
        Vec::new()
    } else {
        vec![("X-API-Key", ctx.api_key.clone())]
    };
    let resp = get_with_retry(
        ctx,
        "betterlyrics",
        &format!("{BASE}/getLyrics"),
        &query,
        &headers,
    )
    .await?;
    let status = resp.status();
    if status == reqwest::StatusCode::UNAUTHORIZED {
        let body = resp.text().await.unwrap_or_default();
        return Err(ProviderError::AuthRequired(truncate(body, 120)));
    }
    if !status.is_success() {
        let body = resp.text().await.unwrap_or_default();
        return Err(ProviderError::Http {
            status: status.as_u16(),
            message: truncate(body, 160),
        });
    }
    let cache_status = resp
        .headers()
        .get("x-cache-status")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    let auth_mode = resp
        .headers()
        .get("x-auth-mode")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    tracing::debug!("Better Lyrics: cache={cache_status} auth={auth_mode}");
    let body: LyricsResponse = resp
        .json()
        .await
        .map_err(|e| ProviderError::Format(e.to_string()))?;
    let ttml = body
        .ttml
        .ok_or_else(|| ProviderError::Format("champ « ttml » absent".into()))?;
    let mut doc = parse_ttml(&ttml).map_err(|e| ProviderError::Format(e.to_string()))?;
    stamp_source(&mut doc, SOURCE_ID, provider_label(SOURCE_ID));
    doc.title = Some(song.to_string());
    doc.artist = Some(artist.to_string());
    doc.album = (!album.is_empty()).then(|| album.to_string());
    doc.duration_ms = (duration_secs > 0).then_some(duration_secs * 1000);

    let duration_ms = (duration_secs > 0).then_some(duration_secs * 1000);
    let candidate = LyricsCandidate {
        source: SOURCE_ID.into(),
        source_label: provider_label(SOURCE_ID).into(),
        id: format!("{song} — {artist}"),
        title: song.to_string(),
        artist: artist.to_string(),
        album: album.to_string(),
        duration_ms,
        sync: doc.sync,
        format_label: format_label().into(),
        preview: doc.preview(3),
        score: body.score.unwrap_or(0.9) as f32,
        fetch: FetchRef::BetterLyrics {
            song: song.to_string(),
            artist: artist.to_string(),
            album: album.to_string(),
            duration_s: duration_secs,
        },
    };
    Ok(FetchedLyrics {
        doc,
        etag: None,
        candidate,
    })
}

/// The public API has no free-text search. When the query matches the current
/// track (or its artist), offer a candidate for it; otherwise return nothing.
pub async fn search(
    _ctx: &ProviderCtx,
    query: &str,
    hint: Option<&TrackInfo>,
) -> Result<Vec<LyricsCandidate>, ProviderError> {
    let Some(track) = hint else {
        return Ok(Vec::new());
    };
    let song = clean_query_title(track);
    let artist = clean_artist(&track.artist);
    if song.is_empty() || artist.is_empty() {
        return Ok(Vec::new());
    }
    let q = normalize(query);
    let n_title = normalize(&song);
    let n_artist = normalize(&artist);
    let matches = q.is_empty()
        || n_title.contains(&q)
        || q.contains(&n_title)
        || n_artist.contains(&q)
        || q.split_whitespace()
            .any(|tok| tok.len() >= 2 && (n_title.contains(tok) || n_artist.contains(tok)));
    if !matches {
        return Ok(Vec::new());
    }
    let duration_secs = duration_s(track.duration_ms);
    let duration_ms = (duration_secs > 0).then_some(duration_secs * 1000);
    Ok(vec![LyricsCandidate {
        source: SOURCE_ID.into(),
        source_label: provider_label(SOURCE_ID).into(),
        id: format!("{song} — {artist}"),
        title: song.clone(),
        artist: artist.clone(),
        album: track.album.clone(),
        duration_ms,
        sync: crate::model::SyncLevel::Syllable,
        format_label: format_label().into(),
        preview: "(aperçu disponible à la sélection)".into(),
        score: 1.0,
        fetch: FetchRef::BetterLyrics {
            song,
            artist,
            album: track.album.clone(),
            duration_s: duration_secs,
        },
    }])
}

impl From<ParseError> for ProviderError {
    fn from(e: ParseError) -> Self {
        ProviderError::Format(e.to_string())
    }
}

/// Expose the raw parser used by tests.
pub fn parse_document(ttml: &str) -> Result<LyricsDoc, ParseError> {
    parse_ttml(ttml)
}
