//! Cover art lookup: player artwork first, then the iTunes Search API, then
//! MusicBrainz + Cover Art Archive.

use std::time::Duration;

use serde::Deserialize;

use crate::clean::{clean_artist, clean_title, match_score};
use crate::model::TrackInfo;
use crate::providers::{get_with_retry, ProviderCtx};

#[derive(Debug, Clone)]
pub struct CoverResult {
    pub bytes: Vec<u8>,
    /// Human readable origin (`lecteur`, `iTunes`, `Cover Art Archive`).
    pub source: String,
}

const MAX_COVER_BYTES: usize = 12 * 1024 * 1024;

/// Find a cover for `track`. Never fails: returns `None` when nothing is found.
pub async fn fetch_cover(
    ctx: &ProviderCtx,
    track: &TrackInfo,
    art_url: Option<&str>,
) -> Option<CoverResult> {
    if let Some(url) = art_url.map(str::trim).filter(|u| !u.is_empty()) {
        if let Some(r) = from_art_url(ctx, url).await {
            return Some(r);
        }
    }
    if let Some(r) = from_itunes(ctx, track).await {
        return Some(r);
    }
    from_musicbrainz(ctx, track).await
}

async fn download_image(ctx: &ProviderCtx, url: &str, source: &str) -> Option<CoverResult> {
    let resp = ctx
        .http
        .get(url)
        .timeout(Duration::from_secs(10))
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    if let Some(len) = resp.content_length() {
        if len as usize > MAX_COVER_BYTES {
            return None;
        }
    }
    let bytes = resp.bytes().await.ok()?;
    if bytes.is_empty() || bytes.len() > MAX_COVER_BYTES {
        return None;
    }
    // Basic sanity check: the bytes must decode as an image.
    image::load_from_memory(&bytes).ok()?;
    Some(CoverResult {
        bytes: bytes.to_vec(),
        source: source.to_string(),
    })
}

