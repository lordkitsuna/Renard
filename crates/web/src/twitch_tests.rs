use crate::twitch::{TwitchLiveView, render, render_not_found, render_offline_page};

fn live() -> TwitchLiveView {
    TwitchLiveView {
        login: "onair".to_string(),
        name: "On Air".to_string(),
        title: "Building a parser".to_string(),
        viewers: 12_300,
        started_ms: 1_700_000_000_000,
    }
}

#[test]
fn watch_page_shows_the_live_channel() {
    let page = render(&live(), None);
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
    let page = render(&live(), None);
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
fn offline_page_says_so_and_carries_no_player() {
    let page = render_offline_page("someone", None);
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
    let page = render_offline_page("a\"><script>x</script>", None);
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
