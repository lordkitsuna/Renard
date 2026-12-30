//! Unit tests for the per-user send counter: the window, the limit, the
//! `Retry-After` it reports and the key-cap eviction. Time is passed in,
//! so none of these sleep.

use std::time::{Duration, Instant};

use super::*;

#[test]
fn fresh_and_other_users_pass() {
    let limiter = SendLimiter::new();
    let now = Instant::now();
    assert!(limiter.check("alice", now).is_ok(), "no sends yet");
    limiter.record("alice", now);
    assert!(limiter.check("bob", now).is_ok(), "per-user counters");
    assert!(
        limiter.check("alice", now).is_ok(),
        "one send is under the cap"
    );
    assert_eq!(limiter.len(), 1, "only sends are tracked");
}

#[test]
fn the_limit_caps_a_window_and_reports_retry_after() {
    let limiter = SendLimiter::new();
    let now = Instant::now();
    for _ in 0..SEND_LIMIT {
        assert!(limiter.check("alice", now).is_ok(), "under the cap");
        limiter.record("alice", now);
    }
    let err = limiter.check("alice", now).expect_err("the window is full");
    assert!(
        (1..=SEND_WINDOW_SECS).contains(&err),
        "a sane retry-after: {err}"
    );
    // Half a second later the window is still the same one.
    assert!(
        limiter
            .check("alice", now + Duration::from_millis(500))
            .is_err(),
        "still inside the full window"
    );
}

#[test]
fn an_expired_window_restarts_the_count() {
    let limiter = SendLimiter::new();
    let now = Instant::now();
    for _ in 0..SEND_LIMIT {
        limiter.record("alice", now);
    }
    assert!(
        limiter
            .check("alice", now + Duration::from_secs(SEND_WINDOW_SECS))
            .is_ok(),
        "the window has fully elapsed"
    );
    limiter.record("alice", now + Duration::from_secs(SEND_WINDOW_SECS));
    assert!(
        limiter
            .check("alice", now + Duration::from_secs(SEND_WINDOW_SECS))
            .is_ok(),
        "the new window starts at zero"
    );
}

#[test]
fn the_key_cap_evicts_instead_of_growing() {
    let limiter = SendLimiter::new();
    let now = Instant::now();
    for index in 0..MAX_KEYS + 50 {
        limiter.record(&format!("user-{index}"), now);
    }
    assert!(
        limiter.len() <= MAX_KEYS,
        "the map stays at or under the cap: {}",
        limiter.len()
    );
}

#[test]
fn an_attempt_counts_only_what_it_lets_through() {
    let limiter = SendLimiter::new();
    let now = Instant::now();
    for _ in 0..SEND_LIMIT {
        assert!(limiter.attempt("alice", now).is_ok(), "under the cap");
    }
    assert!(
        limiter.attempt("alice", now).is_err(),
        "the attempt past the cap is refused"
    );
    assert!(
        limiter.check("alice", now).is_err(),
        "the window is full after exactly the limit"
    );
    assert!(
        limiter.attempt("bob", now).is_ok(),
        "another user's window is separate"
    );
}

#[test]
fn concurrent_attempts_never_pass_the_cap() {
    let limiter = std::sync::Arc::new(SendLimiter::new());
    let now = Instant::now();
    let threads: Vec<_> = (0..4 * SEND_LIMIT)
        .map(|_| {
            let limiter = std::sync::Arc::clone(&limiter);
            std::thread::spawn(move || limiter.attempt("alice", now).is_ok())
        })
        .collect();
    let passed = threads
        .into_iter()
        .map(|thread| thread.join().expect("a thread finishes"))
        .filter(|passed| *passed)
        .count();
    assert_eq!(
        passed, SEND_LIMIT as usize,
        "exactly the limit passes, however many race"
    );
}
