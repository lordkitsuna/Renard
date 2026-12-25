//! Unit tests of the feed filter parsing and filtering.

use std::collections::{HashMap, HashSet};

use model::StreamItem;
use model::video_id::VideoId;

use crate::feed_filter::{
    FeedFilters, SinceRequest, apply_filters, feed_query, feed_url_last_visit, filter_toolbar,
    format_utc_minutes, hide_watched, hide_watched_requested, item_video_id, load_more,
    parse_since, since_newer, since_requested,
};

fn item(id: &str, uploaded: i64) -> StreamItem {
    StreamItem {
        title: Some(format!("title-{id}")),
        duration: 300,
        uploaded,
        url: Some(format!("/watch?v={id}")),
        ..Default::default()
    }
}

#[test]
fn parse_since_accepts_digits_in_range() {
    assert_eq!(parse_since("100"), Some(100));
    assert_eq!(parse_since("0"), Some(0));
    assert_eq!(parse_since("4294967295"), Some(i64::from(u32::MAX)));
    assert_eq!(parse_since("12345678901"), None, "beyond u32 is ignored");
}

#[test]
fn parse_since_rejects_non_digits() {
    assert_eq!(parse_since(""), None);
    assert_eq!(parse_since("abc"), None);
    assert_eq!(parse_since("-1"), None);
    assert_eq!(parse_since("1.5"), None);
    assert_eq!(parse_since("1e3"), None);
}

#[test]
fn since_requested_maps_last_and_seconds() {
    let query = HashMap::from([
        ("since".to_string(), "last".to_string()),
        ("hide_watched".to_string(), "1".to_string()),
    ]);
    assert_eq!(since_requested(&query), Some(SinceRequest::Last));
    let query = HashMap::from([("since".to_string(), "42".to_string())]);
    assert_eq!(since_requested(&query), Some(SinceRequest::Seconds(42)));
    let query = HashMap::from([("since".to_string(), "abc".to_string())]);
    assert_eq!(since_requested(&query), None, "unusable values are ignored");
    let query = HashMap::from([("hide_watched".to_string(), "1".to_string())]);
    assert_eq!(since_requested(&query), None);
}

#[test]
fn hide_watched_requested_only_for_one() {
    assert!(hide_watched_requested(&HashMap::from([(
        "hide_watched".to_string(),
        "1".to_string()
    )])));
    assert!(!hide_watched_requested(&HashMap::from([(
        "hide_watched".to_string(),
        "true".to_string()
    )])));
    assert!(!hide_watched_requested(&HashMap::from([(
        "hide_watched".to_string(),
        "0".to_string()
    )])));
    assert!(!hide_watched_requested(&HashMap::new()));
}

#[test]
fn item_video_id_reads_the_url() {
    let good = item("dQw4w9WgXcQ", 1_000);
    assert_eq!(item_video_id(&good), Some("dQw4w9WgXcQ".to_string()));
    let extra = StreamItem {
        url: Some("/watch?v=abcdefghijk&extra=1".to_string()),
        ..Default::default()
    };
    assert_eq!(item_video_id(&extra), Some("abcdefghijk".to_string()));
    let no_query = StreamItem {
        url: Some("/watch".to_string()),
        ..Default::default()
    };
    assert_eq!(item_video_id(&no_query), None);
    let no_url = StreamItem {
        ..Default::default()
    };
    assert_eq!(item_video_id(&no_url), None);
}

#[test]
fn hide_watched_drops_only_matching_ids() {
    let watched: HashSet<String> = ["aaaaaaaaaaa", "bbbbbbbbbcb"]
        .iter()
        .map(|s| s.to_string())
        .collect();
    let kept = hide_watched(
        vec![
            item("aaaaaaaaaaa", 1),
            item("ccccccccccc", 2),
            item("bbbbbbbbbcb", 3),
        ],
        &watched,
    );
    let titles: Vec<&str> = kept.iter().map(|i| i.title.as_deref().unwrap()).collect();
    assert_eq!(
        titles,
        vec!["title-ccccccccccc"],
        "only the watched ids are dropped"
    );
}

#[test]
fn hide_watched_keeps_unparseable_urls() {
    let watched: HashSet<String> = ["a"].iter().map(|s| s.to_string()).collect();
    let kept = hide_watched(
        vec![item("a", 1), item("no-query", 2), item("bad-id", 3)],
        &watched,
    );
    assert_eq!(kept.len(), 3, "unresolvable ids are kept");
}

