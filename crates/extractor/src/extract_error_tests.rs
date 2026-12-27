use super::{ExtractError, map_resolve_error};

fn unavailable(reason: &str) -> ExtractError {
    ExtractError::unavailable(reason.to_owned())
}

#[test]
fn guest_refusals_are_login_walls() {
    for reason in [
        "Sign in to confirm you're not a bot",
        "Sign in to confirm your age",
        "This video may be inappropriate for some users.",
        "LOGIN_REQUIRED",
    ] {
        assert!(unavailable(reason).is_login_wall(), "{reason}");
    }
}

#[test]
fn other_refusals_are_not() {
    for reason in [
        "The page needs to be reloaded.",
        "This video is private",
        "Video unavailable in both regions",
    ] {
        assert!(!unavailable(reason).is_login_wall(), "{reason}");
    }
    assert!(!ExtractError::NotFound.is_login_wall());
    assert!(!ExtractError::CredentialsRejected.is_login_wall());
}

#[test]
fn age_refusals_are_recognised() {
    for reason in [
        "Sign in to confirm your age",
        "This video may be inappropriate for some users.",
        "This video is age-restricted",
    ] {
        assert!(unavailable(reason).is_age_restricted(), "{reason}");
    }
    for reason in [
        "Sign in to confirm you're not a bot",
        "This video is private",
        "The page needs to be reloaded.",
    ] {
        assert!(!unavailable(reason).is_age_restricted(), "{reason}");
    }
    assert!(!ExtractError::NotFound.is_age_restricted());
}

/// fix-guest-cutoff: the rate layer's cutoff is a guest refusal too, so a
/// viewer's signed-in retry still runs while guests wait it out.
#[test]
fn the_cutoff_and_guest_walls_are_guest_refusals() {
    assert!(ExtractError::Throttled.is_guest_refusal());
    assert!(unavailable("Sign in to confirm you're not a bot").is_guest_refusal());
    assert!(unavailable("Sign in to confirm your age").is_guest_refusal());
    assert!(!unavailable("This video is private").is_guest_refusal());
    assert!(!ExtractError::NotFound.is_guest_refusal());
    assert!(!ExtractError::CredentialsRejected.is_guest_refusal());
}

/// fix-resolve-errors: only "nothing there" is not-found; a throttle or a
/// network failure keeps its meaning, so the rate layer sees it.
#[test]
fn resolve_errors_keep_throttling_apart_from_not_found() {
    use rustypipe::error::{Error, ExtractionError, UnavailabilityReason};
    let not_found = [
        Error::Other("invalid url: empty path".into()),
        Error::HttpStatus(404, "x".into()),
        Error::Extraction(ExtractionError::NotFound {
            id: "x".into(),
            msg: "x".into(),
        }),
        Error::Extraction(ExtractionError::WrongResult("x".into())),
    ];
    for error in not_found {
        assert!(matches!(map_resolve_error(error), ExtractError::NotFound));
    }
    assert!(matches!(
        map_resolve_error(Error::HttpStatus(429, "x".into())),
        ExtractError::Upstream(_)
    ));
    let refused = map_resolve_error(Error::Extraction(ExtractionError::Unavailable {
        reason: UnavailabilityReason::IpBan,
        msg: "Sign in to confirm you're not a bot".into(),
    }));
    assert!(refused.is_bot_check(), "{refused:?}");
}
