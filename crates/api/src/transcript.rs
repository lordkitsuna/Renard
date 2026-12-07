//! Video transcripts (Phase 7.5): one caption track of a video as plain,
//! timed lines, read server-side from YouTube's caption file in its JSON
//! form (`fmt=json3`). Served as `GET /x/transcript/{videoId}?lang=` and
//! shown on the web watch page.

use std::sync::OnceLock;
use std::time::Duration;

use extractor::Extractor;
use model::streams::Subtitle;
use model::video_id::VideoId;
use serde::Serialize;
use serde_json::Value;

use crate::config::ApiState;

/// The largest caption file read (a multi-hour auto-caption track in
/// json3 is a few hundred KiB).
const MAX_CAPTION_BYTES: usize = 4 * 1024 * 1024;
/// How long the caption fetch may take.
const CAPTION_FETCH_TIMEOUT: Duration = Duration::from_secs(15);
/// The most lines one transcript returns.
const MAX_CUES: usize = 20_000;

/// One timed line.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TranscriptCue {
    /// Start, in milliseconds from the start of the video.
    pub start_ms: u64,
    /// End, in milliseconds.
    pub end_ms: u64,
    /// The spoken text, whitespace collapsed.
    pub text: String,
}

/// One caption track a transcript can be read from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TranscriptTrack {
    /// Language code (`en`, `de`, ...).
    pub code: String,
    /// Display name (usually the language).
    pub name: String,
    /// Whether YouTube generated it from the audio.
    pub auto_generated: bool,
}

/// A transcript: the track it was read from, every track of the video,
/// and the lines.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Transcript {
    /// The track the lines come from.
    pub track: TranscriptTrack,
    /// All tracks of the video, in YouTube's order.
    pub tracks: Vec<TranscriptTrack>,
    /// The lines, in time order.
    pub cues: Vec<TranscriptCue>,
}

/// Why there is no transcript.
#[derive(Debug, Clone)]
pub enum TranscriptError {
    /// Not a video id.
    InvalidVideo,
    /// The video could not be read (the extractor's error, mapped by the
    /// caller like every other video lookup).
    Video(extractor::ExtractError),
    /// The video has no caption track (in that language).
    NoCaptions,
    /// The caption file could not be fetched or read.
    Unavailable,
}

impl TranscriptError {
    /// The viewer-facing explanation.
    #[must_use]
    pub fn message(&self) -> &'static str {
        match self {
            Self::InvalidVideo => "That is not a video id.",
            Self::Video(_) => "The video could not be loaded.",
            Self::NoCaptions => "This video has no transcript.",
            Self::Unavailable => "The transcript could not be loaded. Try again in a minute.",
        }
    }
}

fn track_of(subtitle: &Subtitle) -> Option<TranscriptTrack> {
    let code = subtitle.code.clone().filter(|code| !code.is_empty())?;
    Some(TranscriptTrack {
        name: subtitle.name.clone().unwrap_or_else(|| code.clone()),
        code,
        auto_generated: subtitle.auto_generated,
    })
}

/// The index of the track to read: the requested language (a human track
/// before a generated one), else English, else the first human track,
/// else the first track.
#[must_use]
pub fn choose_track(subtitles: &[Subtitle], lang: Option<&str>) -> Option<usize> {
    let usable = |subtitle: &Subtitle| {
        subtitle.url.as_deref().is_some_and(|url| !url.is_empty())
            && subtitle
                .code
                .as_deref()
                .is_some_and(|code| !code.is_empty())
    };
    let find = |want: &dyn Fn(&Subtitle) -> bool| {
        subtitles
            .iter()
            .position(|subtitle| usable(subtitle) && want(subtitle))
    };
    let code_is = |code: &str| {
        let code = code.to_owned();
        move |subtitle: &Subtitle| subtitle.code.as_deref() == Some(code.as_str())
    };
    if let Some(lang) = lang.filter(|lang| !lang.is_empty()) {
        let matches = code_is(lang);
        return find(&|s| matches(s) && !s.auto_generated).or_else(|| find(&matches));
    }
    let english = |subtitle: &Subtitle| {
        subtitle
            .code
            .as_deref()
            .is_some_and(|code| code == "en" || code.starts_with("en-"))
    };
    find(&|s| english(s) && !s.auto_generated)
        .or_else(|| find(&|s| !s.auto_generated))
        .or_else(|| find(&english))
        .or_else(|| find(&|_| true))
}

/// The caption URL asking for the json3 form (any `fmt` replaced).
#[must_use]
pub fn json3_url(base: &str) -> String {
    let (path, query) = base.split_once('?').unwrap_or((base, ""));
    let mut pairs: Vec<&str> = query
        .split('&')
        .filter(|pair| !pair.is_empty() && !pair.starts_with("fmt="))
        .collect();
    pairs.push("fmt=json3");
    format!("{path}?{}", pairs.join("&"))
}

