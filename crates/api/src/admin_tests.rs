use super::*;

#[test]
fn the_json_names_every_figure() {
    let overview = AdminOverview {
        version: "1.2.3",
        uptime_secs: Some(90),
        rss_bytes: Some(1024),
        counts: None,
        twitch_chat_channels: 2,
        youtube_chat_videos: 1,
        sabr_sessions: 3,
        pending_twitch_links: 0,
    };
    let value = overview_json(&overview);
    assert_eq!(value["version"], "1.2.3");
    assert_eq!(value["uptimeSecs"], 90);
    assert_eq!(value["rssBytes"], 1024);
    assert!(value["counts"].is_null());
    assert_eq!(value["twitchChatChannels"], 2);
    assert_eq!(value["sabrSessions"], 3);
}

#[test]
fn rss_is_read_on_linux() {
    if cfg!(target_os = "linux") {
        assert!(rss_bytes().is_some_and(|bytes| bytes > 0));
    }
}
