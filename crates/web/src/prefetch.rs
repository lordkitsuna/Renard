//! Hover prefetch (prefetch-1, after the 12-09 benchmark: a cold watch
//! page waits 1.5 s on YouTube, a warm one 40 ms): `GET /ui/prefetch?v=`
//! warms the server's metadata cache with what the watch page needs (the
//! video's streams and its first comments page) and answers 204 with no
//! body. ui.js calls it when the pointer rests on a watch link. Concurrent
//! fetches of one key coalesce in the cache, so a click during a prefetch
//! waits for the same upstream request instead of starting a second one.

use std::collections::HashMap;

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use extractor::Extractor;
use model::VideoId;

use api::ApiState;

/// `GET /ui/prefetch?v=<id>`: 204 once the cache is warm (or the fetch
/// failed: a prefetch never reports errors); 400 for a missing or bad id.
pub async fn prefetch<E>(
    state: State<ApiState<E>>,
    query: Query<HashMap<String, String>>,
) -> Response
where
    E: Extractor + Send + Sync + 'static,
{
    let Some(video) = query
        .get("v")
        .and_then(|id| VideoId::try_new(id.as_str()).ok())
    else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    // The streams first: the watch page's slow part. The comments page
    // only if the video answered (no second upstream call for a refusal).
    let extractor = &state.0.extractor;
    if Box::pin(extractor.streams(&video)).await.is_ok() {
        let _ = Box::pin(extractor.comments(&video)).await;
    }
    StatusCode::NO_CONTENT.into_response()
}
