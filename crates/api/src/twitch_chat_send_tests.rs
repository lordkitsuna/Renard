//! Unit tests for the production adapter's pure pieces: the error mapping
//! and the timestamp conversion. The trait methods themselves are thin glue
//! over `sources` and `db`, covered by the route tests and `net_twitch_*`.

use std::time::{Duration, UNIX_EPOCH};

use time::OffsetDateTime;

use super::*;

#[test]
fn expired_and_relink_errors_become_a_relink() {
    assert!(matches!(
        map_send_error(sources::TwitchOAuthError::TokenExpired),
        SendOutcome::RelinkRequired
    ));
    assert!(matches!(
        map_send_error(sources::TwitchOAuthError::RelinkRequired),
        SendOutcome::RelinkRequired
    ));
    assert!(matches!(
        map_send_error(sources::TwitchOAuthError::Denied),
        SendOutcome::RelinkRequired
    ));
}

#[test]
fn throttle_and_refusal_keep_their_meaning() {
    assert!(matches!(
        map_send_error(sources::TwitchOAuthError::Throttled),
        SendOutcome::RateLimited
    ));
    assert!(matches!(
        map_send_error(sources::TwitchOAuthError::Forbidden {
            reason: "no".to_string()
        }),
        SendOutcome::TwitchRefused
    ));
    assert!(matches!(
        map_send_error(sources::TwitchOAuthError::Dropped {
            categories: vec!["simero".to_string()]
        }),
        SendOutcome::Dropped { .. }
    ));
}

#[test]
fn transport_and_upstream_errors_are_upstream() {
    for error in [
        sources::TwitchOAuthError::Transport,
        sources::TwitchOAuthError::InvalidInput,
        sources::TwitchOAuthError::Upstream { status: 503 },
    ] {
        assert!(
            matches!(map_send_error(error), SendOutcome::Upstream),
            "expected Upstream"
        );
    }
}

#[test]
fn offset_of_converts_a_unix_time() {
    let at = UNIX_EPOCH + Duration::from_secs(1_700_000_000);
    let converted = offset_of(&at);
    assert_eq!(
        converted,
        OffsetDateTime::from_unix_timestamp(1_700_000_000).unwrap_or(OffsetDateTime::UNIX_EPOCH)
    );
}

#[test]
fn offset_of_floors_a_pre_epoch_clock_at_the_epoch() {
    let at = UNIX_EPOCH - Duration::from_secs(10);
    let converted = offset_of(&at);
    assert!(converted <= OffsetDateTime::now_utc());
    assert!(converted >= OffsetDateTime::UNIX_EPOCH);
}
