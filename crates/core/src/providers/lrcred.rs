//! lrc.red provider (<https://lrc.red>), no key required.
//!
//! - `GET /search.json?q=` lists matching songs by ISRC.
//! - `GET /s/{ISRC}.json` describes one song (sync level, file URLs).
//! - `GET /s/{ISRC}.ttml` returns synchronized TTML (preferred), with
//!   `GET /s/{ISRC}.lrc` as fallback (enhanced or line-synced LRC).
//!
//! lrc.red asks clients to identify themselves (`X-Client-ID`) and to credit
//! the service wherever its lyrics are shown: every document built here
//! carries a [`SourceCredit`] pointing to the song page, and the overlay keeps
//! that credit visible.

use serde::de::DeserializeOwned;
use serde::Deserialize;

use crate::clean::{clean_artist, clean_title, match_score};
use crate::model::{LyricsDoc, SourceCredit, SyncLevel, TrackInfo};
use crate::parse::lrc::parse_lrc;
use crate::parse::stamp_source;
use crate::parse::ttml::parse_ttml;
use crate::providers::{
    get_with_retry, provider_label, AutoOptions, FetchRef, FetchedLyrics, LyricsCandidate,
    ProviderCtx, ProviderError, USER_AGENT,
};

pub const SOURCE_ID: &str = "lrcred";
pub const WEB_URL: &str = "https://lrc.red";
const BASE: &str = "https://lrc.red";

/// Only lrc.red URLs are fetched, with the client header: metadata from the
/// service cannot make the app contact another host.
fn is_lrcred_url(url: &str) -> bool {
    url.starts_with("https://lrc.red/")
}

/// ISRCs are short ASCII codes (letters, digits and hyphens): refuse path
/// separators or query characters before interpolating one in a URL.
fn valid_isrc(isrc: &str) -> bool {
    !isrc.is_empty()
        && isrc.len() <= 32
        && isrc.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

/// `null` in a JSON text field reads as an empty string instead of failing
/// the whole response.
fn de_null_string<'de, D>(deserializer: D) -> Result<String, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Ok(Option::<String>::deserialize(deserializer)?.unwrap_or_default())
}

/// Client identification requested by lrc.red (application, link and contact).
fn client_id() -> String {
    format!("{USER_AGENT}; matheobeucler1@gmail.com")
}

fn headers() -> Vec<(&'static str, String)> {
    vec![("X-Client-ID", client_id())]
}

#[derive(Debug, Clone, Default, Deserialize)]
struct SearchResponse {
    #[serde(default)]
    hits: Vec<Hit>,
}

#[derive(Debug, Clone, Default, Deserialize)]
struct Hit {
    #[serde(default, deserialize_with = "de_null_string")]
    isrc: String,
    #[serde(default, deserialize_with = "de_null_string")]
    title: String,
    #[serde(default, deserialize_with = "de_null_string")]
    artist: String,
    #[serde(default, deserialize_with = "de_null_string")]
    album: String,
    #[serde(default)]
    year: Option<i64>,
    #[serde(default)]
    duration: Option<f64>,
}

#[derive(Debug, Clone, Default, Deserialize)]
struct SongMeta {
    #[serde(default, deserialize_with = "de_null_string")]
    title: String,
    #[serde(default, deserialize_with = "de_null_string")]
    artist: String,
    #[serde(default, deserialize_with = "de_null_string")]
    album: String,
    #[serde(default)]
    duration: Option<f64>,
    #[serde(default, deserialize_with = "de_null_string")]
    page: String,
    #[serde(default)]
    files: Files,
}

#[derive(Debug, Clone, Default, Deserialize)]
struct Files {
    #[serde(default)]
    ttml: Option<String>,
    #[serde(default)]
    lrc: Option<String>,
}

fn truncate(s: String, max: usize) -> String {
    let mut out: String = s.chars().take(max).collect();
    if s.chars().count() > max {
        out.push('…');
    }
    out
}

fn duration_ms(duration: Option<f64>) -> Option<u64> {
    duration
        .filter(|d| *d > 0.0)
        .map(|d| (d * 1000.0).round() as u64)
}

