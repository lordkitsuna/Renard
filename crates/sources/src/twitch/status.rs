//! Building a [`LiveStatus`] from GQL user data and parsing Twitch's
//! fixed-format UTC timestamps.

use model::source::{ChannelRef, LiveStatus};

use crate::twitch::gql::GqlUser;

/// Builds the [`LiveStatus`] for one channel from its GQL user (and stream).
pub(super) fn status_of(channel: &ChannelRef, user: Option<GqlUser>) -> LiveStatus {
    let present = |value: Option<String>| value.filter(|text| !text.trim().is_empty());
    let (name, avatar_url, stream) = match user {
        Some(user) => (
            present(user.display_name),
            present(user.profile_image_url),
            user.stream,
        ),
        None => (None, None, None),
    };
    let Some(stream) = stream else {
        return LiveStatus {
            channel_id: channel.id.clone(),
            name,
            avatar_url,
            ..Default::default()
        };
    };
    let live = stream.stream_type.as_deref() == Some("live");
    let game = live
        .then(|| {
            stream
                .game
                .as_ref()
                .and_then(|game| game.display_name.clone())
        })
        .flatten();
    let vod_id = live
        .then(|| stream.archive_video.as_ref().map(|video| video.id.clone()))
        .flatten()
        .filter(|id| !id.is_empty() && id.bytes().all(|byte| byte.is_ascii_digit()));
    LiveStatus {
        channel_id: channel.id.clone(),
        name,
        avatar_url,
        game: present(game),
        vod_id,
        live,
        title: live.then(|| stream.title.clone()).flatten(),
        viewers: live.then_some(stream.viewers_count).flatten(),
        started_ms: live
            .then(|| stream.created_at.as_deref().and_then(parse_utc_z))
            .flatten(),
    }
}

/// Parses a fixed UTC timestamp like `2026-11-20T06:38:51Z` into
/// milliseconds since epoch.
pub(super) fn parse_utc_z(value: &str) -> Option<i64> {
    let b = value.as_bytes();
    if b.len() != 20
        || b[4] != b'-'
        || b[7] != b'-'
        || b[10] != b'T'
        || b[13] != b':'
        || b[16] != b':'
        || b[19] != b'Z'
    {
        return None;
    }
    let num = |start: usize, len: usize| -> Option<i64> {
        let mut n = 0_i64;
        for c in &b[start..start + len] {
            let d = c.wrapping_sub(b'0') as i64;
            if !(0..=9).contains(&d) {
                return None;
            }
            n = n * 10 + d;
        }
        Some(n)
    };
    let year = num(0, 4)?;
    let month = num(5, 2)?;
    let day = num(8, 2)?;
    let hour = num(11, 2)?;
    let minute = num(14, 2)?;
    let second = num(17, 2)?;
    if !(1..=12).contains(&month)
        || !(1..=31).contains(&day)
        || hour > 23
        || minute > 59
        || second > 59
    {
        return None;
    }
    let days = days_from_civil(year, month, day);
    Some((days * 86_400 + hour * 3_600 + minute * 60 + second) * 1_000)
}

/// Days between the civil date and 1970-01-01 (the standard
/// `days_from_civil` algorithm).
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let year_of_era = year - era * 400;
    let day_of_year = (153 * (if month > 2 { month - 3 } else { month + 9 }) + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}
