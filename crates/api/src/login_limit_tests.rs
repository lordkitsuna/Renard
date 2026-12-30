//! Unit tests of the in-memory login limiter; time is advanced with
//! `Instant` arithmetic, so no test sleeps.

use std::net::IpAddr;
use std::time::{Duration, Instant};

use super::*;

#[test]
fn limiter_allows_below_limit() {
    let limiter = LoginLimiter::new();
    let now = Instant::now();
    for _ in 0..NAME_LIMIT - 1 {
        limiter.record_failure("name:alice", now);
    }
    assert!(
        limiter.check("name:alice", NAME_LIMIT, now).is_ok(),
        "below the limit is allowed"
    );
}

#[test]
fn limiter_blocks_at_limit_with_retry_after() {
    let limiter = LoginLimiter::new();
    let now = Instant::now();
    for _ in 0..NAME_LIMIT {
        limiter.record_failure("name:alice", now);
    }
    match limiter.check("name:alice", NAME_LIMIT, now) {
        Err(retry_after) => {
            assert!(retry_after >= 1, "retry-after is at least one second");
            assert!(
                retry_after <= WINDOW_SECS,
                "retry-after stays inside the window"
            );
        }
        Ok(()) => panic!("at the limit the name is blocked"),
    }
}

#[test]
fn retry_after_rounds_a_part_second_up() {
    let limiter = LoginLimiter::new();
    let start = Instant::now();
    for _ in 0..NAME_LIMIT {
        limiter.record_failure("name:alice", start);
    }
    let later = start + Duration::from_millis(500);
    match limiter.check("name:alice", NAME_LIMIT, later) {
        Err(retry_after) => assert_eq!(
            retry_after, WINDOW_SECS,
            "899.5 seconds left is a wait of {WINDOW_SECS}, not {retry_after}"
        ),
        Ok(()) => panic!("inside the window the name is blocked"),
    }
}

#[test]
fn limiter_window_expiry_resets_counter() {
    let limiter = LoginLimiter::new();
    let start = Instant::now();
    for _ in 0..NAME_LIMIT {
        limiter.record_failure("name:alice", start);
    }
    assert!(
        limiter.check("name:alice", NAME_LIMIT, start).is_err(),
        "the full window blocks"
    );
    let later = start + Duration::from_secs(WINDOW_SECS + 1);
    assert!(
        limiter.check("name:alice", NAME_LIMIT, later).is_ok(),
        "after the window the counter counts as zero"
    );
    limiter.record_failure("name:alice", later);
    assert!(
        limiter.check("name:alice", NAME_LIMIT, later).is_ok(),
        "the new window starts with one failure"
    );
}

#[test]
fn limiter_clear_removes_key() {
    let limiter = LoginLimiter::new();
    let now = Instant::now();
    for _ in 0..NAME_LIMIT {
        limiter.record_failure("name:alice", now);
    }
    assert!(limiter.check("name:alice", NAME_LIMIT, now).is_err());
    limiter.clear("name:alice");
    assert!(
        limiter.check("name:alice", NAME_LIMIT, now).is_ok(),
        "a cleared key may act again"
    );
    assert_eq!(limiter.len(), 0);
}

#[test]
fn limiter_keys_are_independent() {
    let limiter = LoginLimiter::new();
    let now = Instant::now();
    for _ in 0..NAME_LIMIT {
        limiter.record_failure("name:alice", now);
    }
    limiter.record_failure("name:bob", now);
    assert!(limiter.check("name:alice", NAME_LIMIT, now).is_err());
    assert!(
        limiter.check("name:bob", NAME_LIMIT, now).is_ok(),
        "another key has its own counter"
    );
    limiter.clear("name:alice");
    assert!(
        limiter.check("name:bob", NAME_LIMIT, now).is_ok(),
        "clearing one key leaves the other untouched"
    );
}

#[test]
fn limiter_never_exceeds_max_keys() {
    let limiter = LoginLimiter::new();
    let now = Instant::now();
    for i in 0..(MAX_KEYS + 50) {
        limiter.record_failure(&format!("name:user{i}"), now);
    }
    assert!(limiter.len() <= MAX_KEYS, "the map stays bounded");
    assert_eq!(limiter.len(), MAX_KEYS);
    assert!(
        limiter.check(&name_key("user49"), NAME_LIMIT, now).is_ok(),
        "a recently recorded key survives"
    );
}

#[test]
fn limiter_evicts_oldest_when_full() {
    let limiter = LoginLimiter::new();
    let mut now = Instant::now();
    for i in 0..MAX_KEYS {
        now += Duration::from_millis(1);
        limiter.record_failure(&format!("name:user{i}"), now);
    }
    assert_eq!(limiter.len(), MAX_KEYS);
    // All windows are still open, so a new key evicts the oldest one.
    now += Duration::from_millis(1);
    limiter.record_failure("name:new", now);
    assert_eq!(limiter.len(), MAX_KEYS);
    assert!(
        limiter.check("name:user0", 1, now).is_ok(),
        "the oldest entry was evicted"
    );
    assert!(
        limiter.check("name:user1", 1, now).is_err(),
        "a newer entry survived"
    );
}

#[test]
fn name_key_trims_lowercases_and_caps_length() {
    assert_eq!(name_key("  ALICE "), "name:alice");
    assert_eq!(name_key("alice"), "name:alice");
    let long = "x".repeat(250);
    let key = name_key(&long);
    assert_eq!(key.len(), "name:".len() + 200, "the name part is capped");
    assert!(key.starts_with("name:"));
    assert_eq!(
        addr_key(Some("8.8.8.8".parse::<IpAddr>().unwrap())),
        "addr:8.8.8.8"
    );
    // A request without any resolvable client address shares one bucket.
    assert_eq!(addr_key(None), "unknown");
}

