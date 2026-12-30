//! Seeds a fresh SABR stream with every format's init segment and
//! container index (`init ‖ index`, MP4 `sidx` or WebM Cues), range-GOT
//! from the plain upstream URLs of the same player response. Without it
//! the manifest only lists the formats YouTube pushes on its own during
//! the first seconds (one video quality), and the manifest waits for
//! those pushes (sabr-ladder-1).

use std::collections::HashMap;
use std::sync::OnceLock;
use std::time::Duration;

use bytes::Bytes;
use model::streams::PipedStream;
use model::streams::Streams;
use sabr::FormatDescription;
use sabr::FormatId;
use sabr::SabrStream;

/// How long the whole seeding may take; formats still missing then are
/// left to the session's own pushes, exactly as before.
const SABR_INDEX_SEED_TIMEOUT: Duration = Duration::from_secs(5);

/// One format to seed: where its `init ‖ index` bytes are and how many of
/// them are the init. Its `Debug` leaves the URL out (a signed upstream
/// address, often with the PO token).
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct IndexSeed {
    pub(crate) format: FormatId,
    pub(crate) url: String,
    pub(crate) init_len: usize,
    /// Last byte of the index (inclusive), the end of the range GET.
    pub(crate) index_end: u64,
}

impl std::fmt::Debug for IndexSeed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("IndexSeed")
            .field("format", &self.format)
            .field("init_len", &self.init_len)
            .field("index_end", &self.index_end)
            .finish_non_exhaustive()
    }
}

/// The seeds the stream's formats allow: every format whose player
/// metadata places the init at byte 0 with the index right behind it and
/// that has a plain upstream URL (`urls`, by itag).
pub(crate) fn index_seeds(
    streams: &Streams,
    formats: &[FormatDescription],
    urls: &HashMap<i32, String>,
) -> Vec<IndexSeed> {
    let mut seeds = Vec::new();
    for format in formats {
        let itag = format.key.itag;
        let Some(meta) = player_meta(streams, itag) else {
            continue;
        };
        let Some(url) = urls.get(&itag) else {
            continue;
        };
        let (Ok(init_end), Ok(index_end)) =
            (u64::try_from(meta.init_end), u64::try_from(meta.index_end))
        else {
            continue;
        };
        if meta.init_start != 0 || meta.index_start <= meta.init_end || index_end <= init_end {
            continue;
        }
        let Ok(init_len) = usize::try_from(init_end + 1) else {
            continue;
        };
        seeds.push(IndexSeed {
            format: FormatId {
                itag,
                last_modified: format.key.last_modified,
                xtags: format.xtags.clone(),
            },
            url: url.clone(),
            init_len,
            index_end,
        });
    }
    seeds
}

/// Where each format's bytes can be range-GOT, by itag: the fresh
/// answer's own URL (`fresh_urls`, already carrying its PO token) when it
/// has one, else the plain answer's URL for the same file (same itag and
/// `lastModified`, non-empty URL).
pub(crate) fn seed_urls(
    fresh: &Streams,
    fresh_urls: &HashMap<i32, String>,
    plain: Option<&Streams>,
) -> HashMap<i32, String> {
    let mut urls = HashMap::new();
    // The pool the session asks for (dubbed tracks share the original's
    // itags; a dub's entry would take the original's slot).
    let fresh_audio = crate::sabr_serve::original_audio(&fresh.audio_streams);
    for meta in fresh.video_streams.iter().chain(fresh_audio.iter()) {
        if let Some(url) = fresh_urls.get(&meta.itag) {
            urls.insert(meta.itag, url.clone());
            continue;
        }
        let same_file = plain.and_then(|plain| {
            plain
                .video_streams
                .iter()
                .chain(plain.audio_streams.iter())
                .find(|candidate| {
                    candidate.itag == meta.itag
                        && candidate.xtags == meta.xtags
                        && candidate.last_modified.is_some()
                        && candidate.last_modified == meta.last_modified
                })
        });
        if let Some(url) = same_file
            .and_then(|candidate| candidate.url.as_ref())
            .filter(|url| !url.is_empty())
        {
            urls.insert(meta.itag, url.clone());
        }
    }
    urls
}

