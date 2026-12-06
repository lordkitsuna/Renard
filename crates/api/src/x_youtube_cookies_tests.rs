use super::*;

fn with_audio() -> Streams {
    Streams {
        audio_streams: vec![model::streams::PipedStream::default()],
        ..Streams::default()
    }
}

#[test]
fn streams_mean_the_cookies_work() {
    assert_eq!(
        classify_test(Ok(with_audio())).ok(),
        Some(db::YouTubeCookieTest::Working)
    );
}

#[test]
fn an_empty_answer_or_a_wall_is_a_bot_check() {
    assert_eq!(
        classify_test(Ok(Streams::default())).ok(),
        Some(db::YouTubeCookieTest::BotCheck)
    );
    for reason in [
        "Sign in to confirm you're not a bot",
        "Sign in to confirm your age",
    ] {
        assert_eq!(
            classify_test(Err(ExtractError::Unavailable {
                reason: reason.to_owned()
            }))
            .ok(),
            Some(db::YouTubeCookieTest::BotCheck),
            "{reason}"
        );
    }
}

#[test]
fn a_rejected_login_means_expired() {
    assert_eq!(
        classify_test(Err(ExtractError::CredentialsRejected)).ok(),
        Some(db::YouTubeCookieTest::Expired)
    );
}

#[test]
fn failures_unrelated_to_the_cookies_are_not_verdicts() {
    for error in [
        ExtractError::Throttled,
        ExtractError::NotFound,
        ExtractError::Unavailable {
            reason: "This video is private".to_owned(),
        },
        ExtractError::CredentialsUnsupported,
        ExtractError::BadNextPage,
    ] {
        assert!(classify_test(Err(error.clone())).is_err(), "{error:?}");
    }
}

#[test]
fn one_test_per_user_per_interval() {
    let cookies = YouTubeCookies::new(None);
    let alice = Uuid::new_v4();
    let bob = Uuid::new_v4();
    let start = Instant::now();
    assert_eq!(cookies.claim_test(alice, start), Ok(()));
    assert_eq!(cookies.claim_test(bob, start), Ok(()), "per user");
    let wait = cookies
        .claim_test(alice, start + Duration::from_secs(20))
        .expect_err("too soon");
    assert_eq!(wait, 40, "the remaining wait in seconds");
    assert_eq!(
        cookies.claim_test(alice, start + TEST_INTERVAL),
        Ok(()),
        "allowed again after the interval"
    );
}

#[test]
fn the_status_json_never_has_a_cookie_field() {
    let json = serde_json::to_value(CookieStatus::from_account(None)).expect("serializes");
    assert_eq!(
        json,
        serde_json::json!({
            "stored": false,
            "updatedAt": null,
            "lastTestAt": null,
            "lastTestResult": null
        })
    );
}
