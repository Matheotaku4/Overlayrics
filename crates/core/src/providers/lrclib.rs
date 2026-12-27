//! LRCLIB provider (<https://lrclib.net>), no key required.
//!
//! - `GET /api/get?track_name=&artist_name=&album_name=&duration=` for exact lookup
//! - `GET /api/get/{id}` for one record
//! - `GET /api/search?q=` or `track_name`/`artist_name` for the manual chooser
//!
//! Requests are sent sequentially with a 400 ms pause and a proper
//! `User-Agent` (sent by the shared HTTP client). `429` responses honor
//! `Retry-After` in the shared request helper.

use serde::Deserialize;

use crate::clean::{clean_artist, clean_title, match_score};
use crate::model::{LyricsDoc, LyricsFormat, SyncLevel, TrackInfo};
use crate::parse::lrc::{parse_lrc, parse_plain, parse_timestamp};
use crate::parse::{stamp_source, ParseError};
use crate::providers::{
    duration_s, get_with_retry, plain_preview, provider_label, AutoOptions, FetchRef,
    FetchedLyrics, LyricsCandidate, ProviderCtx, ProviderError,
};

pub const SOURCE_ID: &str = "lrclib";
const BASE: &str = "https://lrclib.net";

#[derive(Debug, Clone, Deserialize)]
struct Record {
    #[serde(default)]
    id: u64,
    #[serde(rename = "trackName", default)]
    track_name: String,
    #[serde(rename = "artistName", default)]
    artist_name: String,
    #[serde(rename = "albumName", default)]
    album_name: String,
    #[serde(default)]
    duration: Option<f64>,
    #[serde(default)]
    instrumental: bool,
    #[serde(rename = "plainLyrics", default)]
    plain_lyrics: Option<String>,
    #[serde(rename = "syncedLyrics", default)]
    synced_lyrics: Option<String>,
    #[serde(rename = "hasWordSync", default)]
    has_word_sync: bool,
}

fn record_duration_ms(rec: &Record) -> Option<u64> {
    rec.duration
        .filter(|d| *d > 0.0)
        .map(|d| (d * 1000.0).round() as u64)
}

/// Does the LRC text contain inline `<mm:ss.xx>` word tags?
fn has_inline_word_tags(text: &str) -> bool {
    let mut rest = text;
    while let Some(lt) = rest.find('<') {
        let after = &rest[lt + 1..];
        let Some(gt) = after.find('>') else { break };
        if parse_timestamp(&after[..gt]).is_some() {
            return true;
        }
        rest = &after[gt + 1..];
    }
    false
}

fn strip_lrc_markup(line: &str) -> String {
    // Remove leading [mm:ss.xx] tags and inline <mm:ss.xx> tags.
    let mut s = line.trim();
    while let Some(rest) = s.strip_prefix('[') {
        let Some(close) = rest.find(']') else { break };
        let tag = &rest[..close];
        if parse_timestamp(tag).is_some() || tag.contains(':') {
            s = rest[close + 1..].trim_start();
        } else {
            break;
        }
    }
    let mut out = String::new();
    let mut cursor = s;
    while let Some(lt) = cursor.find('<') {
        if let Some(gt) = cursor[lt..].find('>') {
            out.push_str(&cursor[..lt]);
            cursor = &cursor[lt + gt + 1..];
        } else {
            break;
        }
    }
    out.push_str(cursor);
    out.trim().to_string()
}

fn preview_from_record(rec: &Record) -> String {
    if let Some(synced) = &rec.synced_lyrics {
        let lines: Vec<String> = synced
            .lines()
            .map(strip_lrc_markup)
            .filter(|l| !l.is_empty())
            .take(3)
            .collect();
        if !lines.is_empty() {
            return lines.join("\n");
        }
    }
    if rec.instrumental {
        return "(instrumental — pas de paroles)".into();
    }
    rec.plain_lyrics
        .as_deref()
        .map(|p| plain_preview(p, 3))
        .unwrap_or_default()
}

