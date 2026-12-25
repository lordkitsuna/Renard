use db::YouTubeCookieTest;
use time::OffsetDateTime;

use super::{YouTubeState, youtube_state};

fn stored(result: Option<YouTubeCookieTest>) -> db::YouTubeAccount {
    db::YouTubeAccount {
        user_id: uuid::Uuid::nil(),
        updated_at: OffsetDateTime::UNIX_EPOCH,
        last_test_at: result.map(|_| OffsetDateTime::UNIX_EPOCH),
        last_test_result: result,
    }
}

#[test]
fn the_youtube_state_says_what_the_user_should_do() {
    let expired = Some(YouTubeCookieTest::Expired);
    let working = Some(YouTubeCookieTest::Working);
    let cases = [
        (None, Some(false), YouTubeState::None),
        (Some(stored(None)), Some(false), YouTubeState::Saved),
        (Some(stored(None)), None, YouTubeState::Saved),
        (Some(stored(working)), Some(true), YouTubeState::Kept),
        (Some(stored(expired)), Some(false), YouTubeState::Expired),
        // Saved again after an expiry and taken over: the keeper knows best.
        (Some(stored(expired)), Some(true), YouTubeState::Kept),
    ];
    for (account, kept, expected) in cases {
        assert_eq!(
            youtube_state(account.as_ref(), kept),
            expected,
            "{account:?}, kept {kept:?}"
        );
    }
}