#[test]
fn since_newer_keeps_strictly_newer() {
    let since = 1_000;
    let kept = since_newer(
        vec![
            item("newer", 1_000_999),
            item("equal", 1_000_000),
            item("older", 999_999),
            item("unknown", -1),
        ],
        since,
    );
    let titles: Vec<&str> = kept.iter().map(|i| i.title.as_deref().unwrap()).collect();
    assert_eq!(
        titles,
        vec!["title-newer"],
        "an upload at the threshold is not new, unknown uploads are dropped"
    );
}

#[test]
fn apply_filters_applies_both_filters() {
    let filters = FeedFilters {
        source: crate::feed_filter::FeedSource::All,
        hide_watched: true,
        since: Some(1_000),
        subscription_group: None,
        pin_view: false,
    };
    let watched: HashSet<String> = ["bbbbbbbbbcb"].iter().map(|s| s.to_string()).collect();
    let kept = apply_filters(
        vec![
            item("aaaaaaaaaaa", 2_000_000),
            item("bbbbbbbbbcb", 3_000_000),
            item("ccccccccccc", 1_000_000),
            item("ddddddddddd", 999_999),
        ],
        &filters,
        &watched,
    );
    let titles: Vec<&str> = kept.iter().map(|i| i.title.as_deref().unwrap()).collect();
    assert_eq!(
        titles,
        vec!["title-aaaaaaaaaaa"],
        "hide watched first, then since"
    );
}

#[test]
fn feed_query_lists_only_active_params() {
    let none = FeedFilters::default();
    assert_eq!(feed_query(false, &none), "");
    assert_eq!(feed_query(true, &none), "?group=channel");
    let watched = FeedFilters {
        source: crate::feed_filter::FeedSource::All,
        hide_watched: true,
        since: None,
        subscription_group: None,
        pin_view: false,
    };
    assert_eq!(feed_query(true, &watched), "?group=channel&hide_watched=1");
    let both = FeedFilters {
        source: crate::feed_filter::FeedSource::All,
        hide_watched: true,
        since: Some(123),
        subscription_group: None,
        pin_view: false,
    };
    assert_eq!(
        feed_query(true, &both),
        "?group=channel&hide_watched=1&since=123"
    );
}

#[test]
fn last_visit_url_appends_since_last() {
    assert_eq!(feed_url_last_visit(false, false), "/ui/feed?since=last");
    assert_eq!(
        feed_url_last_visit(true, true),
        "/ui/feed?group=channel&hide_watched=1&since=last"
    );
}

#[test]
fn format_utc_minutes_formats_known_times() {
    assert_eq!(format_utc_minutes(0), "1970-01-01 00:00 UTC");
    assert_eq!(format_utc_minutes(1_700_000_000), "2023-11-14 22:13 UTC");
    assert_eq!(
        format_utc_minutes(i64::from(u32::MAX)),
        "2106-02-07 06:28 UTC"
    );
    assert_eq!(format_utc_minutes(-1), "1969-12-31 23:59 UTC");
}

#[test]
fn video_id_round_trip_validates_test_ids() {
    let id = VideoId::try_new("dQw4w9WgXcQ").expect("a valid video id");
    assert_eq!(id.as_str(), "dQw4w9WgXcQ");
    assert!(VideoId::try_new("").is_err(), "empty ids are rejected");
    assert!(
        VideoId::try_new("no_underscores").is_err(),
        "invalid ids are rejected"
    );
}

