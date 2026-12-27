//! The outcome names of a failed signed-in fetch (log-signed-in-1).

use extractor::{ExtractError, UnavailableKind};

use crate::viewer_streams::SignedInAttempt;

fn unavailable(reason: &str) -> ExtractError {
    ExtractError::Unavailable {
        reason: reason.to_owned(),
        kind: UnavailableKind::Other,
    }
}

#[test]
fn each_signed_in_failure_has_its_outcome() {
    assert_eq!(
        SignedInAttempt::of(&ExtractError::CredentialsRejected),
        SignedInAttempt::Rejected
    );
    assert_eq!(
        SignedInAttempt::of(&ExtractError::Throttled),
        SignedInAttempt::Throttled
    );
    assert_eq!(
        SignedInAttempt::of(&unavailable("Sign in to confirm you're not a bot")),
        SignedInAttempt::BotCheck
    );
    assert_eq!(
        SignedInAttempt::of(&unavailable("This video is private")),
        SignedInAttempt::Failed
    );
    assert_eq!(
        SignedInAttempt::of(&ExtractError::NotFound),
        SignedInAttempt::Failed
    );
}

#[test]
fn the_outcome_names_are_stable() {
    let names: Vec<&str> = [
        SignedInAttempt::Rejected,
        SignedInAttempt::BotCheck,
        SignedInAttempt::Throttled,
        SignedInAttempt::Failed,
    ]
    .into_iter()
    .map(SignedInAttempt::as_str)
    .collect();
    assert_eq!(names, vec!["rejected", "bot_check", "throttled", "failed"]);
}

/// fix-kept-once: after the kept session asked as the viewer, no second
/// signed-in request; a lasting refusal of theirs is the answer, anything
/// else leaves the guest's error.
#[test]
fn a_kept_refusal_is_answered_without_a_second_request() {
    use super::{kept_answer, signed_in_refusal_stands};
    let wall = ExtractError::unavailable("Sign in to confirm you're not a bot".to_owned());
    let gone = ExtractError::unavailable("Video unavailable".to_owned());
    assert!(signed_in_refusal_stands(&gone));
    assert!(signed_in_refusal_stands(&ExtractError::NotFound));
    assert!(!signed_in_refusal_stands(&wall));
    assert!(!signed_in_refusal_stands(&ExtractError::Throttled));
    assert!(!signed_in_refusal_stands(
        &ExtractError::CredentialsRejected
    ));
    assert!(kept_answer(None, &wall).is_none(), "no kept fetch: retry");
    let answer = kept_answer(Some(gone), &wall).expect("no retry");
    assert_eq!(answer.to_string(), "video unavailable: Video unavailable");
    let answer = kept_answer(Some(ExtractError::Throttled), &wall).expect("no retry");
    assert!(answer.is_bot_check(), "the guest's wall: {answer}");
}
