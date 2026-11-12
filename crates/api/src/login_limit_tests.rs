//! Unit tests of the in-memory login limiter; time is advanced with
//! `Instant` arithmetic, so no test sleeps.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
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
        addr_key("8.8.8.8".parse::<IpAddr>().unwrap()),
        "addr:8.8.8.8"
    );
}

#[test]
fn is_public_addr_classifies_ranges() {
    let parse = |text: &str| text.parse::<IpAddr>().unwrap();
    for text in [
        "127.0.0.1",
        "10.1.2.3",
        "172.16.0.1",
        "172.31.255.255",
        "192.168.0.1",
        "169.254.1.1",
        "::1",
        "fc00::",
        "fe80::1",
        "0.0.0.0",
        "::",
        "100.64.0.1",
        "100.127.255.255",
        "::ffff:192.168.0.1",
        "::ffff:10.0.0.1",
    ] {
        assert!(!is_public_addr(parse(text)), "{text} is not public");
    }
    for text in [
        "8.8.8.8",
        "172.32.0.1",
        "172.15.255.255",
        "192.167.0.1",
        "192.169.0.1",
        "2001:4860::8888",
        "2606:4700:4700::1111",
        "100.63.0.1",
        "100.128.0.1",
        "::ffff:8.8.8.8",
    ] {
        assert!(is_public_addr(parse(text)), "{text} is public");
    }
    // The private ranges are exactly as named.
    assert!(!is_public_addr(Ipv4Addr::new(10, 0, 0, 1).into()));
    assert!(!is_public_addr(Ipv4Addr::new(172, 16, 0, 1).into()));
    assert!(!is_public_addr(Ipv4Addr::new(172, 31, 255, 255).into()));
    assert!(is_public_addr(Ipv4Addr::new(172, 32, 0, 1).into()));
    assert!(!is_public_addr(Ipv4Addr::new(192, 168, 0, 1).into()));
    assert!(!is_public_addr(
        Ipv6Addr::new(0xfc00, 0, 0, 0, 0, 0, 0, 1).into()
    ));
    assert!(!is_public_addr(
        Ipv6Addr::new(0xfdff, 0, 0, 0, 0, 0, 0, 1).into()
    ));
    assert!(!is_public_addr(
        Ipv6Addr::new(0xfe80, 0, 0, 0, 0, 0, 0, 1).into()
    ));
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