async fn from_art_url(ctx: &ProviderCtx, url: &str) -> Option<CoverResult> {
    if let Some(path) = url.strip_prefix("file://") {
        let decoded = percent_decode(path);
        let bytes = std::fs::read(&decoded).ok()?;
        if bytes.is_empty() || bytes.len() > MAX_COVER_BYTES {
            return None;
        }
        image::load_from_memory(&bytes).ok()?;
        return Some(CoverResult {
            bytes,
            source: "lecteur".into(),
        });
    }
    if url.starts_with('/') {
        let bytes = std::fs::read(url).ok()?;
        if bytes.is_empty() || bytes.len() > MAX_COVER_BYTES {
            return None;
        }
        image::load_from_memory(&bytes).ok()?;
        return Some(CoverResult {
            bytes,
            source: "lecteur".into(),
        });
    }
    if url.starts_with("http://") || url.starts_with("https://") {
        return download_image(ctx, url, "lecteur").await;
    }
    None
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = |c: u8| (c as char).to_digit(16);
            if let (Some(h), Some(l)) = (hex(bytes[i + 1]), hex(bytes[i + 2])) {
                out.push((h * 16 + l) as u8);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[derive(Debug, Deserialize)]
struct ItunesResponse {
    #[serde(default, rename = "results")]
    results: Vec<ItunesItem>,
}

#[derive(Debug, Deserialize)]
struct ItunesItem {
    #[serde(default, rename = "trackName")]
    track_name: Option<String>,
    #[serde(default, rename = "artistName")]
    artist_name: Option<String>,
    #[serde(default, rename = "trackTimeMillis")]
    track_time_millis: Option<u64>,
    #[serde(default, rename = "artworkUrl100")]
    artwork_url_100: Option<String>,
}

async fn from_itunes(ctx: &ProviderCtx, track: &TrackInfo) -> Option<CoverResult> {
    let title = clean_title(&track.title);
    let artist = clean_artist(&track.artist);
    if title.is_empty() {
        return None;
    }
    let term = format!("{artist} {title}").trim().to_string();
    let params = vec![
        ("term", term),
        ("entity", "song".to_string()),
        ("limit", "8".to_string()),
        ("media", "music".to_string()),
    ];
    let resp = ctx
        .http
        .get("https://itunes.apple.com/search")
        .query(&params)
        .timeout(Duration::from_secs(8))
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    // iTunes sometimes serves JSON with a text/javascript content type.
    let text = resp.text().await.ok()?;
    let parsed: ItunesResponse = serde_json::from_str(&text).ok()?;

    let mut best: Option<(f32, String)> = None;
    for item in parsed.results {
        let (Some(name), Some(artist_name), Some(art)) =
            (item.track_name, item.artist_name, item.artwork_url_100)
        else {
            continue;
        };
        let score = match_score(track, &name, &artist_name, item.track_time_millis);
        // For covers the title and artist must match; duration is optional
        // (single vs album version lengths differ slightly).
        let title_ok = score.title >= 0.6;
        let artist_ok = track.artist.trim().is_empty() || score.artist >= 0.34;
        if !title_ok || !artist_ok {
            continue;
        }
        if best.as_ref().map(|(s, _)| score.total > *s).unwrap_or(true) {
            best = Some((score.total, art));
        }
    }
    let (_, art_url) = best?;
    let hires = if art_url.contains("100x100bb") {
        art_url.replace("100x100bb", "600x600bb")
    } else {
        art_url
    };
    download_image(ctx, &hires, "iTunes").await
}

#[derive(Debug, Deserialize)]
struct MbSearch {
    #[serde(default)]
    recordings: Vec<MbRecording>,
}

#[derive(Debug, Deserialize)]
struct MbRecording {
    #[serde(default)]
    title: String,
    #[serde(default)]
    score: Option<i32>,
    #[serde(default)]
    length: Option<u64>,
    #[serde(default, rename = "artist-credit")]
    artist_credit: Vec<MbArtistCredit>,
    #[serde(default)]
    releases: Vec<MbRelease>,
}

#[derive(Debug, Deserialize)]
struct MbArtistCredit {
    #[serde(default)]
    name: Option<String>,
}

#[derive(Debug, Deserialize)]
struct MbRelease {
    id: String,
}

async fn from_musicbrainz(ctx: &ProviderCtx, track: &TrackInfo) -> Option<CoverResult> {
    let title = clean_title(&track.title);
    let artist = clean_artist(&track.artist);
    if title.is_empty() || artist.is_empty() {
        return None;
    }
    let query = format!(
        "recording:\"{}\" AND artist:\"{}\"",
        title.replace('"', " "),
        artist.replace('"', " ")
    );
    let params = vec![
        ("query", query),
        ("fmt", "json".to_string()),
        ("limit", "5".to_string()),
    ];
    let resp = get_with_retry(
        ctx,
        "musicbrainz",
        "https://musicbrainz.org/ws/2/recording",
        &params,
        &[],
    )
    .await
    .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let search: MbSearch = resp.json().await.ok()?;

    let mut best: Option<(f32, usize, Vec<String>)> = None;
    for rec in search.recordings {
        let artist_name = rec
            .artist_credit
            .iter()
            .filter_map(|c| c.name.clone())
            .collect::<Vec<_>>()
            .join(", ");
        let score = match_score(track, &rec.title, &artist_name, rec.length);
        if !score.valid {
            continue;
        }
        if rec.score.unwrap_or(0) < 70 {
            continue;
        }
        let releases: Vec<String> = rec.releases.into_iter().map(|r| r.id).collect();
        if releases.is_empty() {
            continue;
        }
        let combined = score.total + rec.score.unwrap_or(0) as f32 / 1000.0;
        if best.as_ref().map(|(s, _, _)| combined > *s).unwrap_or(true) {
            best = Some((combined, 0, releases));
        }
    }
    let (_, _, releases) = best?;
    for mbid in releases.into_iter().take(3) {
        let url = format!("https://coverartarchive.org/release/{mbid}/front-500");
        if let Some(r) = download_image(ctx, &url, "Cover Art Archive").await {
            return Some(r);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_percent_escapes() {
        assert_eq!(
            percent_decode("/home/me/Music/Art%20Work.jpg"),
            "/home/me/Music/Art Work.jpg"
        );
        assert_eq!(percent_decode("no-escapes"), "no-escapes");
        assert_eq!(percent_decode("bad%2"), "bad%2");
    }
}
