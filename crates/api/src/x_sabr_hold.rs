//! `GET /x/sabr-hold/{videoId}` (sabr-hold): while YouTube holds a
//! video back before its first media (a wait ticket, usually an ad break
//! the viewer does not see), the web player asks how long is left and
//! says so instead of showing a bare spinner. Read from the viewer's own
//! open SABR stream; no request to YouTube.

use axum::Json;
use axum::Router;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, HeaderValue, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use extractor::Extractor;
use model::video_id::VideoId;
use serde::Serialize;

use crate::api_error::ApiError;
use crate::client_addr::PeerAddr;
use crate::config::ApiState;
use crate::sabr_serve::SabrKey;

/// The answer: the wait left (0 when none is announced) and whether it is
/// an ad break.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct HoldAnswer {
    hold_ms: u64,
    ad_break: bool,
}

async fn sabr_hold<E>(
    State(state): State<ApiState<E>>,
    peer: PeerAddr,
    headers: HeaderMap,
    Path(video_id): Path<String>,
) -> Response
where
    E: Extractor + Send + Sync + 'static,
{
    let Ok(video_id) = VideoId::try_new(video_id.as_str()) else {
        return ApiError::invalid_request("invalid video id").into_response();
    };
    let key = SabrKey {
        owner: crate::sabr_proxy::owner_for(&state, &headers, peer.0).await,
        video_id: video_id.as_str().to_owned(),
    };
    let hold = state.sabr.hold(&key);
    let answer = HoldAnswer {
        hold_ms: hold.map_or(0, |hold| {
            u64::try_from(hold.remaining.as_millis()).unwrap_or(u64::MAX)
        }),
        ad_break: hold.is_some_and(|hold| hold.ad_break),
    };
    // Per viewer: never cached by anyone.
    let mut response = Json(answer).into_response();
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store"),
    );
    response
}

/// The `/x/sabr-hold/{videoId}` route.
pub(crate) fn sabr_hold_routes<E>() -> Router<ApiState<E>>
where
    E: Extractor + Send + Sync + 'static,
{
    Router::new().route("/x/sabr-hold/{video_id}", get(sabr_hold::<E>))
}