async fn get_text(
    ctx: &ProviderCtx,
    url: &str,
    query: &[(&str, String)],
) -> Result<String, ProviderError> {
    if !is_lrcred_url(url) {
        return Err(ProviderError::Format(format!(
            "URL lrc.red refusée : {url}"
        )));
    }
    let resp = get_with_retry(ctx, "lrcred", url, query, &headers()).await?;
    let status = resp.status();
    if !status.is_success() {
        let body = resp.text().await.unwrap_or_default();
        return Err(ProviderError::Http {
            status: status.as_u16(),
            message: truncate(body, 160),
        });
    }
    resp.text()
        .await
        .map_err(|e| ProviderError::Format(e.to_string()))
}

async fn get_json<T: DeserializeOwned>(
    ctx: &ProviderCtx,
    url: &str,
    query: &[(&str, String)],
) -> Result<T, ProviderError> {
    let text = get_text(ctx, url, query).await?;
    serde_json::from_str(&text).map_err(|e| ProviderError::Format(e.to_string()))
}

async fn search_hits(ctx: &ProviderCtx, query: &str) -> Result<Vec<Hit>, ProviderError> {
    let params = vec![("q", query.to_string())];
    let body: SearchResponse = get_json(ctx, &format!("{BASE}/search.json"), &params).await?;
    Ok(body.hits)
}

fn hit_to_candidate(hit: &Hit, hint: Option<&TrackInfo>) -> Option<LyricsCandidate> {
    let isrc = hit.isrc.trim();
    if !valid_isrc(isrc) {
        return None;
    }
    let title = hit.title.trim().to_string();
    let artist = hit.artist.trim().to_string();
    if title.is_empty() || artist.is_empty() {
        return None;
    }
    let dur = duration_ms(hit.duration);
    let score = hint
        .map(|t| match_score(t, &title, &artist, dur).total * 0.5)
        .unwrap_or(0.5);
    let preview = match hit.year {
        Some(year) => format!("ISRC {isrc} · {year}"),
        None => format!("ISRC {isrc}"),
    };
    Some(LyricsCandidate {
        source: SOURCE_ID.into(),
        source_label: provider_label(SOURCE_ID).into(),
        id: isrc.to_string(),
        title,
        artist,
        album: hit.album.trim().to_string(),
        duration_ms: dur,
        sync: SyncLevel::Word,
        format_label: "TTML".into(),
        preview,
        score,
        fetch: FetchRef::Lrcred {
            isrc: isrc.to_string(),
        },
    })
}

/// Fetch one song by ISRC: metadata, then TTML (word timing) with the LRC
/// file as fallback.
pub async fn fetch_lyrics(ctx: &ProviderCtx, isrc: &str) -> Result<FetchedLyrics, ProviderError> {
    let isrc = isrc.trim();
    if !valid_isrc(isrc) {
        return Err(ProviderError::NotFound);
    }
    let meta: SongMeta = get_json(ctx, &format!("{BASE}/s/{isrc}.json"), &[]).await?;
    let mut doc: Option<LyricsDoc> = None;
    let mut last_err: Option<ProviderError> = None;
    let mut attempted = false;

    if let Some(url) = meta.files.ttml.as_deref().filter(|u| !u.trim().is_empty()) {
        attempted = true;
        match get_text(ctx, url, &[]).await {
            Ok(xml) => match parse_ttml(&xml) {
                Ok(d) if !d.lines.is_empty() => doc = Some(d),
                Ok(_) => {}
                Err(e) => last_err = Some(ProviderError::Format(e.to_string())),
            },
            Err(e) => last_err = Some(e),
        }
    }
    if doc.is_none() {
        if let Some(url) = meta.files.lrc.as_deref().filter(|u| !u.trim().is_empty()) {
            attempted = true;
            match get_text(ctx, url, &[]).await {
                Ok(text) => match parse_lrc(&text) {
                    Ok(d) if !d.lines.is_empty() => doc = Some(d),
                    Ok(_) => {}
                    Err(e) => last_err = Some(ProviderError::Format(e.to_string())),
                },
                Err(e) => last_err = Some(e),
            }
        }
    }
    let Some(mut doc) = doc else {
        if !attempted {
            return Err(ProviderError::Format(
                "aucun fichier de paroles lrc.red".into(),
            ));
        }
        return Err(last_err.unwrap_or(ProviderError::NotFound));
    };

    stamp_source(&mut doc, SOURCE_ID, provider_label(SOURCE_ID));
    let title = if meta.title.trim().is_empty() {
        doc.title.clone().unwrap_or_default()
    } else {
        meta.title.trim().to_string()
    };
    let artist = if meta.artist.trim().is_empty() {
        doc.artist.clone().unwrap_or_default()
    } else {
        meta.artist.trim().to_string()
    };
    let album = if meta.album.trim().is_empty() {
        doc.album.clone().unwrap_or_default()
    } else {
        meta.album.trim().to_string()
    };
    doc.title = (!title.is_empty()).then(|| title.clone());
    doc.artist = (!artist.is_empty()).then(|| artist.clone());
    doc.album = (!album.is_empty()).then(|| album.clone());
    if let Some(d) = duration_ms(meta.duration) {
        doc.duration_ms = Some(d);
    }
    let page = if meta.page.trim().is_empty() {
        format!("{BASE}/s/{isrc}")
    } else {
        meta.page.trim().to_string()
    };
    doc.credit = Some(SourceCredit {
        service: "lrc.red".into(),
        url: page,
        submitter: None,
        submitter_url: None,
    });

    let format_label = doc.format.label().to_string();
    let candidate = LyricsCandidate {
        source: SOURCE_ID.into(),
        source_label: provider_label(SOURCE_ID).into(),
        id: isrc.to_string(),
        title,
        artist,
        album,
        duration_ms: doc.duration_ms,
        sync: doc.sync,
        format_label,
        preview: doc.preview(3),
        score: 0.9,
        fetch: FetchRef::Lrcred {
            isrc: isrc.to_string(),
        },
    };
    Ok(FetchedLyrics {
        doc,
        etag: None,
        candidate,
    })
}

