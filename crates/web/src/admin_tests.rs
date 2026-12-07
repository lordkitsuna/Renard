use super::*;

#[test]
fn sizes_and_uptimes_read_well() {
    assert_eq!(human_bytes(512), "512 B");
    assert_eq!(human_bytes(1536), "1.5 KB");
    assert_eq!(human_bytes(13 * 1024 * 1024), "13.0 MB");
    assert_eq!(human_uptime(59), "0m");
    assert_eq!(human_uptime(3 * 3600 + 120), "3h 2m");
    assert_eq!(human_uptime(2 * 86_400 + 3600 + 60), "2d 1h 1m");
}

#[test]
fn the_page_shows_the_figures_or_says_they_are_missing() {
    let overview = AdminOverview {
        version: "0.1.0",
        uptime_secs: Some(120),
        rss_bytes: Some(20 * 1024 * 1024),
        counts: None,
        twitch_chat_channels: 1,
        youtube_chat_videos: 0,
        sabr_sessions: 2,
        pending_twitch_links: 0,
    };
    let html = admin_body(&overview).into_string();
    assert!(html.contains("Instance overview"));
    assert!(html.contains("20.0 MB"));
    assert!(html.contains("2m"));
    assert!(html.contains("database figures are unavailable"));
}
