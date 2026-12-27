//! The account pause: two refused videos within the window pause the
//! account; one video refused again, an expired window or a success do not.

use std::time::{Duration, Instant};

use extractor::{ExtractError, UnavailableKind};
use uuid::Uuid;

use super::{AccountRefusals, PAUSE, WINDOW, is_account_refusal};

#[test]
fn only_the_bare_refusal_counts() {
    assert!(is_account_refusal(&ExtractError::unavailable(
        "Video unavailable".to_owned()
    )));
    assert!(is_account_refusal(&ExtractError::unavailable(
        "This content isn't available".to_owned()
    )));
    // map_error gives a named reason its kind.
    assert!(!is_account_refusal(&ExtractError::Unavailable {
        reason: "Video unavailable".to_owned(),
        kind: UnavailableKind::Private,
    }));
    assert!(!is_account_refusal(&ExtractError::unavailable(
        "upstream answered nothing".to_owned()
    )));
    assert!(!is_account_refusal(&ExtractError::unavailable(
        "Sign in to confirm you're not a bot".to_owned()
    )));
    assert!(!is_account_refusal(&ExtractError::NotFound));
    assert!(!is_account_refusal(&ExtractError::Throttled));
}

#[test]
fn two_refused_videos_pause_the_account() {
    let refusals = AccountRefusals::default();
    let user = Uuid::new_v4();
    let other = Uuid::new_v4();
    let now = Instant::now();
    assert_eq!(refusals.note_refused(user, "aaaaaaaaaaa", now), None);
    assert_eq!(
        refusals.note_refused(user, "aaaaaaaaaaa", now + Duration::from_secs(5)),
        None,
        "the same video again is one video"
    );
    assert!(!refusals.paused(user, now + Duration::from_secs(5)));
    let at = now + Duration::from_secs(10);
    assert_eq!(
        refusals.note_refused(user, "bbbbbbbbbbb", at),
        Some(at + PAUSE)
    );
    assert!(refusals.paused(user, at + Duration::from_secs(1)));
    assert!(!refusals.paused(other, at), "only that account");
    assert!(!refusals.paused(user, at + PAUSE), "the pause ends");
}

#[test]
fn refusals_far_apart_or_after_a_success_do_not_pause() {
    let refusals = AccountRefusals::default();
    let user = Uuid::new_v4();
    let now = Instant::now();
    refusals.note_refused(user, "aaaaaaaaaaa", now);
    assert_eq!(
        refusals.note_refused(user, "bbbbbbbbbbb", now + WINDOW),
        None,
        "outside the window"
    );
    refusals.note_success(user);
    assert_eq!(
        refusals.note_refused(user, "ccccccccccc", now + WINDOW + Duration::from_secs(1)),
        None,
        "a success cleared the record"
    );
}
