use crate::twitch::{
    TwitchLiveView, TwitchVodRow, TwitchVodsView, render, render_not_found, render_offline_page,
    render_vod, render_vod_not_found, render_vod_unavailable,
};

fn live() -> TwitchLiveView {
    TwitchLiveView {
        login: "onair".to_string(),
        name: "On Air".to_string(),
        title: "Building a parser".to_string(),
        viewers: 12_300,
        started_ms: 1_700_000_000_000,
    }
}

fn vod(muted: bool) -> crate::twitch::TwitchVodView {
    crate::twitch::TwitchVodView {
        id: "123456".to_string(),
        title: "Marathon day 3".to_string(),
        channel_login: "caedrel".to_string(),
        created_ms: 1_794_650_632_000,
        expires_ms: 1_799_834_632_000,
        length_seconds: Some(52_775),
        muted,
    }
}

fn vods_page() -> TwitchVodsView {
    TwitchVodsView {
        rows: vec![
            TwitchVodRow {
                id: "100".to_string(),
                title: "Stream 100".to_string(),
                created_ms: Some(1_794_650_632_000),
                length_seconds: Some(52_775),
                views: Some(6_166_564),
                thumbnail: Some("https://thumb.example/v.jpg".to_string()),
            },
            TwitchVodRow {
                id: "101".to_string(),
                title: "Untitled".to_string(),
                created_ms: None,
                length_seconds: None,
                views: None,
                thumbnail: None,
            },
        ],
        next_cursor: Some("o30".to_string()),
    }
}

