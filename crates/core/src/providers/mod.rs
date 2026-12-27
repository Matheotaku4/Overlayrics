//! Lyrics providers (Better Lyrics API, Unison, LRCLIB, YouLyPlus, lrc.red)
//! and cover art lookup.
//!
//! Each provider is a module behind the same candidate/fetch interface. The
//! orchestrator runs the enabled sources in order, throttles requests and picks
//! the best result: syllable > word > line > plain, provided the artist and
//! duration match.

pub mod betterlyrics;
pub mod cover;
pub mod lrclib;
pub mod lrcred;
pub mod lyricsplus;
pub mod unison;

use std::collections::HashMap;
use std::time::{Duration, Instant};

use reqwest::header::HeaderMap;
use serde::{Deserialize, Serialize};
use tokio::sync::{Mutex, OnceCell};

use crate::clean::{clean_title, match_score};
use crate::config::SourcesConfig;
use crate::model::{LyricsDoc, SyncLevel, TrackInfo};

pub const USER_AGENT: &str = concat!(
    "Overlayrics/",
    env!("CARGO_PKG_VERSION"),
    " (https://github.com/Matheotaku4/Overlayrics)"
);

#[derive(Debug, thiserror::Error)]
pub enum ProviderError {
    #[error("erreur réseau : {0}")]
    Network(String),
    #[error("HTTP {status} : {message}")]
    Http { status: u16, message: String },
    #[error("clé API requise pour une recherche non en cache ({0})")]
    AuthRequired(String),
    #[error("aucun résultat")]
    NotFound,
    #[error("débit limité par le service (réessayez plus tard)")]
    RateLimited,
    #[error("réponse illisible : {0}")]
    Format(String),
}

impl ProviderError {
    pub fn from_reqwest(e: reqwest::Error) -> Self {
        if e.is_timeout() {
            ProviderError::Network("délai dépassé".into())
        } else if e.is_connect() {
            ProviderError::Network("connexion impossible".into())
        } else {
            ProviderError::Network(e.without_url().to_string())
        }
    }
}

/// Where a candidate comes from and what is needed to fetch it.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum FetchRef {
    BetterLyrics {
        song: String,
        artist: String,
        album: String,
        duration_s: u64,
    },
    Unison {
        video_id: Option<String>,
        numeric_id: Option<u64>,
        song: String,
        artist: String,
        album: String,
        duration_s: Option<u64>,
    },
    Lrclib {
        id: Option<u64>,
        track: Option<String>,
        artist: Option<String>,
        album: Option<String>,
        duration_s: Option<u64>,
    },
    YouLyPlus {
        title: String,
        artist: String,
        album: String,
        duration_s: u64,
    },
    Lrcred {
        isrc: String,
    },
}

/// A lyrics candidate shown in the manual chooser.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LyricsCandidate {
    /// `betterlyrics`, `unison`, `lrclib`, `youlyplus` or `lrcred`.
    pub source: String,
    pub source_label: String,
    pub id: String,
    pub title: String,
    pub artist: String,
    #[serde(default)]
    pub album: String,
    pub duration_ms: Option<u64>,
    pub sync: SyncLevel,
    /// Format label (`TTML`, `LRC enrichi`, ...).
    pub format_label: String,
    /// Plain-text excerpt (may be empty until preview is fetched).
    pub preview: String,
    /// Match score against the current track (0..1), or relevance for a search.
    pub score: f32,
    pub fetch: FetchRef,
}

impl LyricsCandidate {
    /// Stable key for UI selection and manual choices.
    pub fn key(&self) -> String {
        format!("{}:{}", self.source, self.id)
    }

    pub fn sync_label(&self) -> String {
        format!("{} · {}", self.format_label, self.sync.label())
    }
}

#[derive(Debug, Clone)]
pub struct FetchedLyrics {
    pub doc: LyricsDoc,
    pub etag: Option<String>,
    /// Candidate metadata (used for previews and for the manual chooser).
    pub candidate: LyricsCandidate,
}

/// HTTP client plus request throttling shared by every provider.
pub struct ProviderCtx {
    pub http: reqwest::Client,
    pub api_key: String,
    gates: Mutex<HashMap<&'static str, Instant>>,
}

