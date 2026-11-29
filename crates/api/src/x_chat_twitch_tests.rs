//! Unit tests for the local logic of the Twitch chat-send routes: text and
//! login validation, and the pending-link store (ownership, one-per-user,
//! poll pacing, expiry).

use super::*;

fn user() -> uuid::Uuid {
    uuid::Uuid::from_u128(1)
}

fn other() -> uuid::Uuid {
    uuid::Uuid::from_u128(2)
}

// -- chat text ---------------------------------------------------------------

#[test]
fn plain_text_passes_and_is_trimmed() {
    assert_eq!(validate_chat_text("  gg  ", false).unwrap(), "gg");
}

#[test]
fn empty_or_whitespace_text_is_rejected() {
    assert!(validate_chat_text("", false).is_err());
    assert!(validate_chat_text("   \n ", false).is_err());
}

#[test]
fn limit_is_exactly_max_chars() {
    let exactly = "a".repeat(MAX_MESSAGE_CHARS);
    assert!(validate_chat_text(&exactly, false).is_ok());
    let over = "a".repeat(MAX_MESSAGE_CHARS + 1);
    assert!(validate_chat_text(&over, false).is_err());
}

#[test]
fn limit_counts_chars_not_bytes() {
    let emotes = "😀".repeat(MAX_MESSAGE_CHARS);
    assert!(validate_chat_text(&emotes, false).is_ok());
    let over = "😀".repeat(MAX_MESSAGE_CHARS + 1);
    assert!(validate_chat_text(&over, false).is_err());
}

#[test]
fn control_characters_are_rejected_newlines_stay() {
    assert!(validate_chat_text("ok\nnext\tline", false).is_ok());
    assert!(validate_chat_text("bell\u{7}", false).is_err());
    assert!(validate_chat_text("nul\u{0}", false).is_err());
    assert!(validate_chat_text("esc\u{1b}[31mred", false).is_err());
}

// -- channel logins -----------------------------------------------------------

#[test]
fn logins_accept_twitch_spelling_only() {
    assert!(valid_login("some_channel1"));
    assert!(valid_login("a"));
    assert!(!valid_login(""));
    assert!(!valid_login("BadLogin"));
    assert!(!valid_login("@bad"));
    assert!(!valid_login("bad login"));
    assert!(!valid_login(&"c".repeat(26)));
}

// -- pending link store -------------------------------------------------------

fn insert(store: &TwitchLinkStore, id: &str, who: uuid::Uuid, now: Instant) -> bool {
    store.insert(
        id.to_string(),
        who,
        format!("device-{id}"),
        Duration::from_secs(5),
        Duration::from_secs(600),
        now,
    )
}

#[test]
fn fresh_link_is_due_with_its_device_code() {
    let store = TwitchLinkStore::new();
    let now = Instant::now();
    assert!(insert(&store, "l1", user(), now));
    assert!(matches!(
        store.step("l1", user(), now),
        PollStep::TooEarly { .. }
    ));
    assert_eq!(
        store.step("l1", user(), now + Duration::from_secs(5)),
        PollStep::Due {
            user_id: user(),
            device_code: "device-l1".to_string(),
            interval: Duration::from_secs(5),
        }
    );
}

#[test]
fn unknown_link_and_wrong_owner_are_gone() {
    let store = TwitchLinkStore::new();
    let now = Instant::now();
    assert!(insert(&store, "l1", user(), now));
    assert_eq!(store.step("nope", user(), now), PollStep::Gone);
    // Someone else's link id must not even report that it exists.
    assert_eq!(store.step("l1", other(), now), PollStep::Gone);
}

#[test]
fn second_start_replaces_the_same_users_link() {
    let store = TwitchLinkStore::new();
    let now = Instant::now();
    assert!(insert(&store, "l1", user(), now));
    assert!(insert(&store, "l2", user(), now));
    assert_eq!(store.len(), 1);
    assert_eq!(store.step("l1", user(), now), PollStep::Gone);
    assert!(matches!(
        store.step("l2", user(), now + Duration::from_secs(5)),
        PollStep::Due { .. }
    ));
    // A different user's link is untouched.
    assert!(insert(&store, "o1", other(), now));
    assert_eq!(store.len(), 2);
}

#[test]
fn polls_before_the_interval_are_held_back() {
    let store = TwitchLinkStore::new();
    let now = Instant::now();
    assert!(insert(&store, "l1", user(), now));
    assert!(matches!(
        store.step("l1", user(), now + Duration::from_secs(5)),
        PollStep::Due { .. }
    ));
    // `step` moved the deadline one interval forward.
    match store.step("l1", user(), now + Duration::from_secs(6)) {
        PollStep::TooEarly {
            retry_after_ms,
            interval,
        } => {
            assert!(retry_after_ms > 0 && retry_after_ms <= 4000);
            assert_eq!(interval, Duration::from_secs(5));
        }
        other => panic!("expected TooEarly, got {other:?}"),
    }
    // After the interval, due again.
    assert!(matches!(
        store.step("l1", user(), now + Duration::from_secs(11)),
        PollStep::Due { .. }
    ));
}

#[test]
fn slow_down_widens_the_next_gap() {
    let store = TwitchLinkStore::new();
    let now = Instant::now();
    assert!(insert(&store, "l1", user(), now));
    store.after_poll(
        "l1",
        AfterPoll::Continue {
            interval: Duration::from_secs(10),
        },
        now,
    );
    match store.step("l1", user(), now + Duration::from_secs(6)) {
        PollStep::TooEarly { interval, .. } => assert_eq!(interval, Duration::from_secs(10)),
        other => panic!("expected TooEarly at 10s, got {other:?}"),
    }
    assert!(matches!(
        store.step("l1", user(), now + Duration::from_secs(16)),
        PollStep::Due { .. }
    ));
}

#[test]
fn terminal_outcomes_drop_the_link() {
    let store = TwitchLinkStore::new();
    let now = Instant::now();
    assert!(insert(&store, "l1", user(), now));
    store.after_poll("l1", AfterPoll::Drop, now);
    assert_eq!(store.step("l1", user(), now), PollStep::Gone);
    assert!(store.is_empty());
}

#[test]
fn expired_links_sweep_themselves() {
    let store = TwitchLinkStore::new();
    let now = Instant::now();
    store.insert(
        "l1".to_string(),
        user(),
        "d".to_string(),
        Duration::from_secs(1),
        Duration::from_secs(10),
        now,
    );
    assert_eq!(
        store.step("l1", user(), now + Duration::from_secs(11)),
        PollStep::Gone
    );
    assert!(store.is_empty());
}

#[test]
fn full_store_refuses_new_links() {
    let store = TwitchLinkStore::new();
    let now = Instant::now();
    for n in 0..MAX_PENDING_TOTAL {
        let id = format!("link{n}");
        let owner = uuid::Uuid::from_u128(n as u128 + 1);
        assert!(
            store.insert(
                id,
                owner,
                "d".to_string(),
                Duration::from_secs(1),
                Duration::from_secs(600),
                now
            ),
            "link {n} should fit"
        );
    }
    assert!(
        !store.insert(
            "one-too-many".to_string(),
            uuid::Uuid::from_u128(MAX_PENDING_TOTAL as u128 + 1),
            "d".to_string(),
            Duration::from_secs(1),
            Duration::from_secs(600),
            now,
        ),
        "the cap must refuse"
    );
}
