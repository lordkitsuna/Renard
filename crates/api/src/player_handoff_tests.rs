use super::*;

const VIDEO: &str = "dQw4w9WgXcQ";

fn answer(title: &str) -> Streams {
    Streams {
        title: Some(title.to_owned()),
        ..Streams::default()
    }
}

fn user(n: usize) -> Uuid {
    Uuid::from_u128(u128::try_from(n).expect("a small number") + 1)
}

#[test]
fn the_same_viewer_takes_the_answer_once() {
    let handoff = PlayerHandoff::default();
    let now = Instant::now();
    handoff.offer(user(1), VIDEO, answer("theirs"), now);
    let taken = handoff.take(user(1), VIDEO, now + Duration::from_secs(2));
    assert_eq!(
        taken.and_then(|streams| streams.title).as_deref(),
        Some("theirs"),
        "the viewer gets their own answer"
    );
    assert!(
        handoff
            .take(user(1), VIDEO, now + Duration::from_secs(3))
            .is_none(),
        "a taken answer is gone"
    );
}

#[test]
fn another_viewer_never_gets_the_answer() {
    let handoff = PlayerHandoff::default();
    let now = Instant::now();
    handoff.offer(user(1), VIDEO, answer("theirs"), now);
    assert!(
        handoff.take(user(2), VIDEO, now).is_none(),
        "another viewer misses"
    );
    assert!(
        handoff.take(user(1), VIDEO, now).is_some(),
        "the other viewer's miss left the owner's answer in place"
    );
}

#[test]
fn another_video_misses() {
    let handoff = PlayerHandoff::default();
    let now = Instant::now();
    handoff.offer(user(1), VIDEO, answer("theirs"), now);
    assert!(
        handoff.take(user(1), "jNQXAC9IVRw", now).is_none(),
        "only the video the page fetched"
    );
}

#[test]
fn an_answer_expires_after_the_ttl() {
    let handoff = PlayerHandoff::default();
    let now = Instant::now();
    handoff.offer(user(1), VIDEO, answer("theirs"), now);
    assert!(
        handoff.take(user(1), VIDEO, now + HANDOFF_TTL).is_none(),
        "an answer {HANDOFF_TTL:?} old is not used"
    );
    handoff.offer(user(1), VIDEO, answer("theirs"), now);
    assert!(
        handoff
            .take(user(1), VIDEO, now + HANDOFF_TTL - Duration::from_secs(1))
            .is_some(),
        "just under the TTL it is"
    );
}

#[test]
fn a_newer_answer_replaces_the_older_one() {
    let handoff = PlayerHandoff::default();
    let now = Instant::now();
    handoff.offer(user(1), VIDEO, answer("old"), now);
    handoff.offer(user(1), VIDEO, answer("new"), now + Duration::from_secs(1));
    let taken = handoff.take(user(1), VIDEO, now + Duration::from_secs(2));
    assert_eq!(
        taken.and_then(|streams| streams.title).as_deref(),
        Some("new"),
        "the latest page's answer"
    );
}

#[test]
fn the_map_stays_bounded_and_drops_the_oldest() {
    let handoff = PlayerHandoff::default();
    let now = Instant::now();
    for n in 0..=MAX_ENTRIES {
        let at = now + Duration::from_millis(u64::try_from(n).expect("a small count"));
        handoff.offer(user(n), VIDEO, answer("any"), at);
    }
    assert_eq!(handoff.len(), MAX_ENTRIES, "never more than the cap");
    assert!(
        handoff.take(user(0), VIDEO, now).is_none(),
        "the oldest answer went first"
    );
    assert!(
        handoff.take(user(MAX_ENTRIES), VIDEO, now).is_some(),
        "the newest stays"
    );
}

#[test]
fn expired_answers_are_swept_on_offer() {
    let handoff = PlayerHandoff::default();
    let now = Instant::now();
    handoff.offer(user(1), VIDEO, answer("stale"), now);
    handoff.offer(user(2), VIDEO, answer("fresh"), now + HANDOFF_TTL);
    assert_eq!(handoff.len(), 1, "the stale answer was dropped");
}

#[test]
fn forget_drops_only_that_viewers_answers() {
    let handoff = PlayerHandoff::default();
    let now = Instant::now();
    handoff.offer(user(1), VIDEO, answer("theirs"), now);
    handoff.offer(user(2), VIDEO, answer("other"), now);
    handoff.forget(user(1));
    assert!(handoff.take(user(1), VIDEO, now).is_none(), "forgotten");
    assert!(handoff.take(user(2), VIDEO, now).is_some(), "kept");
}
