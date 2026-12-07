//! The transcript on the watch page (Phase 7.5): a "Show transcript" link
//! that loads the lines through htmx in place, language links, and lines
//! whose timestamps seek the playing video (player.js `data-seek`).
//! Without JavaScript the link opens `/ui/transcript?v=` as its own page.

use std::collections::HashMap;

use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{Html, IntoResponse, Response};
use extractor::Extractor;
use maud::{Markup, html};

use api::{ApiState, Transcript, TranscriptError, WebSession, WebSessionRejection};

use crate::format::format_duration;
use crate::layout::{SessionView, layout};
use crate::urlenc::url_encode;

/// The transcript URL of video `id` in language `lang` (default track
/// when `None`).
fn transcript_url(id: &str, lang: Option<&str>) -> String {
    match lang {
        Some(lang) => format!(
            "/ui/transcript?v={}&lang={}",
            url_encode(id),
            url_encode(lang)
        ),
        None => format!("/ui/transcript?v={}", url_encode(id)),
    }
}

/// The watch page's closed transcript section: one link that swaps the
/// whole section for the loaded transcript.
pub(crate) fn transcript_slot(id: &str) -> Markup {
    let url = transcript_url(id, None);
    html! {
        section class="transcript" id="transcript" {
            h2 { "Transcript" }
            a class="transcript-open" href=(url)
                hx-get=(url) hx-target="#transcript" hx-swap="outerHTML" {
                "Show transcript"
            }
        }
    }
}

/// The loaded transcript section: the other languages as links (swapped
/// in place too), then the lines with seek links.
pub(crate) fn transcript_section(id: &str, transcript: &Transcript) -> Markup {
    let current = &transcript.track;
    html! {
        section class="transcript" id="transcript" {
            h2 { "Transcript" }
            p class="transcript-track" {
                (current.name)
                @if current.auto_generated { " (auto-generated)" }
            }
            @if transcript.tracks.len() > 1 {
                ul class="transcript-langs" {
                    @for track in &transcript.tracks {
                        @if track != current {
                            @let url = transcript_url(id, Some(&track.code));
                            li {
                                a href=(url) hx-get=(url) hx-target="#transcript"
                                    hx-swap="outerHTML" {
                                    (track.name)
                                    @if track.auto_generated { " (auto)" }
                                }
                            }
                        }
                    }
                }
            }
            ol class="transcript-lines" {
                @for cue in &transcript.cues {
                    @let seconds = cue.start_ms / 1000;
                    li {
                        a class="transcript-time"
                            href=(format!("/ui/watch?v={}&t={seconds}", url_encode(id)))
                            data-seek=(seconds) data-seek-video=(id) {
                            (format_duration(seconds))
                        }
                        " "
                        span class="transcript-text" { (cue.text) }
                    }
                }
            }
        }
    }
}

/// The section with a message instead of lines.
pub(crate) fn transcript_message(message: &str) -> Markup {
    html! {
        section class="transcript" id="transcript" {
            h2 { "Transcript" }
            p class="transcript-missing" { (message) }
        }
    }
}

/// `GET /ui/transcript?v=<id>&lang=<code>`: from htmx the section alone
/// (always 200, so htmx swaps the message in too); otherwise a page with
/// the section and a link back to the video.
pub async fn transcript_page<E>(
    state: State<ApiState<E>>,
    session: Result<WebSession, WebSessionRejection>,
    Query(query): Query<HashMap<String, String>>,
    headers: HeaderMap,
) -> Response
where
    E: Extractor + Send + Sync + 'static,
{
    let id = query.get("v").map(String::as_str).unwrap_or_default();
    let lang = query.get("lang").map(String::as_str);
    let result = api::video_transcript(&state, id, lang).await;
    let (status, section) = match &result {
        Ok(transcript) => (StatusCode::OK, transcript_section(id, transcript)),
        Err(error @ TranscriptError::InvalidVideo) => {
            (StatusCode::BAD_REQUEST, transcript_message(error.message()))
        }
        Err(error @ (TranscriptError::NoCaptions | TranscriptError::Video(_))) => {
            (StatusCode::NOT_FOUND, transcript_message(error.message()))
        }
        Err(error @ TranscriptError::Unavailable) => {
            (StatusCode::BAD_GATEWAY, transcript_message(error.message()))
        }
    };
    if headers.contains_key("hx-request") {
        return Html(section.into_string()).into_response();
    }
    let view = session.as_ref().ok().map(SessionView::from_session);
    let valid = result.is_ok() || !matches!(result, Err(TranscriptError::InvalidVideo));
    let body = html! {
        (section)
        @if valid {
            p { a href=(format!("/ui/watch?v={}", url_encode(id))) { "Back to the video" } }
        }
    };
    (
        status,
        Html(layout("Transcript", view.as_ref(), "", body).into_string()),
    )
        .into_response()
}

#[cfg(test)]
#[path = "transcript_tests.rs"]
mod tests;
