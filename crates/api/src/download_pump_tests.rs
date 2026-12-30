//! Unit tests for the download stall guard (paused tokio time).

use std::time::Duration;

use axum::body::Bytes;

use super::{STALL_TIMEOUT, pump};
use crate::client_slots::ClientSlots;

/// An endless source of small chunks.
fn endless() -> impl futures_util::Stream<Item = Result<Bytes, std::io::Error>> + Send + 'static {
    futures_util::stream::repeat_with(|| Ok(Bytes::from_static(b"chunk")))
}

/// Lets the pump task run until it is waiting again.
async fn settle() {
    for _ in 0..10 {
        tokio::task::yield_now().await;
    }
}

#[tokio::test(start_paused = true)]
async fn a_stalled_reader_loses_the_download() {
    let slots = ClientSlots::new(1);
    let slot = slots.try_acquire("addr:192.0.2.1").expect("a free slot");
    let _body = pump(endless(), slot, STALL_TIMEOUT);
    settle().await;
    tokio::time::sleep(STALL_TIMEOUT / 2).await;
    settle().await;
    assert_eq!(
        slots.held_by("addr:192.0.2.1"),
        1,
        "the download holds its slot while within the stall bound"
    );
    tokio::time::sleep(STALL_TIMEOUT).await;
    settle().await;
    assert_eq!(
        slots.held_by("addr:192.0.2.1"),
        0,
        "a reader that took nothing for the bound lost the download"
    );
}

#[tokio::test(start_paused = true)]
async fn a_reading_client_gets_every_byte_and_frees_the_slot() {
    let slots = ClientSlots::new(1);
    let slot = slots.try_acquire("u1").expect("a free slot");
    let source = futures_util::stream::iter(vec![
        Ok(Bytes::from_static(b"ab")),
        Ok(Bytes::from_static(b"cd")),
    ]);
    let body = pump(source, slot, Duration::from_secs(1));
    let bytes = axum::body::to_bytes(body, 1024)
        .await
        .expect("the body reads to its end");
    assert_eq!(&bytes[..], b"abcd", "every chunk arrives in order");
    settle().await;
    assert_eq!(slots.held_by("u1"), 0, "a finished download frees its slot");
}

#[tokio::test(start_paused = true)]
async fn a_failed_source_ends_the_body_with_an_error() {
    let slots = ClientSlots::new(1);
    let slot = slots.try_acquire("u1").expect("a free slot");
    let source = futures_util::stream::iter(vec![
        Ok(Bytes::from_static(b"ab")),
        Err(std::io::Error::other("upstream read failed")),
        Ok(Bytes::from_static(b"never")),
    ]);
    let body = pump(source, slot, Duration::from_secs(1));
    let result = axum::body::to_bytes(body, 1024).await;
    assert!(result.is_err(), "the failure reaches the client");
    settle().await;
    assert_eq!(slots.held_by("u1"), 0, "a failed download frees its slot");
}

#[tokio::test(start_paused = true)]
async fn a_client_that_goes_away_frees_the_slot() {
    let slots = ClientSlots::new(1);
    let slot = slots.try_acquire("u1").expect("a free slot");
    let body = pump(endless(), slot, STALL_TIMEOUT);
    settle().await;
    drop(body);
    settle().await;
    assert_eq!(slots.held_by("u1"), 0, "a dropped body frees its slot");
}