#[test]
fn load_more_carries_the_active_filters() {
    let filters = FeedFilters {
        source: crate::feed_filter::FeedSource::All,
        hide_watched: true,
        since: Some(42),
        subscription_group: None,
        pin_view: false,
    };
    let html = load_more(60, &filters).into_string();
    assert!(
        html.contains(r#"hx-get="/ui/feed/more?offset=60&amp;hide_watched=1&amp;since=42""#),
        "the load-more link re-sends both filters: {html}"
    );
}

#[test]
fn load_more_without_filters_is_unchanged() {
    let html = load_more(60, &FeedFilters::default()).into_string();
    assert!(
        html.contains(r#"hx-get="/ui/feed/more?offset=60""#),
        "the unfiltered load-more link stays plain: {html}"
    );
}

#[test]
fn filter_toolbar_links_toggle_each_filter() {
    let filters = FeedFilters {
        source: crate::feed_filter::FeedSource::All,
        hide_watched: true,
        since: Some(42),
        subscription_group: None,
        pin_view: false,
    };
    let html = filter_toolbar(false, &filters).into_string();
    assert!(
        html.contains(r#"href="/ui/feed?since=42""#),
        "the watched toggle clears only hide_watched: {html}"
    );
    assert!(
        !html.contains("since=last"),
        "with since active the toggle offers no last-visit link: {html}"
    );
    assert!(
        html.contains(r#"href="/ui/feed?hide_watched=1""#),
        "the since toggle clears only since: {html}"
    );
    let plain = filter_toolbar(false, &FeedFilters::default()).into_string();
    assert!(
        plain.contains(r#"href="/ui/feed?hide_watched=1""#),
        "the toolbar offers the watched toggle: {plain}"
    );
    assert!(
        plain.contains(r#"href="/ui/feed?since=last""#),
        "the toolbar offers the last-visit toggle: {plain}"
    );
}

#[test]
fn the_subscription_group_rides_along_in_every_link() {
    let id = uuid::Uuid::parse_str("0b6f1c2e-3d4a-4b5c-8d9e-0f1a2b3c4d5e").unwrap();
    let mut query = HashMap::new();
    query.insert("sgroup".to_owned(), id.to_string());
    assert_eq!(
        crate::feed_filter::subscription_group_requested(&query),
        Some(id)
    );
    query.insert("sgroup".to_owned(), "nope".to_owned());
    assert_eq!(
        crate::feed_filter::subscription_group_requested(&query),
        None
    );
    let filters = FeedFilters {
        subscription_group: Some(id),
        ..FeedFilters::default()
    };
    assert!(filters.is_active());
    assert_eq!(
        crate::feed_filter::feed_url(false, &filters),
        format!("/ui/feed?sgroup={id}")
    );
    let toolbar = filter_toolbar(false, &filters).into_string();
    assert!(
        toolbar.contains(&format!("hide_watched=1&amp;sgroup={id}")),
        "{toolbar}"
    );
    assert!(
        toolbar.contains(&format!("sgroup={id}&amp;since=last")),
        "{toolbar}"
    );
    let more = load_more(60, &filters).into_string();
    assert!(
        more.contains(&format!("offset=60&amp;sgroup={id}")),
        "{more}"
    );
}

/// With pinned feed preferences the plain view is spelled out (a bare
/// `/ui/feed` would redirect to the preferred view); otherwise nothing
/// changes, and a pinned query with other params adds nothing.
#[test]
fn a_pinned_view_names_the_plain_feed_explicitly() {
    let pinned = FeedFilters {
        pin_view: true,
        ..FeedFilters::default()
    };
    assert_eq!(feed_query(false, &pinned), "?group=newest");
    assert_eq!(feed_query(true, &pinned), "?group=channel");
    let hide = FeedFilters {
        hide_watched: true,
        ..pinned
    };
    assert_eq!(feed_query(false, &hide), "?hide_watched=1");
    assert_eq!(feed_query(false, &FeedFilters::default()), "");
}

/// twitch-feed-1: `source=youtube|twitch` narrows the feed; anything else
/// is both, and every feed link keeps the choice.
#[test]
fn the_source_filter_parses_and_carries_into_links() {
    use crate::feed_filter::{FeedSource, source_requested, source_toggle};
    let query = |value: &str| HashMap::from([("source".to_owned(), value.to_owned())]);
    assert_eq!(source_requested(&query("youtube")), FeedSource::YouTube);
    assert_eq!(source_requested(&query("twitch")), FeedSource::Twitch);
    assert_eq!(source_requested(&query("TWITCH")), FeedSource::All);
    assert_eq!(source_requested(&HashMap::new()), FeedSource::All);

    let twitch = FeedFilters {
        source: FeedSource::Twitch,
        ..FeedFilters::default()
    };
    assert!(twitch.is_active(), "one service is a filter");
    assert_eq!(feed_query(false, &twitch), "?source=twitch");
    assert_eq!(feed_query(true, &twitch), "?group=channel&source=twitch");
    assert!(
        load_more(60, &twitch)
            .into_string()
            .contains("/ui/feed/more?offset=60&amp;source=twitch"),
        "the next page stays on Twitch"
    );
    assert!(
        filter_toolbar(false, &twitch)
            .into_string()
            .contains("source=twitch&amp;since=last"),
        "new since last visit keeps the source"
    );
    assert_eq!(
        feed_query(false, &FeedFilters::default()),
        "",
        "All adds nothing"
    );

    let toggle = source_toggle(false, &twitch).into_string();
    assert!(toggle.contains(r#"href="/ui/feed">All</a>"#), "{toggle}");
    assert!(
        toggle.contains(r#"href="/ui/feed?source=youtube">YouTube</a>"#),
        "{toggle}"
    );
    assert!(
        toggle
            .contains(r#"class="active" href="/ui/feed?source=twitch" aria-current="true">Twitch"#),
        "{toggle}"
    );
}
