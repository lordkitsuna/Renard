//! The stall guard of a download body (decisions-d): the bytes are
//! produced by a task that hands each chunk to the response body and
//! gives up when the client has not taken one for [`STALL_TIMEOUT`]. A
//! client that stops reading (but keeps the connection open) would
//! otherwise hold its download slots, and the upstream connection, for as
//! long as it likes.

use std::time::Duration;

use axum::body::{Body, Bytes};
use futures_util::{Stream, StreamExt};
use tokio::sync::mpsc;

/// How long the client may leave a chunk untaken before the download is
/// dropped. Time spent waiting for the upstream does not count.
pub(crate) const STALL_TIMEOUT: Duration = Duration::from_secs(60);

/// A body sending `source`'s chunks, holding `guard` (the download's
/// slots) until the source ends, fails, the client goes away, or the
/// client stalls for `stall`. A dropped download ends the body short, so
/// the client sees a failed download, never a corrupt one.
pub(crate) fn pump<S, G>(source: S, guard: G, stall: Duration) -> Body
where
    S: Stream<Item = Result<Bytes, std::io::Error>> + Send + 'static,
    G: Send + 'static,
{
    let (sender, receiver) = mpsc::channel(1);
    tokio::spawn(async move {
        let _guard = guard;
        let mut source = std::pin::pin!(source);
        while let Some(item) = source.next().await {
            let failed = item.is_err();
            match tokio::time::timeout(stall, sender.send(item)).await {
                // Taken: go on, unless that was the failure.
                Ok(Ok(())) if !failed => {}
                // The failure was sent, the client went away, or the
                // client stalled: stop fetching and free the slots.
                _ => return,
            }
        }
    });
    let chunks = futures_util::stream::unfold(receiver, |mut receiver| async move {
        receiver.recv().await.map(|item| (item, receiver))
    });
    Body::from_stream(chunks)
}

#[cfg(test)]
#[path = "download_pump_tests.rs"]
mod tests;
