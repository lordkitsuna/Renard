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