#[test]
fn watch_page_shows_the_live_channel() {
    let page = render(&live(), None, None, None);
    assert!(page.contains(r#"class="badge badge-live""#), "{page}");
    assert!(page.contains(">LIVE<"), "{page}");
    assert!(page.contains("On Air"), "{page}");
    assert!(page.contains("Building a parser"), "{page}");
    assert!(page.contains("viewers"), "{page}");
    assert!(
        page.contains(r#"data-start-ms="1700000000000""#),
        "the start time is carried for the client: {page}"
    );
}

#[test]
fn watch_page_marks_the_slot_for_the_player_island() {
    let page = render(&live(), None, None, None);
    assert!(
        page.contains(r#"id="player-slot""#),
        "ui.js only loads the island into #player-slot: {page}"
    );
    assert!(
        page.contains(r#"data-player-src="/ui/static/twitch.js?v="#),
        "the slot names the player script to load: {page}"
    );
    assert!(
        page.contains(r#"data-twitch-login="onair""#),
        "the slot carries the login: {page}"
    );
}

#[test]
fn live_and_vod_slots_name_the_versioned_shaka_url() {
    let expected = format!(
        r#"data-twitch-shaka-src="/ui/static/shaka.js?v={}""#,
        crate::assets::shaka_hash()
    );
    let live_page = render(&live(), None, None, None);
    assert!(
        live_page.contains(&expected),
        "the live slot names the cacheable Shaka URL {expected}: {live_page}"
    );
    let vod_page = render_vod(&vod(false), None);
    assert!(
        vod_page.contains(&expected),
        "the VOD slot names the cacheable Shaka URL {expected}: {vod_page}"
    );
}

#[test]
fn offline_page_says_so_and_carries_no_player() {
    let page = render_offline_page("someone", None, None, None);
    assert!(page.contains("someone"), "{page}");
    assert!(page.contains("not live"), "{page}");
    assert!(
        !page.contains("player-slot"),
        "an offline channel gets no player: {page}"
    );
    assert!(!page.contains(">LIVE<"), "{page}");
}

#[test]
fn offline_page_escapes_the_login() {
    let page = render_offline_page("a\"><script>x</script>", None, None, None);
    assert!(
        !page.contains(r#"<script>x</script>"#),
        "the login is never raw HTML: {page}"
    );
}

#[test]
fn unrouteable_login_gets_a_not_found_page() {
    let page = render_not_found(None);
    assert!(page.contains("Not found"), "{page}");
    assert!(!page.contains("player-slot"), "{page}");
}

#[test]
fn live_page_lists_past_broadcasts_below_the_player() {
    let page = render(&live(), Some(&vods_page()), None, None);
    assert!(page.contains("Past broadcasts"), "{page}");
    assert!(
        page.contains(r#"href="/ui/tw/v/100""#) && page.contains("Stream 100"),
        "the VOD links to its page: {page}"
    );
    assert!(
        page.contains(r#"src="https://thumb.example/v.jpg""#),
        "the row carries its (already proxied) thumbnail: {page}"
    );
    assert!(page.contains("6.2M views"), "{page}");
    assert!(
        page.contains(r#"href="/ui/tw/onair?cursor=o30""#),
        "the next page is a plain link with the cursor: {page}"
    );
}

#[test]
fn offline_page_lists_past_broadcasts_too() {
    // A page whose only row carries no thumbnail: the row must render no image.
    let page = render_offline_page(
        "someone",
        Some(&TwitchVodsView {
            rows: vec![TwitchVodRow {
                id: "101".to_string(),
                title: "Untitled".to_string(),
                created_ms: None,
                length_seconds: None,
                views: None,
                thumbnail: None,
            }],
            next_cursor: None,
        }),
        None,
        None,
    );
    assert!(page.contains("Past broadcasts"), "{page}");
    assert!(
        page.contains(r#"href="/ui/tw/v/101""#),
        "every row links to its VOD page: {page}"
    );
    assert!(
        !page.contains("vod-thumb"),
        "a row without a thumbnail renders no image: {page}"
    );
    assert!(
        !page.contains("player-slot"),
        "the list adds no player: {page}"
    );
}

#[test]
fn a_list_that_failed_to_load_leaves_the_page_without_the_section() {
    let page = render_offline_page("someone", None, None, None);
    assert!(!page.contains("Past broadcasts"), "{page}");
}

#[test]
fn vod_page_shows_the_metadata_and_the_slot() {
    let page = render_vod(&vod(false), None);
    assert!(page.contains("Marathon day 3"), "{page}");
    assert!(
        page.contains(r#"href="/ui/tw/caedrel""#),
        "the channel links to its live page: {page}"
    );
    assert!(page.contains("14:39:35"), "the length is shown: {page}");
    assert!(
        page.contains("expected to be available until") && page.contains("2027-01-13"),
        "the retention notice names the expiry date: {page}"
    );
    assert!(
        !page.contains("vod-muted"),
        "no muted note without muted segments: {page}"
    );
    assert!(
        page.contains(r#"id="player-slot""#)
            && page.contains(r#"data-player-src="/ui/static/twitch.js?v="#),
        "the slot names the player island: {page}"
    );
    assert!(
        page.contains(r#"data-twitch-vod="123456""#),
        "the slot carries the VOD id: {page}"
    );
    assert!(
        !page.contains(r#"data-twitch-login="#),
        "the VOD slot is not a live slot: {page}"
    );
}

#[test]
fn vod_page_notes_muted_segments() {
    let page = render_vod(&vod(true), None);
    assert!(
        page.contains("vod-muted") && page.contains("audio muted"),
        "the muted note is shown: {page}"
    );
}

#[test]
fn vod_not_found_page_is_friendly() {
    let page = render_vod_not_found(None);
    assert!(page.contains("Not found"), "{page}");
    assert!(page.contains("deleted"), "{page}");
    assert!(!page.contains("player-slot"), "{page}");
}

#[test]
fn vod_unavailable_page_asks_to_retry() {
    let page = render_vod_unavailable(None);
    assert!(page.contains("busy"), "{page}");
    assert!(page.contains("try again"), "{page}");
    assert!(!page.contains("player-slot"), "{page}");
}

#[test]
fn vod_page_escapes_the_metadata() {
    let mut view = vod(false);
    view.title = "a\"><script>x</script>".to_string();
    view.channel_login = "b\"><script>y</script>".to_string();
    let page = render_vod(&view, None);
    assert!(!page.contains(r#"<script>x</script>"#), "{page}");
    assert!(!page.contains(r#"<script>y</script>"#), "{page}");
}

#[test]
fn live_page_carries_the_chat_panel() {
    let page = render(&live(), None, None, Some("http://p/proxy"));
    assert!(
        page.contains(r#"class="twitch-chat""#),
        "the live page gets the chat section: {page}"
    );
    assert!(
        page.contains(r#"data-chat-url="/x/chat/twitch/onair""#),
        "the panel names its chat stream: {page}"
    );
    assert!(
        page.contains(r#"data-chat-proxy-base="http://p/proxy""#),
        "the panel carries the unsigned proxy base for emotes: {page}"
    );
    assert!(
        page.contains(r#"data-chat-assets-url="/x/chat/twitch/onair/assets""#),
        "the panel names its chat-assets endpoint: {page}"
    );
    assert!(page.contains("data-chat-list"), "the message list: {page}");
    assert!(
        !page.contains("data-chat-replay-url"),
        "the live page has no replay panel: {page}"
    );
    assert!(
        page.contains("data-chat-new"),
        "the new-messages button: {page}"
    );
    assert!(
        page.contains(r#"src="/ui/static/chat.js?v="#),
        "the chat island script is loaded by the section: {page}"
    );
    assert!(
        page.contains(">Chat<"),
        "the panel header says Chat: {page}"
    );
}

#[test]
fn chat_panel_omits_the_proxy_base_when_signed() {
    let page = render(&live(), None, None, None);
    assert!(
        !page.contains("data-chat-proxy-base"),
        "with a signing secret set the browser gets no proxy base: {page}"
    );
    assert!(
        page.contains(r#"data-chat-url="/x/chat/twitch/onair""#),
        "the chat itself still works: {page}"
    );
    assert!(
        page.contains(r#"data-chat-assets-url="/x/chat/twitch/onair/assets""#),
        "assets come proxied from the server, so they work even signed: {page}"
    );
}

#[test]
fn offline_page_carries_the_chat_panel_too() {
    let page = render_offline_page("someone", None, None, Some("http://p/proxy"));
    assert!(
        page.contains(r#"data-chat-url="/x/chat/twitch/someone""#),
        "chat is live even when the stream is not: {page}"
    );
    assert!(
        !page.contains("player-slot"),
        "the chat adds no player: {page}"
    );
}

#[test]
fn vod_page_has_chat_replay_panel() {
    let page = render_vod(&vod(false), None);
    assert!(
        page.contains(r#"data-chat-replay-url="/x/chat/twitch/vod/123456""#),
        "the replay panel names its page endpoint: {page}"
    );
    assert!(
        page.contains(r#"data-chat-assets-url="/x/chat/twitch/caedrel/assets""#),
        "the panel can load the channel's badges and emotes: {page}"
    );
    assert!(
        page.contains("twitch-chat twitch-chat-replay"),
        "the panel is a replay chat panel: {page}"
    );
    assert!(
        page.contains("Chat replay") && page.contains("data-chat-list"),
        "the panel carries the replay header and the message list: {page}"
    );
    assert!(
        !page.contains("data-chat-url="),
        "the VOD page never opens a live chat stream: {page}"
    );
}

#[test]
fn vod_page_without_a_channel_login_has_no_assets_source() {
    let mut vod = vod(false);
    vod.channel_login = String::new();
    let page = render_vod(&vod, None);
    assert!(
        page.contains(r#"data-chat-replay-url="/x/chat/twitch/vod/123456""#),
        "replay works without knowing the channel: {page}"
    );
    assert!(
        !page.contains("data-chat-assets-url"),
        "no assets fetch can point at an empty login: {page}"
    );
}