impl ProviderCtx {
    pub fn new(betterlyrics_api_key: String) -> Self {
        let http = reqwest::Client::builder()
            .user_agent(USER_AGENT)
            .timeout(Duration::from_secs(12))
            .connect_timeout(Duration::from_secs(6))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        Self {
            http,
            api_key: betterlyrics_api_key.trim().to_string(),
            gates: Mutex::new(HashMap::new()),
        }
    }

    /// Sleep so that two requests to the same provider are at least
    /// `min_interval_ms` apart. Also waits for any backoff gate set by a 429.
    ///
    /// The gate stores the earliest instant at which the next request may
    /// start: `throttle` moves it to `now + min_interval`, `backoff` pushes it
    /// further into the future so the next `throttle` waits for `Retry-After`.
    pub async fn throttle(&self, provider: &'static str, min_interval_ms: u64) {
        let min = Duration::from_millis(min_interval_ms);
        let mut gates = self.gates.lock().await;
        let now = Instant::now();
        if let Some(gate) = gates.get(provider).copied() {
            let wait = gate.saturating_duration_since(now);
            if !wait.is_zero() {
                tokio::time::sleep(wait).await;
            }
        }
        gates.insert(provider, Instant::now() + min);
    }

    /// Push the throttle gate after a rate-limit response (honors `Retry-After`).
    pub async fn backoff(&self, provider: &'static str, duration: Duration) {
        let mut gates = self.gates.lock().await;
        let until = Instant::now() + duration;
        let entry = gates.entry(provider).or_insert(until);
        if *entry < until {
            *entry = until;
        }
    }
}

fn retry_after_duration(headers: &HeaderMap, attempt: u32) -> Duration {
    let secs = headers
        .get(reqwest::header::RETRY_AFTER)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.trim().parse::<f64>().ok())
        .unwrap_or(1.0)
        .clamp(0.5, 20.0);
    // Deterministic jitter of up to 30% so clients do not retry in sync.
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.subsec_nanos())
        .unwrap_or(0);
    let jitter = 1.0 + (nanos % 300) as f64 / 1000.0 + attempt as f64 * 0.25;
    Duration::from_secs_f64(secs * jitter)
}

/// Perform a GET request, retrying once on 429/503 while honoring Retry-After.
pub(super) async fn get_with_retry(
    ctx: &ProviderCtx,
    provider: &'static str,
    url: &str,
    query: &[(&str, String)],
    headers: &[(&str, String)],
) -> Result<reqwest::Response, ProviderError> {
    let mut attempt = 0u32;
    loop {
        ctx.throttle(provider, throttle_ms(provider)).await;
        let mut req = ctx.http.get(url).query(query);
        for (k, v) in headers {
            req = req.header(*k, v);
        }
        let resp = req.send().await.map_err(ProviderError::from_reqwest)?;
        let status = resp.status();
        if status == reqwest::StatusCode::TOO_MANY_REQUESTS
            || status == reqwest::StatusCode::SERVICE_UNAVAILABLE
        {
            let wait = retry_after_duration(resp.headers(), attempt);
            if attempt == 0 && wait <= Duration::from_secs(12) {
                ctx.backoff(provider, wait).await;
                attempt += 1;
                continue;
            }
            return Err(ProviderError::RateLimited);
        }
        if status == reqwest::StatusCode::NOT_FOUND {
            return Err(ProviderError::NotFound);
        }
        return Ok(resp);
    }
}

pub(super) fn throttle_ms(provider: &str) -> u64 {
    match provider {
        "lrclib" => 400,
        "betterlyrics" => 250,
        "unison" => 150,
        "youlyplus" => 250,
        "lrcred" => 500,
        "musicbrainz" => 1100,
        _ => 300,
    }
}

/// Timeout for the static client used by tests or one-shot calls.
static DEFAULT_CTX: OnceCell<()> = OnceCell::const_new();

pub async fn ensure_default_ctx() {
    let _ = DEFAULT_CTX.get_or_init(|| async {}).await;
}

// ---------------------------------------------------------------------------
// Orchestration
// ---------------------------------------------------------------------------