/// Automatic lookup: search by cleaned title and artist, keep the best valid
/// hit (title, artist and duration match), then fetch its lyrics by ISRC.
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
    let query = format!("{title} {artist}");
    let hits = search_hits(ctx, &query).await?;
    let mut best: Option<(f32, Hit)> = None;
    for hit in hits.into_iter().take(12) {
        if hit.isrc.trim().is_empty() {
            continue;
        }
        let score = match_score(track, &hit.title, &hit.artist, duration_ms(hit.duration));
        if !score.valid {
            continue;
        }
        if best.as_ref().map(|(s, _)| score.total > *s).unwrap_or(true) {
            best = Some((score.total, hit));
        }
    }
    let Some((score, hit)) = best else {
        return Ok(None);
    };
    match fetch_lyrics(ctx, &hit.isrc).await {
        Ok(mut fetched) => {
            fetched.candidate.score = score;
            Ok(Some(fetched))
        }
        Err(ProviderError::NotFound) => Ok(None),
        Err(e) => Err(e),
    }
}

/// Manual search across lrc.red.
pub async fn search(
    ctx: &ProviderCtx,
    query: &str,
    hint: Option<&TrackInfo>,
) -> Result<Vec<LyricsCandidate>, ProviderError> {
    let q = query.trim();
    if q.is_empty() {
        return Ok(Vec::new());
    }
    let hits = search_hits(ctx, q).await?;
    Ok(hits
        .iter()
        .take(20)
        .filter_map(|hit| hit_to_candidate(hit, hint))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::LyricsFormat;

    #[test]
    fn client_id_identifies_the_app() {
        let id = client_id();
        assert!(id.starts_with("Overlayrics/"));
        assert!(id.contains("https://github.com/Matheotaku4/Overlayrics"));
        assert!(id.contains('@'));
    }

    #[test]
    fn only_lrcred_urls_and_valid_isrcs_are_accepted() {
        assert!(is_lrcred_url("https://lrc.red/s/GBAYE9200070.ttml"));
        assert!(!is_lrcred_url("https://evil.example/s/GBAYE9200070.ttml"));
        assert!(!is_lrcred_url("http://lrc.red/s/GBAYE9200070.ttml"));
        assert!(!is_lrcred_url("https://lrc.red.evil.example/x"));
        assert!(valid_isrc("GBAYE9200070"));
        assert!(!valid_isrc("../search"));
        assert!(!valid_isrc("GBAYE9200070?x=1"));
        assert!(!valid_isrc(""));
    }

    #[test]
    fn parses_search_hits_into_candidates() {
        let body: SearchResponse = serde_json::from_str(
            r##"{"hits":[
                {"isrc":"GBAYE9300465","title":"Creep (Acoustic)","artist":"Radiohead",
                 "album":"Creep - EP","year":1992,"duration":258.64,"cover":"x","color":"#f4eb33"},
                {"isrc":"GBAYE9200070","title":"Creep","artist":"Radiohead",
                 "album":"Pablo Honey","year":1992,"duration":238.64},
                {"isrc":null,"title":"Sans ISRC","artist":"Artiste","album":null,"year":null,"duration":null}
            ],"next":"p24"}"##,
        )
        .unwrap();
        assert_eq!(body.hits.len(), 3);
        assert!(hit_to_candidate(&body.hits[2], None).is_none());
        let c = hit_to_candidate(&body.hits[1], None).unwrap();
        assert_eq!(c.source, "lrcred");
        assert_eq!(c.source_label, "lrc.red");
        assert_eq!(c.id, "GBAYE9200070");
        assert_eq!(c.album, "Pablo Honey");
        assert_eq!(c.duration_ms, Some(238_640));
        assert_eq!(c.preview, "ISRC GBAYE9200070 · 1992");
        assert_eq!(c.format_label, "TTML");
        assert_eq!(c.sync_label(), "TTML · mot");
        assert!(matches!(c.fetch, FetchRef::Lrcred { .. }));
        // A hit without ISRC cannot be fetched.
        let mut bad = body.hits[0].clone();
        bad.isrc.clear();
        assert!(hit_to_candidate(&bad, None).is_none());
        let mut bad = body.hits[0].clone();
        bad.isrc = "../evil".into();
        assert!(hit_to_candidate(&bad, None).is_none());
    }

    #[test]
    fn parses_song_metadata_and_builds_ttml_document() {
        let meta: SongMeta = serde_json::from_str(
            r#"{"isrc":"GBAYE9200070","title":"Creep","artist":"Radiohead","album":"Pablo Honey",
                "duration":238.64,"sync":"word","page":"https://lrc.red/s/GBAYE9200070",
                "files":{"ttml":"https://lrc.red/s/GBAYE9200070.ttml",
                         "lrc":"https://lrc.red/s/GBAYE9200070.lrc"}}"#,
        )
        .unwrap();
        assert_eq!(meta.title, "Creep");
        assert_eq!(duration_ms(meta.duration), Some(238_640));
        assert!(meta.files.ttml.as_deref().unwrap().ends_with(".ttml"));

        let ttml = r#"<tt xmlns="http://www.w3.org/ns/ttml" xmlns:lrc="http://lrc.red/lyric-ttml-internal" xmlns:ttm="http://www.w3.org/ns/ttml#metadata" xml:lang="en"><body dur="3:58.640"><div begin="19.764" end="59.300"><p begin="19.764" end="21.900" lrc:key="L1" ttm:agent="v1"><span begin="19.764" end="20.105">When</span> <span begin="20.105" end="20.326">you</span> <span begin="20.326" end="21.900">go</span></p></div></body></tt>"#;
        let mut doc = parse_ttml(ttml).unwrap();
        assert_eq!(doc.lines.len(), 1);
        assert_eq!(doc.lines[0].text, "When you go");
        assert!(doc.sync.rank() >= SyncLevel::Word.rank());
        stamp_source(&mut doc, SOURCE_ID, provider_label(SOURCE_ID));
        doc.credit = Some(SourceCredit {
            service: "lrc.red".into(),
            url: meta.page.clone(),
            submitter: None,
            submitter_url: None,
        });
        assert_eq!(doc.source, "lrcred");
        assert_eq!(doc.source_label, "lrc.red");
        assert_eq!(doc.credit.unwrap().text(), "Lyrics from lrc.red");
        assert_eq!(doc.format, LyricsFormat::Ttml);
    }

    #[test]
    fn parses_lrc_fallback() {
        let lrc = "[ti:Creep]\n[00:19.76]<00:19.76>When <00:20.11>you were <00:20.33>here\n";
        let doc = parse_lrc(lrc).unwrap();
        assert_eq!(doc.lines.len(), 1);
        assert_eq!(doc.lines[0].text, "When you were here");
        assert_eq!(doc.sync, SyncLevel::Word);
    }
}