#[test]
fn limiter_elapsed_saturates_when_clock_goes_backwards() {
    let start = Instant::now();
    assert_eq!(
        elapsed_since(start, start + Duration::from_secs(5)),
        Duration::from_secs(5)
    );
    assert_eq!(
        elapsed_since(start, start - Duration::from_secs(2)),
        Duration::ZERO,
        "a clock that moved backwards counts as the window just started"
    );
    // The limiter itself must not panic and must keep the failures in
    // play when the clock jumps backwards.
    let limiter = LoginLimiter::new();
    for _ in 0..NAME_LIMIT {
        limiter.record_failure("name:alice", start);
    }
    match limiter.check("name:alice", NAME_LIMIT, start - Duration::from_secs(2)) {
        Err(retry_after) => assert!(retry_after >= 1, "the window just started"),
        Ok(()) => panic!("failures inside the window must still block"),
    }
}

/// fix-login-limit: `attempt` counts as it lets an attempt through, so
/// the limit holds for attempts that have not finished yet.
#[test]
fn attempt_counts_before_the_outcome_is_known() {
    let limiter = LoginLimiter::new();
    let now = Instant::now();
    for number in 1..=NAME_LIMIT {
        assert!(
            limiter.attempt("name:alice", NAME_LIMIT, now).is_ok(),
            "attempt {number} is let through"
        );
    }
    assert!(
        limiter.attempt("name:alice", NAME_LIMIT, now).is_err(),
        "the next one is blocked although none has finished"
    );
    assert!(
        limiter.check("name:alice", NAME_LIMIT, now).is_err(),
        "check sees the same count"
    );
}

#[test]
fn a_blocked_attempt_is_not_counted() {
    let limiter = LoginLimiter::new();
    let now = Instant::now();
    for _ in 0..NAME_LIMIT {
        limiter
            .attempt("name:alice", NAME_LIMIT, now)
            .expect("allowed");
    }
    for _ in 0..5 {
        assert!(limiter.attempt("name:alice", NAME_LIMIT, now).is_err());
    }
    limiter.forgive("name:alice", now);
    assert!(
        limiter.attempt("name:alice", NAME_LIMIT, now).is_ok(),
        "one forgiven attempt frees exactly one place"
    );
    assert!(limiter.attempt("name:alice", NAME_LIMIT, now).is_err());
}

#[test]
fn forgive_gives_back_one_attempt_of_its_own_window_only() {
    let limiter = LoginLimiter::new();
    let start = Instant::now();
    limiter
        .attempt("addr:x", ADDR_LIMIT, start)
        .expect("allowed");
    let later = start + Duration::from_secs(WINDOW_SECS + 1);
    limiter
        .attempt("addr:x", 1, later)
        .expect("a new window starts");
    // The first attempt belonged to the old window: nothing to give back
    // from the new one.
    limiter.forgive("addr:x", start);
    assert!(
        limiter.check("addr:x", 1, later).is_err(),
        "the new window keeps its attempt"
    );
    limiter.forgive("addr:x", later);
    assert!(limiter.check("addr:x", 1, later).is_ok());
    // Forgiving never goes below zero.
    limiter.forgive("addr:x", later);
    limiter.forgive("name:nobody", later);
    assert!(limiter.check("addr:x", 1, later).is_ok());
}

/// sec-accounts: an IPv6 client counts as its /64, so rotating through the
/// addresses of one network does not mint fresh buckets; IPv4 addresses
/// (also IPv4-mapped ones) stay single addresses.
#[test]
fn addr_key_groups_ipv6_by_slash_64() {
    let parse = |text: &str| text.parse::<IpAddr>().expect("an address");
    assert_eq!(
        addr_key(Some(parse("2001:db8:1234:5678::1"))),
        addr_key(Some(parse("2001:db8:1234:5678:dead:beef::2"))),
        "one /64 shares one bucket"
    );
    assert_ne!(
        addr_key(Some(parse("2001:db8:1234:5678::1"))),
        addr_key(Some(parse("2001:db8:1234:5679::1"))),
        "another /64 is another bucket"
    );
    assert_eq!(
        addr_key(Some(parse("2001:db8:1234:5678::1"))),
        "addr:2001:db8:1234:5678::/64",
        "the bucket names the network"
    );
    assert_eq!(
        addr_key(Some(parse("::ffff:8.8.8.8"))),
        "addr:8.8.8.8",
        "an IPv4-mapped address counts as its IPv4 address"
    );
    assert_ne!(
        addr_key(Some(parse("8.8.8.8"))),
        addr_key(Some(parse("8.8.8.9"))),
        "IPv4 addresses are not grouped"
    );
}

/// sec-accounts: a flood of one-off keys evicts those, not the entry of a
/// name that is blocked, so it cannot reset the name's counter.
#[test]
fn limiter_eviction_keeps_blocked_names() {
    let limiter = LoginLimiter::new();
    let mut now = Instant::now();
    for _ in 0..NAME_LIMIT {
        limiter.record_failure("name:victim", now);
    }
    for i in 0..(MAX_KEYS + 50) {
        now += Duration::from_millis(1);
        limiter.record_failure(&format!("name:junk{i}"), now);
    }
    assert!(limiter.len() <= MAX_KEYS, "the map stays bounded");
    assert!(
        limiter.check("name:victim", NAME_LIMIT, now).is_err(),
        "the blocked name survives the flood"
    );
}
