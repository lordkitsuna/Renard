use super::ExtractError;

fn unavailable(reason: &str) -> ExtractError {
    ExtractError::Unavailable {
        reason: reason.to_owned(),
    }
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