fn sync_of(rec: &Record) -> (SyncLevel, String) {
    if let Some(synced) = &rec.synced_lyrics {
        if has_inline_word_tags(synced) {
            return (SyncLevel::Word, "LRC enrichi".into());
        }
        let _ = rec.has_word_sync;
        return (SyncLevel::Line, "LRC".into());
    }
    if rec
        .plain_lyrics
        .as_deref()
        .map(|p| !p.trim().is_empty())
        .unwrap_or(false)
    {
        return (SyncLevel::Plain, "Texte".into());
    }
    (SyncLevel::Plain, "Instrumental".into())
}

fn record_to_doc(rec: &Record) -> Result<Option<LyricsDoc>, ProviderError> {
    let mut doc = if let Some(synced) = rec
        .synced_lyrics
        .as_deref()
        .filter(|s| !s.trim().is_empty())
    {
        parse_lrc(synced).map_err(|e: ParseError| ProviderError::Format(e.to_string()))?
    } else if let Some(plain) = rec.plain_lyrics.as_deref().filter(|s| !s.trim().is_empty()) {
        parse_plain(plain)
    } else if rec.instrumental {
        LyricsDoc {
            instrumental_only: true,
            format: LyricsFormat::Plain,
            sync: SyncLevel::Plain,
            ..LyricsDoc::default()
        }
    } else {
        return Ok(None);
    };
    if doc.lines.is_empty() && !doc.instrumental_only {
        return Ok(None);
    }
    stamp_source(&mut doc, SOURCE_ID, provider_label(SOURCE_ID));
    doc.title = Some(rec.track_name.clone());
    doc.artist = Some(rec.artist_name.clone());
    doc.album = (!rec.album_name.is_empty()).then(|| rec.album_name.clone());
    doc.duration_ms = record_duration_ms(rec);
    Ok(Some(doc))
}

fn record_to_candidate(rec: &Record, score: f32) -> LyricsCandidate {
    let (sync, format_label) = sync_of(rec);
    LyricsCandidate {
        source: SOURCE_ID.into(),
        source_label: provider_label(SOURCE_ID).into(),
        id: rec.id.to_string(),
        title: rec.track_name.clone(),
        artist: rec.artist_name.clone(),
        album: rec.album_name.clone(),
        duration_ms: record_duration_ms(rec),
        sync,
        format_label,
        preview: preview_from_record(rec),
        score,
        fetch: FetchRef::Lrclib {
            id: Some(rec.id),
            track: Some(rec.track_name.clone()),
            artist: Some(rec.artist_name.clone()),
            album: Some(rec.album_name.clone()),
            duration_s: rec.duration.map(|d| d.round() as u64),
        },
    }
}

fn fetched_from_record(rec: &Record, score: f32) -> Result<Option<FetchedLyrics>, ProviderError> {
    let Some(doc) = record_to_doc(rec)? else {
        return Ok(None);
    };
    Ok(Some(FetchedLyrics {
        doc,
        etag: None,
        candidate: record_to_candidate(rec, score),
    }))
}

async fn get_signature(
    ctx: &ProviderCtx,
    track_name: &str,
    artist_name: &str,
    album_name: &str,
    duration_secs: Option<u64>,
) -> Result<Record, ProviderError> {
    let mut query: Vec<(&str, String)> = vec![
        ("track_name", track_name.to_string()),
        ("artist_name", artist_name.to_string()),
    ];
    if !album_name.is_empty() {
        query.push(("album_name", album_name.to_string()));
    }
    if let Some(d) = duration_secs.filter(|d| (1..=3600).contains(d)) {
        query.push(("duration", d.to_string()));
    }
    let resp = get_with_retry(ctx, "lrclib", &format!("{BASE}/api/get"), &query, &[]).await?;
    let status = resp.status();
    if !status.is_success() {
        let body = resp.text().await.unwrap_or_default();
        return Err(ProviderError::Http {
            status: status.as_u16(),
            message: truncate(body, 160),
        });
    }
    resp.json()
        .await
        .map_err(|e| ProviderError::Format(e.to_string()))
}