/// Summary of an automatic fetch across all enabled sources.
#[derive(Debug, Default)]
pub struct AutoOutcome {
    pub best: Option<FetchedLyrics>,
    /// Valid candidates sorted from best to worst.
    pub candidates: Vec<LyricsCandidate>,
    /// Errors per source, for logs and the "no lyrics" hint.
    pub errors: Vec<(String, String)>,
}

#[derive(Debug, Clone)]
pub struct AutoOptions {
    pub instrumental_gap_ms: u64,
}

/// Build a cleaned fetch reference for a track.
pub(super) fn duration_s(duration_ms: Option<u64>) -> u64 {
    duration_ms.map(|d| (d + 500) / 1000).unwrap_or(0)
}

/// Try every enabled source in priority order and pick the best valid result.
pub async fn auto_fetch(
    ctx: &ProviderCtx,
    sources: &SourcesConfig,
    track: &TrackInfo,
    opts: &AutoOptions,
) -> AutoOutcome {
    let mut outcome = AutoOutcome::default();
    let enabled = sources.enabled();
    let mut fetched: Vec<(usize, FetchedLyrics, f32)> = Vec::new();

    for (priority, source) in enabled.iter().enumerate() {
        let result: Result<Option<FetchedLyrics>, ProviderError> = match source.as_str() {
            "betterlyrics" => betterlyrics::auto(ctx, track, opts).await,
            "unison" => unison::auto(ctx, track, opts).await,
            "lrclib" => lrclib::auto(ctx, track, opts).await,
            "youlyplus" => lyricsplus::auto(ctx, track, opts).await,
            "lrcred" => lrcred::auto(ctx, track, opts).await,
            _ => Ok(None),
        };
        match result {
            Ok(Some(mut f)) => {
                let score = match_score(
                    track,
                    &f.candidate.title,
                    &f.candidate.artist,
                    f.candidate.duration_ms,
                );
                f.candidate.score = score.total;
                if !f.candidate.preview.is_empty() || !f.doc.lines.is_empty() {
                    f.candidate.preview = f.doc.preview(3);
                }
                tracing::info!(
                    source = %source,
                    sync = ?f.doc.sync,
                    score = score.total,
                    valid = score.valid,
                    "résultat de source"
                );
                if score.valid {
                    fetched.push((priority, f, score.total));
                }
            }
            Ok(None) => {}
            Err(e) => {
                tracing::warn!(source = %source, "échec de la source : {e}");
                outcome.errors.push((source.clone(), e.to_string()));
            }
        }
    }

    // Prefer the best sync precision, then the best match score, then the
    // source priority order.
    fetched.sort_by(|a, b| {
        b.1.doc
            .sync
            .rank()
            .cmp(&a.1.doc.sync.rank())
            .then(b.2.partial_cmp(&a.2).unwrap_or(std::cmp::Ordering::Equal))
            .then(a.0.cmp(&b.0))
    });
    outcome.candidates = fetched
        .iter()
        .map(|(_, f, _)| f.candidate.clone())
        .collect();
    outcome.best = fetched.into_iter().next().map(|(_, f, _)| f);
    outcome
}

/// Search every enabled source for the manual chooser.
pub async fn search_all(
    ctx: &ProviderCtx,
    sources: &SourcesConfig,
    query: &str,
    hint: Option<&TrackInfo>,
) -> Vec<LyricsCandidate> {
    let query = query.trim();
    let mut out: Vec<LyricsCandidate> = Vec::new();
    for source in sources.enabled() {
        let result: Result<Vec<LyricsCandidate>, ProviderError> = match source.as_str() {
            "betterlyrics" => betterlyrics::search(ctx, query, hint).await,
            "unison" => unison::search(ctx, query, hint).await,
            "lrclib" => lrclib::search(ctx, query, hint).await,
            "youlyplus" => lyricsplus::search(ctx, query, hint).await,
            "lrcred" => lrcred::search(ctx, query, hint).await,
            _ => Ok(Vec::new()),
        };
        match result {
            Ok(mut list) => {
                for c in &mut list {
                    if let Some(t) = hint {
                        let score = match_score(t, &c.title, &c.artist, c.duration_ms);
                        c.score = if score.valid {
                            score.total
                        } else {
                            score.total * 0.5
                        };
                    }
                }
                out.extend(list);
            }
            Err(e) => tracing::warn!(source = %source, "recherche impossible : {e}"),
        }
    }
    out.sort_by(|a, b| {
        b.score
            .partial_cmp(&a.score)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(b.sync.rank().cmp(&a.sync.rank()))
    });
    out
}