/// The lines of a json3 caption file: one per event with text, newlines
/// and runs of whitespace collapsed, empty events dropped.
#[must_use]
pub fn parse_json3(document: &Value) -> Vec<TranscriptCue> {
    let Some(events) = document.get("events").and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut cues = Vec::new();
    for event in events {
        let Some(segs) = event.get("segs").and_then(Value::as_array) else {
            continue;
        };
        let raw: String = segs
            .iter()
            .filter_map(|seg| seg.get("utf8").and_then(Value::as_str))
            .collect();
        let text = raw.split_whitespace().collect::<Vec<_>>().join(" ");
        if text.is_empty() {
            continue;
        }
        let start_ms = event.get("tStartMs").and_then(Value::as_u64).unwrap_or(0);
        let duration = event
            .get("dDurationMs")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        cues.push(TranscriptCue {
            start_ms,
            end_ms: start_ms.saturating_add(duration),
            text,
        });
        if cues.len() >= MAX_CUES {
            break;
        }
    }
    cues.sort_by_key(|cue| cue.start_ms);
    cues
}

fn http() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| proxy::client(&["youtube.com".to_owned()]))
}

/// Fetches one caption file (bounded in time and size) as JSON.
async fn fetch_json3(base: &str) -> Result<Value, TranscriptError> {
    let url = json3_url(base);
    if !url.starts_with("https://www.youtube.com/") {
        return Err(TranscriptError::Unavailable);
    }
    let mut response = http()
        .get(&url)
        .timeout(CAPTION_FETCH_TIMEOUT)
        .send()
        .await
        .map_err(|_| TranscriptError::Unavailable)?;
    if !response.status().is_success() {
        return Err(TranscriptError::Unavailable);
    }
    let mut body = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| TranscriptError::Unavailable)?
    {
        if body.len() + chunk.len() > MAX_CAPTION_BYTES {
            return Err(TranscriptError::Unavailable);
        }
        body.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&body).map_err(|_| TranscriptError::Unavailable)
}

/// The transcript of `video_id` in `lang` (or the best track, see
/// [`choose_track`]).
///
/// # Errors
/// See [`TranscriptError`].
pub async fn video_transcript<E>(
    state: &ApiState<E>,
    video_id: &str,
    lang: Option<&str>,
) -> Result<Transcript, TranscriptError>
where
    E: Extractor + Send + Sync + 'static,
{
    let id = VideoId::try_new(video_id).map_err(|_| TranscriptError::InvalidVideo)?;
    let streams = state
        .extractor
        .streams(&id)
        .await
        .map_err(TranscriptError::Video)?;
    let index = choose_track(&streams.subtitles, lang).ok_or(TranscriptError::NoCaptions)?;
    let chosen = &streams.subtitles[index];
    let track = track_of(chosen).ok_or(TranscriptError::NoCaptions)?;
    let base = chosen.url.as_deref().ok_or(TranscriptError::NoCaptions)?;
    let document = fetch_json3(base).await?;
    let cues = parse_json3(&document);
    if cues.is_empty() {
        return Err(TranscriptError::Unavailable);
    }
    Ok(Transcript {
        track,
        tracks: streams.subtitles.iter().filter_map(track_of).collect(),
        cues,
    })
}

/// `GET /x/transcript/{videoId}?lang=<code>`: the transcript as JSON
/// (`{track, tracks, cues: [{startMs, endMs, text}]}`), cached an hour.
/// 400 for a bad id, 404 without captions, 502 when the caption file
/// cannot be read; video errors map like `/streams`.
pub(crate) async fn transcript_route<E>(
    axum::extract::State(state): axum::extract::State<ApiState<E>>,
    axum::extract::Path(video_id): axum::extract::Path<String>,
    axum::extract::Query(query): axum::extract::Query<std::collections::HashMap<String, String>>,
) -> Result<axum::response::Response, crate::api_error::ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    use crate::api_error::ApiError;
    use axum::response::IntoResponse;
    let lang = query.get("lang").map(String::as_str);
    let transcript =
        video_transcript(&state, &video_id, lang)
            .await
            .map_err(|error| match error {
                TranscriptError::InvalidVideo => ApiError::invalid_request("invalid video id"),
                TranscriptError::Video(error) => ApiError::from(error),
                TranscriptError::NoCaptions => ApiError::not_found("this video has no transcript"),
                TranscriptError::Unavailable => {
                    ApiError::upstream("the transcript could not be loaded")
                }
            })?;
    let mut response = axum::Json(transcript).into_response();
    response.headers_mut().insert(
        axum::http::header::CACHE_CONTROL,
        axum::http::HeaderValue::from_static("public, max-age=3600"),
    );
    Ok(response)
}

#[cfg(test)]
#[path = "transcript_tests.rs"]
mod tests;