async fn get_by_id(ctx: &ProviderCtx, id: u64) -> Result<Record, ProviderError> {
    let resp = get_with_retry(ctx, "lrclib", &format!("{BASE}/api/get/{id}"), &[], &[]).await?;
    let status = resp.status();
    if !status.is_success() {
        let body = resp.text().await.unwrap_or_default();
        return Err(ProviderError::Http {
            status: status.as_u16(),
            message: truncate(body, 160),
        });
    }
    resp.json()
        .await
        .map_err(|e| ProviderError::Format(e.to_string()))
}

async fn search_records(
    ctx: &ProviderCtx,
    params: &[(&str, String)],
) -> Result<Vec<Record>, ProviderError> {
    let resp = get_with_retry(ctx, "lrclib", &format!("{BASE}/api/search"), params, &[]).await?;
    let status = resp.status();
    if !status.is_success() {
        let body = resp.text().await.unwrap_or_default();
        return Err(ProviderError::Http {
            status: status.as_u16(),
            message: truncate(body, 160),
        });
    }
    resp.json()
        .await
        .map_err(|e| ProviderError::Format(e.to_string()))
}

/// Truncate an error body without splitting a UTF-8 character.
fn truncate(s: String, max: usize) -> String {
    let mut out: String = s.chars().take(max).collect();
    if s.chars().count() > max {
        out.push('…');
    }
    out
}

/// Automatic lookup: exact signature first, then search + client-side scoring.
pub async fn auto(
    ctx: &ProviderCtx,
    track: &TrackInfo,
    _opts: &AutoOptions,
) -> Result<Option<FetchedLyrics>, ProviderError> {
    let title = clean_title(&track.title);
    let artist = clean_artist(&track.artist);
    if title.is_empty() || artist.is_empty() {
        return Ok(None);
    }
    let album = track.album.trim();
    let dur = duration_s(track.duration_ms);
    let dur_opt = (dur > 0).then_some(dur);

    match get_signature(ctx, &title, &artist, album, dur_opt).await {
        Ok(rec) => {
            let score = match_score(
                track,
                &rec.track_name,
                &rec.artist_name,
                record_duration_ms(&rec),
            );
            if score.valid {
                return fetched_from_record(&rec, score.total);
            }
            // The server returned a record that does not match well enough
            // (e.g. wrong artist with a similar title): fall through to search.
        }
        Err(ProviderError::NotFound) | Err(ProviderError::Http { status: 404, .. }) => {}
        Err(e) => return Err(e),
    }

    // Search fallback when no duration is known or the exact call missed.
    let mut params: Vec<(&str, String)> = vec![("track_name", title), ("artist_name", artist)];
    if !album.is_empty() {
        params.push(("album_name", album.to_string()));
    }
    let records = search_records(ctx, &params).await.unwrap_or_default();
    let mut best: Option<(f32, u8, Record)> = None;
    for rec in records.into_iter().take(20) {
        let score = match_score(
            track,
            &rec.track_name,
            &rec.artist_name,
            record_duration_ms(&rec),
        );
        if !score.valid {
            continue;
        }
        let (sync, _) = sync_of(&rec);
        // Prefer richer timing, then higher score, then closer duration.
        let key = (score.total, sync.rank());
        if best
            .as_ref()
            .map(|(s, r, _)| (key.0 > *s) || (key.0 == *s && key.1 > *r))
            .unwrap_or(true)
        {
            best = Some((score.total, sync.rank(), rec));
        }
    }
    if let Some((score, _, rec)) = best {
        return fetched_from_record(&rec, score);
    }
    Ok(None)
}

/// Manual search across LRCLIB.
pub async fn search(
    ctx: &ProviderCtx,
    query: &str,
    hint: Option<&TrackInfo>,
) -> Result<Vec<LyricsCandidate>, ProviderError> {
    let q = query.trim();
    let mut params: Vec<(&str, String)> = Vec::new();
    if !q.is_empty() {
        params.push(("q", q.to_string()));
    } else if let Some(t) = hint {
        params.push(("track_name", clean_title(&t.title)));
        let artist = clean_artist(&t.artist);
        if !artist.is_empty() {
            params.push(("artist_name", artist));
        }
    } else {
        return Ok(Vec::new());
    }
    let records = search_records(ctx, &params).await?;
    let mut out = Vec::with_capacity(records.len());
    for rec in records.into_iter().take(20) {
        let score = match hint {
            Some(t) => {
                match_score(
                    t,
                    &rec.track_name,
                    &rec.artist_name,
                    record_duration_ms(&rec),
                )
                .total
            }
            None => 0.5,
        };
        out.push(record_to_candidate(&rec, score));
    }
    Ok(out)
}