/// Fetch the lyrics described by a candidate.
pub async fn fetch_candidate(
    ctx: &ProviderCtx,
    cand: &LyricsCandidate,
) -> Result<FetchedLyrics, ProviderError> {
    match &cand.fetch {
        FetchRef::BetterLyrics {
            song,
            artist,
            album,
            duration_s,
        } => betterlyrics::fetch_lyrics(ctx, song, artist, album, *duration_s).await,
        FetchRef::Unison {
            video_id,
            numeric_id,
            song,
            artist,
            album,
            duration_s,
        } => {
            unison::fetch_lyrics(
                ctx,
                video_id.as_deref(),
                *numeric_id,
                song,
                artist,
                album,
                *duration_s,
            )
            .await
        }
        FetchRef::Lrclib {
            id,
            track,
            artist,
            album,
            duration_s,
        } => {
            lrclib::fetch_lyrics(
                ctx,
                *id,
                track.as_deref(),
                artist.as_deref(),
                album.as_deref(),
                *duration_s,
            )
            .await
        }
        FetchRef::YouLyPlus {
            title,
            artist,
            album,
            duration_s,
        } => lyricsplus::fetch_lyrics(ctx, title, artist, album, *duration_s).await,
        FetchRef::Lrcred { isrc } => lrcred::fetch_lyrics(ctx, isrc).await,
    }
}

/// Fetch a candidate and return a short preview for the manual chooser.
pub async fn preview_candidate(
    ctx: &ProviderCtx,
    cand: &LyricsCandidate,
) -> Result<(FetchedLyrics, String), ProviderError> {
    let fetched = fetch_candidate(ctx, cand).await?;
    let preview = if fetched.doc.instrumental_only {
        "(instrumental — pas de paroles)".to_string()
    } else {
        fetched.doc.preview(5)
    };
    Ok((fetched, preview))
}

/// Short text preview of plain lyrics.
pub(super) fn plain_preview(text: &str, max_lines: usize) -> String {
    text.lines()
        .map(|l| l.trim())
        .filter(|l| !l.is_empty())
        .take(max_lines)
        .collect::<Vec<_>>()
        .join("\n")
}

/// Human label for source ids.
pub fn provider_label(source: &str) -> &'static str {
    match source {
        "betterlyrics" => "Better Lyrics API",
        "unison" => "Unison",
        "lrclib" => "LRCLIB",
        "youlyplus" => "YouLyPlus",
        "lrcred" => "lrc.red",
        "file" => "Fichier local",
        _ => "Inconnue",
    }
}

/// Clean title for building queries.
pub(super) fn clean_query_title(track: &TrackInfo) -> String {
    clean_title(&track.title)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn candidate_key_and_labels() {
        let c = LyricsCandidate {
            source: "lrclib".into(),
            source_label: "LRCLIB".into(),
            id: "42".into(),
            title: "T".into(),
            artist: "A".into(),
            album: String::new(),
            duration_ms: None,
            sync: SyncLevel::Line,
            format_label: "LRC".into(),
            preview: String::new(),
            score: 0.5,
            fetch: FetchRef::Lrclib {
                id: Some(42),
                track: None,
                artist: None,
                album: None,
                duration_s: None,
            },
        };
        assert_eq!(c.key(), "lrclib:42");
        assert_eq!(c.sync_label(), "LRC · ligne");
        assert_eq!(provider_label("unison"), "Unison");
        assert_eq!(provider_label("youlyplus"), "YouLyPlus");
        assert_eq!(provider_label("lrcred"), "lrc.red");
    }

    #[test]
    fn preview_keeps_first_lines() {
        assert_eq!(plain_preview("a\n\n b \nc\nd", 3), "a\nb\nc");
    }
}
