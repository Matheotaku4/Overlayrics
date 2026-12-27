//! Unison provider (<https://unison.betterlyrics.org>), the community lyrics
//! database of Better Lyrics. No key required. Lookup by song + artist works
//! without a YouTube video id, which is what Bluetooth playback provides.
//!
//! Attribution: every document built here carries a [`SourceCredit`] with the
//! service name, the song page URL and the submitter.

use serde::{Deserialize, Serialize};

use crate::clean::{clean_artist, clean_title};
use crate::model::{LyricsDoc, SourceCredit, SyncLevel, TrackInfo};
use crate::parse::{parse_format, stamp_source, ParseError};
use crate::providers::{
    get_with_retry, provider_label, AutoOptions, FetchRef, FetchedLyrics, LyricsCandidate,
    ProviderCtx, ProviderError,
};

pub const SOURCE_ID: &str = "unison";
const BASE: &str = "https://unison.betterlyrics.org";
const WEB_BASE: &str = "https://unison.betterlyrics.org";

#[derive(Debug, Deserialize)]
#[serde(bound(deserialize = "T: Deserialize<'de>"))]
struct Envelope<T> {
    #[serde(default)]
    success: bool,
    #[serde(default)]
    data: Option<T>,
    #[serde(default)]
    error: Option<String>,
    #[serde(default)]
    code: Option<String>,
    #[serde(default)]
    hint: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Submitter {
    #[serde(rename = "displayName", default)]
    pub display_name: Option<String>,
    #[serde(rename = "keyId", default)]
    pub key_id: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
struct UnisonLyrics {
    #[serde(default)]
    id: Option<u64>,
    #[serde(rename = "videoId", default)]
    video_id: Option<String>,
    #[serde(default)]
    song: Option<String>,
    #[serde(default)]
    artist: Option<String>,
    #[serde(default)]
    album: Option<String>,
    #[serde(default)]
    duration: Option<f64>,
    #[serde(default)]
    format: Option<String>,
    #[serde(rename = "syncType", default)]
    sync_type: Option<String>,
    #[serde(default)]
    lyrics: Option<String>,
    #[serde(default)]
    submitter: Option<Submitter>,
}

#[derive(Debug, Clone, Deserialize)]
struct SearchItem {
    #[serde(default)]
    id: Option<u64>,
    #[serde(rename = "videoId", default)]
    video_id: Option<String>,
    #[serde(default)]
    song: Option<String>,
    #[serde(default)]
    artist: Option<String>,
    #[serde(default)]
    album: Option<String>,
    #[serde(default)]
    duration: Option<f64>,
    #[serde(default)]
    format: Option<String>,
    #[serde(rename = "syncType", default)]
    sync_type: Option<String>,
    #[serde(default)]
    confidence: Option<String>,
    #[serde(rename = "matchScore", default)]
    match_score: Option<f64>,
    #[serde(default)]
    submitter: Option<Submitter>,
}

fn sync_and_format(format: &str, sync_type: &str) -> (SyncLevel, String) {
    match format.to_ascii_lowercase().as_str() {
        "ttml" => {
            let sync = if sync_type.eq_ignore_ascii_case("richsync") {
                SyncLevel::Syllable
            } else {
                SyncLevel::Line
            };
            (sync, "TTML".into())
        }
        "lrc" => (SyncLevel::Line, "LRC".into()),
        _ => (SyncLevel::Plain, "Texte".into()),
    }
}

fn duration_ms(duration: Option<f64>) -> Option<u64> {
    duration
        .filter(|d| *d > 0.0)
        .map(|d| (d * 1000.0).round() as u64)
}

fn map_envelope_error<T>(env: Envelope<T>) -> Result<Option<T>, ProviderError> {
    if env.success {
        return Ok(env.data);
    }
    let code = env.code.unwrap_or_default();
    let msg = env
        .error
        .or(env.hint)
        .unwrap_or_else(|| "réponse Unison en échec".into());
    match code.as_str() {
        "NOT_FOUND" => Err(ProviderError::NotFound),
        "RATE_LIMITED" | "RATE_LIMIT_EXCEEDED" => Err(ProviderError::RateLimited),
        _ => Err(ProviderError::Format(format!("Unison {code}: {msg}"))),
    }
}

async fn get_lyrics_by_query(
    ctx: &ProviderCtx,
    query: Vec<(&str, String)>,
) -> Result<UnisonLyrics, ProviderError> {
    let resp = get_with_retry(ctx, "unison", &format!("{BASE}/lyrics"), &query, &[]).await?;
    let status = resp.status();
    if !status.is_success() {
        let body = resp.text().await.unwrap_or_default();
        // Unison keeps the envelope on errors: try to read its code.
        if let Ok(env) = serde_json::from_str::<Envelope<UnisonLyrics>>(&body) {
            let code = env.code.clone().unwrap_or_default();
            let msg = env.error.clone().or(env.hint.clone()).unwrap_or_default();
            return match code.as_str() {
                "NOT_FOUND" => Err(ProviderError::NotFound),
                "LOOKUP_PENDING" => Err(ProviderError::Http {
                    status: 503,
                    message: "correspondance en cours, réessayez".into(),
                }),
                _ => Err(ProviderError::Http {
                    status: status.as_u16(),
                    message: format!("{code} {msg}").trim().to_string(),
                }),
            };
        }
        return Err(ProviderError::Http {
            status: status.as_u16(),
            message: truncate(body, 160),
        });
    }
    let env: Envelope<UnisonLyrics> = resp
        .json()
        .await
        .map_err(|e| ProviderError::Format(e.to_string()))?;
    map_envelope_error(env)?.ok_or(ProviderError::NotFound)
}

fn truncate(s: String, max: usize) -> String {
    let mut out: String = s.chars().take(max).collect();
    if s.chars().count() > max {
        out.push('…');
    }
    out
}

fn build_fetched(item: &UnisonLyrics) -> Result<Option<FetchedLyrics>, ProviderError> {
    let lyrics = item.lyrics.clone().unwrap_or_default();
    if lyrics.trim().is_empty() {
        return Ok(None);
    }
    let format = item.format.clone().unwrap_or_else(|| "plain".into());
    let sync_type = item.sync_type.clone().unwrap_or_default();
    let mut doc: LyricsDoc = parse_format(&lyrics, &format)
        .map_err(|e: ParseError| ProviderError::Format(e.to_string()))?;
    stamp_source(&mut doc, SOURCE_ID, provider_label(SOURCE_ID));
    doc.title = item.song.clone();
    doc.artist = item.artist.clone();
    doc.album = item.album.clone();
    doc.duration_ms = duration_ms(item.duration);

    let page_id = item
        .video_id
        .clone()
        .or_else(|| item.id.map(|i| i.to_string()))
        .unwrap_or_default();
    let submitter = item.submitter.as_ref();
    doc.credit = Some(SourceCredit {
        service: "Unison".into(),
        url: format!("{WEB_BASE}/song/{page_id}"),
        submitter: submitter
            .and_then(|s| s.display_name.clone())
            .filter(|s| !s.trim().is_empty()),
        submitter_url: submitter
            .and_then(|s| s.key_id.clone())
            .filter(|s| !s.trim().is_empty())
            .map(|k| format!("{WEB_BASE}/curator/{k}")),
    });

    let (_fallback_sync, format_label) = sync_and_format(&format, &sync_type);
    // `syncType: linesync` on a TTML file that used word spans: the provider
    // knows better, downgrade to line.
    if sync_type.eq_ignore_ascii_case("linesync") && doc.format == crate::model::LyricsFormat::Ttml
    {
        doc.sync = SyncLevel::Line;
        doc.lines.iter_mut().for_each(|l| {
            l.words.iter_mut().for_each(|w| w.parts.clear());
            l.background.iter_mut().for_each(|w| w.parts.clear());
        });
        doc.refresh_derived();
    }

    let title = item.song.clone().unwrap_or_default();
    let artist = item.artist.clone().unwrap_or_default();
    let candidate = LyricsCandidate {
        source: SOURCE_ID.into(),
        source_label: provider_label(SOURCE_ID).into(),
        id: page_id.clone(),
        title,
        artist,
        album: item.album.clone().unwrap_or_default(),
        duration_ms: duration_ms(item.duration),
        sync: doc.sync,
        format_label,
        preview: doc.preview(3),
        score: 0.9,
        fetch: FetchRef::Unison {
            video_id: item.video_id.clone(),
            numeric_id: item.id,
            song: item.song.clone().unwrap_or_default(),
            artist: item.artist.clone().unwrap_or_default(),
            album: item.album.clone().unwrap_or_default(),
            duration_s: item.duration.map(|d| d.round() as u64),
        },
    };
    Ok(Some(FetchedLyrics {
        doc,
        etag: None,
        candidate,
    }))
}

/// Automatic lookup by cleaned title, artist, album and duration.
pub async fn auto(
    ctx: &ProviderCtx,
    track: &TrackInfo,
    _opts: &AutoOptions,
) -> Result<Option<FetchedLyrics>, ProviderError> {
    let song = clean_title(&track.title);
    let artist = clean_artist(&track.artist);
    if song.is_empty() || artist.is_empty() {
        return Ok(None);
    }
    let mut query: Vec<(&str, String)> = vec![("song", song), ("artist", artist)];
    if !track.album.trim().is_empty() {
        query.push(("album", track.album.trim().to_string()));
    }
    if let Some(ms) = track.duration_ms.filter(|d| *d > 0) {
        query.push(("duration", ((ms + 500) / 1000).to_string()));
    }
    let item = match get_lyrics_by_query(ctx, query).await {
        Ok(i) => i,
        Err(ProviderError::NotFound) => return Ok(None),
        Err(e) => return Err(e),
    };
    build_fetched(&item)
}

/// Free-text search (metadata + table of contents, no lyric body).
pub async fn search(
    ctx: &ProviderCtx,
    query: &str,
    _hint: Option<&TrackInfo>,
) -> Result<Vec<LyricsCandidate>, ProviderError> {
    let q = query.trim();
    if q.is_empty() {
        return Ok(Vec::new());
    }
    let params = vec![("q", q.to_string()), ("limit", "12".to_string())];
    let resp = get_with_retry(
        ctx,
        "unison",
        &format!("{BASE}/lyrics/search"),
        &params,
        &[],
    )
    .await?;
    let status = resp.status();
    if !status.is_success() {
        let body = resp.text().await.unwrap_or_default();
        return Err(ProviderError::Http {
            status: status.as_u16(),
            message: truncate(body, 160),
        });
    }
    let env: Envelope<Vec<SearchItem>> = resp
        .json()
        .await
        .map_err(|e| ProviderError::Format(e.to_string()))?;
    let items = map_envelope_error(env)?.unwrap_or_default();
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        let format = item.format.clone().unwrap_or_else(|| "plain".into());
        let sync_type = item.sync_type.clone().unwrap_or_default();
        let (sync, format_label) = sync_and_format(&format, &sync_type);
        let page_id = item
            .video_id
            .clone()
            .or_else(|| item.id.map(|i| i.to_string()))
            .unwrap_or_default();
        if page_id.is_empty() {
            continue;
        }
        let mut preview = format!("{} · {}", format_label, sync.label());
        if let Some(c) = &item.confidence {
            preview.push_str(&format!(" · confiance {c}"));
        }
        if let Some(s) = &item.submitter {
            if let Some(n) = &s.display_name {
                preview.push_str(&format!(" · par {n}"));
            }
        }
        out.push(LyricsCandidate {
            source: SOURCE_ID.into(),
            source_label: provider_label(SOURCE_ID).into(),
            id: page_id,
            title: item.song.clone().unwrap_or_default(),
            artist: item.artist.clone().unwrap_or_default(),
            album: item.album.clone().unwrap_or_default(),
            duration_ms: duration_ms(item.duration),
            sync,
            format_label,
            preview,
            score: item.match_score.unwrap_or(0.5) as f32,
            fetch: FetchRef::Unison {
                video_id: item.video_id.clone(),
                numeric_id: item.id,
                song: item.song.unwrap_or_default(),
                artist: item.artist.unwrap_or_default(),
                album: item.album.unwrap_or_default(),
                duration_s: item.duration.map(|d| d.round() as u64),
            },
        });
    }
    Ok(out)
}

/// Fetch one specific candidate.
pub async fn fetch_lyrics(
    ctx: &ProviderCtx,
    video_id: Option<&str>,
    numeric_id: Option<u64>,
    song: &str,
    artist: &str,
    album: &str,
    duration_s: Option<u64>,
) -> Result<FetchedLyrics, ProviderError> {
    let item = if let Some(v) = video_id.filter(|v| !v.is_empty()) {
        get_lyrics_by_query(ctx, vec![("v", v.to_string())]).await?
    } else if let Some(id) = numeric_id {
        let resp = get_with_retry(ctx, "unison", &format!("{BASE}/lyrics/{id}"), &[], &[]).await?;
        let status = resp.status();
        if !status.is_success() {
            let body = resp.text().await.unwrap_or_default();
            return Err(ProviderError::Http {
                status: status.as_u16(),
                message: truncate(body, 160),
            });
        }
        let env: Envelope<UnisonLyrics> = resp
            .json()
            .await
            .map_err(|e| ProviderError::Format(e.to_string()))?;
        map_envelope_error(env)?.ok_or(ProviderError::NotFound)?
    } else {
        let mut query: Vec<(&str, String)> =
            vec![("song", song.to_string()), ("artist", artist.to_string())];
        if !album.is_empty() {
            query.push(("album", album.to_string()));
        }
        if let Some(d) = duration_s {
            query.push(("duration", d.to_string()));
        }
        get_lyrics_by_query(ctx, query).await?
    };
    build_fetched(&item)?.ok_or(ProviderError::NotFound)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sync_mapping() {
        assert_eq!(sync_and_format("ttml", "richsync").0, SyncLevel::Syllable);
        assert_eq!(sync_and_format("ttml", "linesync").0, SyncLevel::Line);
        assert_eq!(sync_and_format("lrc", "linesync").0, SyncLevel::Line);
        assert_eq!(sync_and_format("plain", "plain").0, SyncLevel::Plain);
    }

    #[test]
    fn builds_doc_with_attribution() {
        let item = UnisonLyrics {
            id: Some(13529),
            video_id: Some("Ugr4KKK_SqY".into()),
            song: Some("Explorer".into()),
            artist: Some("Justice, Connan Mockasin".into()),
            album: Some("Hyperdrama".into()),
            duration: Some(249.0),
            format: Some("lrc".into()),
            sync_type: Some("linesync".into()),
            lyrics: Some("[00:01.00]First\n[00:05.00]Second\n".into()),
            submitter: Some(Submitter {
                display_name: Some("boidu".into()),
                key_id: Some("a80e8e35".into()),
            }),
        };
        let fetched = build_fetched(&item).unwrap().unwrap();
        assert_eq!(fetched.doc.source, "unison");
        assert_eq!(fetched.doc.sync, SyncLevel::Line);
        assert_eq!(fetched.doc.lines.len(), 2);
        let credit = fetched.doc.credit.unwrap();
        assert_eq!(credit.service, "Unison");
        assert_eq!(
            credit.url,
            "https://unison.betterlyrics.org/song/Ugr4KKK_SqY"
        );
        assert_eq!(credit.submitter.as_deref(), Some("boidu"));
        assert_eq!(
            credit.submitter_url.as_deref(),
            Some("https://unison.betterlyrics.org/curator/a80e8e35")
        );
        assert_eq!(credit.text(), "Lyrics from Unison · submitted by boidu");
        assert_eq!(fetched.candidate.duration_ms, Some(249_000));
    }
}