/// Fetch a candidate by id or by signature.
pub async fn fetch_lyrics(
    ctx: &ProviderCtx,
    id: Option<u64>,
    track: Option<&str>,
    artist: Option<&str>,
    album: Option<&str>,
    duration_s: Option<u64>,
) -> Result<FetchedLyrics, ProviderError> {
    let rec = if let Some(id) = id {
        get_by_id(ctx, id).await?
    } else {
        let (Some(track), Some(artist)) = (
            track.filter(|t| !t.trim().is_empty()),
            artist.filter(|a| !a.trim().is_empty()),
        ) else {
            return Err(ProviderError::NotFound);
        };
        get_signature(
            ctx,
            track,
            artist,
            album.unwrap_or(""),
            duration_s.filter(|d| *d > 0),
        )
        .await?
    };
    fetched_from_record(&rec, 0.9)?.ok_or(ProviderError::NotFound)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(synced: Option<&str>, plain: Option<&str>) -> Record {
        Record {
            id: 7,
            track_name: "Song".into(),
            artist_name: "Artist".into(),
            album_name: "Album".into(),
            duration: Some(200.4),
            instrumental: false,
            plain_lyrics: plain.map(str::to_string),
            synced_lyrics: synced.map(str::to_string),
            has_word_sync: false,
        }
    }

    #[test]
    fn builds_synced_document_with_preview() {
        let rec = record(
            Some("[00:01.00]First line\n[00:04.50]Second line\n[00:09.00]Third\n"),
            Some("ignored"),
        );
        let fetched = fetched_from_record(&rec, 0.8).unwrap().unwrap();
        assert_eq!(fetched.doc.source, "lrclib");
        assert_eq!(fetched.doc.format, LyricsFormat::Lrc);
        assert_eq!(fetched.doc.sync, SyncLevel::Line);
        assert_eq!(fetched.doc.lines.len(), 3);
        assert_eq!(fetched.doc.duration_ms, Some(200_400));
        assert_eq!(fetched.candidate.preview, "First line\nSecond line\nThird");
        assert!(matches!(
            fetched.candidate.fetch,
            FetchRef::Lrclib { id: Some(7), .. }
        ));
    }

    #[test]
    fn prefers_plain_when_no_sync() {
        let rec = record(None, Some("Line A\nLine B"));
        let fetched = fetched_from_record(&rec, 0.5).unwrap().unwrap();
        assert_eq!(fetched.doc.sync, SyncLevel::Plain);
        assert_eq!(fetched.doc.format, LyricsFormat::Plain);
        assert_eq!(fetched.candidate.preview, "Line A\nLine B");
    }

    #[test]
    fn instrumental_record() {
        let mut rec = record(None, None);
        rec.instrumental = true;
        let fetched = fetched_from_record(&rec, 0.5).unwrap().unwrap();
        assert!(fetched.doc.instrumental_only);
        assert_eq!(fetched.candidate.sync, SyncLevel::Plain);
        assert_eq!(fetched.candidate.format_label, "Instrumental");
    }

    #[test]
    fn empty_record_is_skipped() {
        let rec = record(None, None);
        assert!(fetched_from_record(&rec, 0.5).unwrap().is_none());
    }

    #[test]
    fn word_tags_are_detected() {
        let rec = record(Some("[00:01.00]<00:01.00>Hello <00:01.50>world"), None);
        let (sync, label) = sync_of(&rec);
        assert_eq!(sync, SyncLevel::Word);
        assert_eq!(label, "LRC enrichi");
        let fetched = fetched_from_record(&rec, 0.5).unwrap().unwrap();
        assert_eq!(fetched.doc.sync, SyncLevel::Word);
        assert_eq!(fetched.candidate.preview, "Hello world");
    }
}
