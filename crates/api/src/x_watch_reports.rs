//! `POST /x/watch-report` (yt-watch-reports): the web player says what it
//! does, and for a viewer who watches signed in the server sends the
//! playback reports YouTube's own page would ([`crate::watch_reports`]).
//!
//! Body: `{"videoId", "event": "play"|"pause"|"seek"|"tick"|"end",
//! "position", "from" (seek only), "volume" (0-100), "muted"}`. Always 204
//! for a valid body, also when nothing is sent (a guest stream, a paused
//! account): the player has nothing to do with the answer. Reports go out
//! in the background, after the answer.

use std::time::Instant;

use axum::Router;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use extractor::Extractor;
use model::video_id::VideoId;
use serde::Deserialize;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use crate::api_error::ApiError;
use crate::client_addr::PeerAddr;
use crate::config::ApiState;
use crate::watch_reports::{EventInput, PlayerEvent};

/// The player's event, as `POST /x/watch-report` takes it.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct WatchEvent {
    video_id: String,
    event: EventName,
    position: f64,
    #[serde(default)]
    from: Option<f64>,
    #[serde(default = "full_volume")]
    volume: u8,
    #[serde(default)]
    muted: bool,
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
enum EventName {
    Play,
    Pause,
    Seek,
    Tick,
    End,
}

fn full_volume() -> u8 {
    100
}

async fn watch_report<E>(
    State(state): State<ApiState<E>>,
    peer: PeerAddr,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> Response
where
    E: Extractor + Send + Sync + 'static,
{
    // The web session cookie is a browser credential: a cross-site page
    // must not report for the viewer, so it needs this site's Origin, as
    // the /ui POSTs do. An API key or session token header needs none.
    let by_header = headers.contains_key(header::AUTHORIZATION);
    let trust = state.limits.trust_forwarded_for();
    if !by_header && !crate::web_session::request_origin_ok(&headers, peer, trust) {
        return ApiError::forbidden("cross-site request rejected").into_response();
    }
    let Ok(body) = serde_json::from_slice::<WatchEvent>(&body) else {
        return ApiError::invalid_request("expected a watch event").into_response();
    };
    let Ok(video_id) = VideoId::try_new(body.video_id.as_str()) else {
        return ApiError::invalid_request("invalid video id").into_response();
    };
    let event = match (body.event, body.from) {
        (EventName::Play, _) => PlayerEvent::Play,
        (EventName::Pause, _) => PlayerEvent::Pause,
        (EventName::Seek, Some(from)) => PlayerEvent::Seek { from },
        (EventName::Seek, None) => {
            return ApiError::invalid_request("a seek needs from").into_response();
        }
        (EventName::Tick, _) => PlayerEvent::Tick,
        (EventName::End, _) => PlayerEvent::End,
    };
    let Some(user) = crate::sabr_proxy::viewer_id(&state, &headers).await else {
        return StatusCode::NO_CONTENT.into_response();
    };
    let input = EventInput {
        event,
        position: body.position,
        volume: body.volume.min(100),
        muted: body.muted,
    };
    let due = state.youtube_cookies.watch_reports.on_event(
        user,
        video_id.as_str(),
        input,
        Instant::now(),
    );
    if due.is_empty() {
        return StatusCode::NO_CONTENT.into_response();
    }
    // The account the video was fetched as: the kept session, else the
    // stored cookies. None while the account is paused (fix-account-pause).
    let credentials =
        match crate::x_youtube_cookies::kept_viewer_credentials(&state, &headers).await {
            Some(credentials) => Some(credentials),
            None => crate::x_youtube_cookies::viewer_credentials(&state, &headers).await,
        };
    let Some(credentials) = credentials else {
        return StatusCode::NO_CONTENT.into_response();
    };
    let extractor = state.extractor.clone();
    tokio::spawn(async move {
        for report in due {
            if let Err(error) = extractor
                .send_watch_report(&report.url, &video_id, &credentials)
                .await
            {
                // The error never holds the URL (rustypipe patch 22).
                eprintln!(
                    "{} WARN watch-report: a {:?} report for {} failed: {error}",
                    OffsetDateTime::now_utc()
                        .format(&Rfc3339)
                        .unwrap_or_default(),
                    report.kind,
                    video_id.as_str(),
                );
                break;
            }
        }
    });
    StatusCode::NO_CONTENT.into_response()
}

/// The `/x/watch-report` route.
pub(crate) fn watch_report_routes<E>() -> Router<ApiState<E>>
where
    E: Extractor + Send + Sync + 'static,
{
    Router::new().route("/x/watch-report", post(watch_report::<E>))
}
