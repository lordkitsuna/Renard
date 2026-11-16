//! Regression test for the background feed refresher: the task must run on
//! a worker thread with the default (2 MiB) stack size. Before the fix, one
//! refresh cycle instantiated separate 1/2/3/4-way `tokio::join!` state
//! machines (each arm embeds a full channel refresh: an HTTP fetch + RSS
//! parse, ~115 KiB per future in a debug build), so the refresh cycle's poll
//! frame (~903 KiB) plus the rest of the worker poll chain overflowed the
//! worker stack on the first tick, aborting the whole process.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use db::TestDb;
use extractor::CacheConfig;
use extractor::CachedExtractor;
use extractor::RateLimitConfig;
use extractor::RateLimitedExtractor;
use extractor::RustyPipeExtractor;
use server::feed_refresh_loop::spawn_feed_refresh;
use server::feed_rss::RSS_BASE_URL;

/// Start the refresher exactly like `main` does — same real extractor chain
/// (`RustyPipeExtractor` inside `RateLimitedExtractor` inside
/// `CachedExtractor`) and same arguments — and observe it for a few seconds:
/// the first tick (immediate) must complete against the empty per-test
/// database without the task dying. On the pre-fix code the worker thread
/// overflows its stack during the first tick and the process aborts. The
/// database is empty, so no channel is actually refreshed and the extractor
/// is never called; what this test exercises is the size of the poll frame
/// the runtime allocates for the refresh cycle, which depends only on the
/// extractor type.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "requires test database"]
async fn feed_refresh_task_runs_on_default_worker_stack() {
    let test_db = TestDb::new().await;
    let db = test_db.db().clone();
    let storage_dir = Path::new(&std::env::temp_dir()).join("rustpiped-test-extractor");
    let inner = RustyPipeExtractor::new(&storage_dir).expect("real extractor for the frame size");
    let rate_limited = RateLimitedExtractor::new(inner, RateLimitConfig::default());
    let extractor = Arc::new(CachedExtractor::new(rate_limited, CacheConfig::default()));
    let client = reqwest::Client::new();
    let mut handle = spawn_feed_refresh(db, extractor, client, RSS_BASE_URL.to_string());
    // The refresher loop never returns; if it has ended within the window it
    // must be an error, which we report. If it is still running, the first
    // tick (which immediately ran the maintenance pass and a refresh cycle
    // against the empty database) survived on the default worker stack.
    let ended = tokio::time::timeout(Duration::from_secs(5), &mut handle).await;
    if let Ok(result) = ended {
        result.expect("the feed refresher task must never finish");
    }
}