/// The player metadata of one itag (video, or audio of the original
/// track: a dubbed track shares the itag but not the byte ranges).
fn player_meta(streams: &Streams, itag: i32) -> Option<PipedStream> {
    streams
        .video_streams
        .iter()
        .find(|stream| stream.itag == itag)
        .cloned()
        .or_else(|| {
            crate::sabr_serve::original_audio(&streams.audio_streams)
                .into_iter()
                .find(|stream| stream.itag == itag)
        })
}

/// Fetch every seed concurrently and hand the bytes to the stream. A
/// failed, short or slow fetch only leaves that format to the session's
/// pushes: each fetch has its own [`SABR_INDEX_SEED_TIMEOUT`], so the
/// whole seeding still ends by then (fix-seed-timeout: one timeout over
/// all of them dropped every finished seed when a single fetch was slow).
/// The URLs are signed upstream addresses: never logged.
pub(crate) async fn seed_stream(stream: &SabrStream, seeds: Vec<IndexSeed>) {
    let fetch = |seed: &IndexSeed| {
        let seed = seed.clone();
        async move { fetch_seed(&seed).await }
    };
    for (seed, bytes) in fetch_all(seeds, fetch).await {
        stream.seed_init_and_index(&seed.format, bytes, seed.init_len);
    }
}

/// Runs `fetch` for every seed concurrently, each under its own
/// [`SABR_INDEX_SEED_TIMEOUT`]; the seeds that came back, in order.
async fn fetch_all<F, Fut>(seeds: Vec<IndexSeed>, fetch: F) -> Vec<(IndexSeed, Bytes)>
where
    F: Fn(&IndexSeed) -> Fut,
    Fut: std::future::Future<Output = Option<Bytes>>,
{
    let fetch = &fetch;
    let fetches = seeds.into_iter().map(|seed| async move {
        let bytes = tokio::time::timeout(SABR_INDEX_SEED_TIMEOUT, fetch(&seed))
            .await
            .ok()??;
        Some((seed, bytes))
    });
    futures_util::future::join_all(fetches)
        .await
        .into_iter()
        .flatten()
        .collect()
}

/// The one client for the plain upstream range GETs of SABR streams (the
/// seeds here, the init fallbacks in `sabr_serve`): built once, so a
/// stream open no longer builds a client (TLS setup, its own connection
/// pool) per format and every GET can reuse the pool's connections.
pub(crate) fn upstream_client() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| proxy::client(&[]))
}

/// Whether the plain upstream range GETs of SABR streams (the seeds here,
/// the init fallbacks in `sabr_serve`) may fetch `url`: https on one of
/// the proxy's allowed hosts (YouTube's own). The URL comes from
/// YouTube's answer; the check keeps a bad one from reaching any other
/// host, the same rule the HLS index fetch follows.
pub(crate) fn upstream_allowed(url: &str) -> bool {
    static ALLOWED: OnceLock<Vec<String>> = OnceLock::new();
    let allowed = ALLOWED.get_or_init(|| proxy::ProxyConfig::default().allowed_domains);
    url::Url::parse(url).is_ok_and(|parsed| proxy::redirect_allowed(&parsed, allowed))
}

/// Range-GET `0..=index_end` of one format; `None` unless the full range
/// came back.
async fn fetch_seed(seed: &IndexSeed) -> Option<Bytes> {
    if !upstream_allowed(&seed.url) {
        return None;
    }
    let response = upstream_client()
        .get(&seed.url)
        .header(
            reqwest::header::RANGE,
            format!("bytes=0-{}", seed.index_end),
        )
        .timeout(SABR_INDEX_SEED_TIMEOUT)
        .send()
        .await
        .ok()?;
    if !response.status().is_success() {
        return None;
    }
    let bytes = response.bytes().await.ok()?;
    let expected = usize::try_from(seed.index_end + 1).ok()?;
    (bytes.len() == expected).then_some(bytes)
}

#[cfg(test)]
#[path = "sabr_index_seed_tests.rs"]
mod tests;
