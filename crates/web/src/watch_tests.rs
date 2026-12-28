//! Unit tests for the watch page body and the comment items (5c-3).

use model::comments::{Comment, CommentsPage};
use model::streams::{ChapterSegment, PipedStream, StreamItem, Streams};

use crate::comments::{
    comment_item, comments_fragment_body, comments_section, replies_fragment_body,
};
use crate::watch::{WatchExtras, resume_at, watch_body, watch_body_with};

/// A fully-populated stream used by the watch page tests.
fn streams() -> Streams {
    Streams {
        title: Some("My video".to_string()),
        description: Some("A description".to_string()),
        upload_date: Some("2 years ago".to_string()),
        uploader: Some("The Uploader".to_string()),
        uploader_url: Some("/channel/UCuploader".to_string()),
        uploader_avatar: Some("https://example.com/avatar.jpg".to_string()),
        thumbnail_url: Some("https://i.ytimg.com/vi/abc/hqdefault.jpg".to_string()),
        uploader_verified: true,
        duration: 600,
        views: 1_000_000,
        likes: 5_000,
        uploader_subscriber_count: 42_000,
        ..Streams::default()
    }
}

/// A comment with all its marks and a replies token set.
fn comment() -> Comment {
    Comment {
        author: "Someone".to_string(),
        comment_id: "cid1".to_string(),
        comment_text: Some("A <b>nice</b> comment\nsecond line".to_string()),
        commented_time: "1 day ago".to_string(),
        commentor_url: "/channel/UCsomeone".to_string(),
        replies_page: Some("a b".to_string()),
        like_count: 42,
        reply_count: 7,
        hearted: true,
        pinned: true,
        verified: true,
        ..Comment::default()
    }
}

#[test]
fn watch_page_renders_title_uploader_stats() {
    let html = watch_body(&streams(), "abc", None, None, None, false).into_string();
    assert!(html.contains("<h1 class=\"watch-title\">My video</h1>"));
    assert!(html.contains("The Uploader"));
    assert!(html.contains("href=\"/ui/channel/UCuploader\""));
    assert!(html.contains("1.0M views"));
    assert!(html.contains("5.0K likes"));
    assert!(html.contains("2 years ago"));
    assert!(html.contains("42.0K subscribers"));
    assert!(html.contains("✔"));
}

#[test]
fn watch_page_has_empty_player_slot_with_video_id() {
    let html = watch_body(&streams(), "abc123", None, None, None, false).into_string();
    assert!(
        html.contains("<div id=\"player-slot\" class=\"player-slot\" data-video-id=\"abc123\"")
    );
    assert!(html.contains("data-poster=\"https://i.ytimg.com/vi/abc/hqdefault.jpg\""));
}

#[test]
fn watch_description_is_escaped_truncated_with_details() {
    let description = format!("first {}\nsecond", "x".repeat(1500));
    let mut video = streams();
    video.description = Some(description.clone());
    let html = watch_body(&video, "abc", None, None, None, false).into_string();
    // The text is escaped, never raw HTML.
    assert!(!html.contains("<b>"));
    assert!(html.contains("<div class=\"watch-desc\">"));
    assert!(html.contains("<details>"));
    assert!(html.contains("<summary class=\"desc-more\">Show more</summary>"));
    // The truncated view starts with the first 1500 chars, the expand has all.
    assert!(html.contains(&description[..description.find('\n').unwrap() + 1]));
}

#[test]
fn watch_chapters_render_with_seek_links() {
    let mut video = streams();
    video.chapters = vec![
        ChapterSegment {
            title: Some("Intro".to_string()),
            image: None,
            start: 0,
        },
        ChapterSegment {
            title: Some("The point".to_string()),
            image: None,
            start: 721,
        },
    ];
    let html = watch_body(&video, "abc", None, None, None, false).into_string();
    assert!(html.contains("href=\"/ui/watch?v=abc&amp;t=0\""));
    assert!(html.contains("Intro"));
    assert!(html.contains("href=\"/ui/watch?v=abc&amp;t=721\""));
    assert!(html.contains("12:01"));
}

#[test]
fn watch_related_cards_render() {
    let mut video = streams();
    video.related_streams = vec![StreamItem {
        url: Some("/watch?v=dQw4w9WgXcQ".to_string()),
        title: Some("Related video".to_string()),
        thumbnail: Some("https://i.ytimg.com/vi/dQw4w9WgXcQ/hqdefault.jpg".to_string()),
        uploader_name: Some("Another".to_string()),
        ..StreamItem::default()
    }];
    let html = watch_body(&video, "abc", None, None, None, false).into_string();
    assert!(html.contains("<section class=\"watch-related\">"));
    assert!(html.contains("Related video"));
    assert!(html.contains("href=\"/ui/watch?v=dQw4w9WgXcQ\""));
}

#[test]
fn watch_live_video_shows_badge_not_duration() {
    let mut streams = streams();
    streams.livestream = true;
    streams.duration = -1;
    let html = watch_body(&streams, "abc", None, None, None, false).into_string();
    assert!(html.contains("<span class=\"badge badge-live\">LIVE</span>"));
    assert!(!html.contains("10:00"));
}

#[test]
fn live_videos_get_the_youtube_chat_panel() {
    let mut streams = streams();
    streams.livestream = true;
    let html = watch_body(&streams, "dQw4w9WgXcQ", None, None, None, false).into_string();
    assert!(
        html.contains(r#"class="twitch-chat youtube-chat""#),
        "{html}"
    );
    assert!(html.contains(r#"data-chat-url="/x/chat/youtube/dQw4w9WgXcQ""#));
    assert!(
        !html.contains("data-chat-assets-url"),
        "no Twitch assets route"
    );
    assert!(html.contains("/ui/static/chat.js?v="));
}

#[test]
fn finished_streams_get_the_chat_replay_panel() {
    let mut streams = streams();
    streams.was_live = true;
    let html = watch_body(&streams, "dQw4w9WgXcQ", None, None, None, false).into_string();
    assert!(
        html.contains(r#"data-chat-replay-url="/x/chat/youtube/replay/dQw4w9WgXcQ""#),
        "{html}"
    );
    assert!(html.contains("Chat replay"));
    assert!(!html.contains("data-chat-url="), "no live chat");
    streams.livestream = true;
    let html = watch_body(&streams, "dQw4w9WgXcQ", None, None, None, false).into_string();
    assert!(
        !html.contains("data-chat-replay-url"),
        "live: the live panel instead"
    );
    assert!(html.contains("data-chat-url="));
}

#[test]
fn recorded_videos_have_no_chat_panel() {
    let html = watch_body(&streams(), "dQw4w9WgXcQ", None, None, None, false).into_string();
    assert!(!html.contains("data-chat-url"));
    assert!(!html.contains("chat.js"));
}

#[test]
fn captioned_videos_offer_the_transcript() {
    let mut streams = streams();
    streams.subtitles = vec![model::streams::Subtitle {
        url: Some("https://www.youtube.com/api/timedtext?v=x".to_owned()),
        mime_type: Some("text/vtt".to_owned()),
        name: Some("English".to_owned()),
        code: Some("en".to_owned()),
        auto_generated: false,
    }];
    let html = watch_body(&streams, "dQw4w9WgXcQ", None, None, None, false).into_string();
    assert!(
        html.contains(r#"hx-get="/ui/transcript?v=dQw4w9WgXcQ""#),
        "{html}"
    );
    streams.livestream = true;
    let html = watch_body(&streams, "dQw4w9WgXcQ", None, None, None, false).into_string();
    assert!(!html.contains("/ui/transcript"), "no transcript while live");
    let html = watch_body(&self::streams(), "dQw4w9WgXcQ", None, None, None, false).into_string();
    assert!(
        !html.contains("/ui/transcript"),
        "no captions, no transcript"
    );
}

#[test]
fn recorded_videos_offer_an_audio_download() {
    let mut streams = streams();
    // A plain audio link (a URL-less format offers no download,
    // fix-sabr-only).
    streams.audio_streams = vec![model::streams::PipedStream {
        url: Some("https://example.invalid/a.m4a".to_owned()),
        itag: 140,
        ..model::streams::PipedStream::default()
    }];
    let html = watch_body(&streams, "dQw4w9WgXcQ", None, None, None, false).into_string();
    assert!(
        html.contains(r#"href="/x/download/dQw4w9WgXcQ/audio""#),
        "{html}"
    );
    assert!(html.contains(r#"hx-boost="false""#));
    streams.livestream = true;
    let html = watch_body(&streams, "dQw4w9WgXcQ", None, None, None, false).into_string();
    assert!(!html.contains("/x/download/"), "no download while live");
    let html = watch_body(&self::streams(), "dQw4w9WgXcQ", None, None, None, false).into_string();
    assert!(!html.contains("/x/download/"), "no audio, no download");
}

#[test]
fn the_player_extras_wait_for_their_script() {
    let html = watch_body(&streams(), "dQw4w9WgXcQ", None, None, None, false).into_string();
    assert!(
        html.contains(r#"class="player-extras" data-player-extras hidden"#),
        "{html}"
    );
    assert!(html.contains(r#"select data-sleep"#));
    assert!(html.contains(r#"data-audio-only aria-pressed="false""#));
    assert!(html.contains(&format!(
        "/ui/static/player-extras.js?v={}",
        crate::assets::player_extras_hash()
    )));
}

#[test]
fn the_watch_page_offers_a_wide_player() {
    let html = watch_body(&streams(), "dQw4w9WgXcQ", None, None, None, false).into_string();
    assert!(
        html.contains(r#"class="player-wide-toggle" data-wide aria-pressed="false""#),
        "{html}"
    );
    assert!(html.contains("Wide player"));
    let js = crate::assets::PLAYER_EXTRAS;
    assert!(js.contains("\"rp:wide\""), "the choice is remembered");
    assert!(js.contains("watch-wide"), "the toggle sets the grid class");
}

#[test]
fn loud_videos_offer_volume_normalisation() {
    let mut streams = streams();
    streams.loudness_db = Some(6.5);
    let html = watch_body(&streams, "dQw4w9WgXcQ", None, None, None, false).into_string();
    assert!(html.contains(r#"data-loudness-db="6.50""#), "{html}");
    assert!(html.contains("data-normalize"));
    streams.loudness_db = Some(-3.0);
    let html = watch_body(&streams, "dQw4w9WgXcQ", None, None, None, false).into_string();
    assert!(
        !html.contains("data-normalize"),
        "quiet tracks are not boosted"
    );
    let html = watch_body(&self::streams(), "dQw4w9WgXcQ", None, None, None, false).into_string();
    assert!(!html.contains("data-loudness-db"));
}

#[test]
fn comment_item_renders_marks_and_escapes_text() {
    let html = comment_item(&comment(), "abc").into_string();
    assert!(html.contains("<div class=\"comment\">"));
    assert!(html.contains("Someone"));
    assert!(html.contains("href=\"/ui/channel/UCsomeone\""));
    assert!(html.contains("✔"));
    assert!(html.contains("Pinned"));
    assert!(html.contains("Creator's heart"));
    assert!(html.contains("1 day ago"));
    // The text is the extractor's comment HTML read safely (12-07): its
    // styling tags are dropped, never rendered, and newlines are kept.
    assert!(html.contains("A nice comment\nsecond line"), "{html}");
    assert!(!html.contains("<b>"));
    let mut hostile = comment();
    hostile.comment_text = Some("&lt;script&gt;x&lt;/script&gt;<script>y</script>".to_string());
    let html = comment_item(&hostile, "abc").into_string();
    assert!(html.contains("&lt;script&gt;x&lt;/script&gt;y"), "{html}");
    assert!(!html.contains("<script>"));
    assert!(html.contains("42 likes"));
    assert!(html.contains("7 replies"));
    assert!(html.contains("Show replies (7)"));
    assert!(html.contains("hx-target=\"#replies-cid1\""));
    assert!(html.contains("hx-swap=\"innerHTML\""));
    assert!(html.contains("page=a%20b"));
}

#[test]
fn comment_without_replies_token_has_no_button() {
    let mut comment = comment();
    comment.replies_page = None;
    let html = comment_item(&comment, "abc").into_string();
    assert!(!html.contains("show-replies"));
    assert!(!html.contains("Show replies"));
    assert!(html.contains("cid1"));
}

#[test]
fn comments_fragment_has_no_layout_and_next_button() {
    let page = CommentsPage {
        comments: vec![comment()],
        nextpage: Some("n2".to_string()),
        ..CommentsPage::default()
    };
    let html = comments_fragment_body("abc", &page).into_string();
    assert!(!html.contains("<!DOCTYPE"));
    assert!(!html.contains("<html"));
    assert!(html.contains("Someone"));
    assert!(html.contains("Load more"));
    assert!(html.contains("page=n2"));
    assert!(html.contains("hx-swap=\"outerHTML\""));
}

#[test]
fn replies_fragment_targets_parent_container() {
    let page = CommentsPage {
        comments: vec![comment()],
        nextpage: None,
        ..CommentsPage::default()
    };
    let html = replies_fragment_body("abc", &page).into_string();
    // The reply item is swapped into the parent's container and keeps its own.
    assert!(html.contains("<div class=\"comment\">"));
    assert!(html.contains("replies-cid1"));
    assert!(!html.contains("Load more"));
}

#[test]
fn watch_page_with_missing_optional_fields() {
    let html = watch_body(&Streams::default(), "abc", None, None, None, false).into_string();
    assert!(html.contains("<div id=\"player-slot\""));
    assert!(html.contains("data-video-id=\"abc\""));
    assert!(html.contains("Comments are unavailable"));
    let disabled = CommentsPage {
        disabled: true,
        ..CommentsPage::default()
    };
    let html = comments_section("abc", &disabled).into_string();
    assert!(html.contains("Comments are turned off"));
}

#[test]
fn watch_page_exposes_player_script_urls_with_hashes() {
    let html = watch_body(&streams(), "abc", None, None, None, false).into_string();
    let shaka = format!(
        "data-shaka-src=\"/ui/static/shaka.js?v={}\"",
        crate::assets::shaka_hash()
    );
    let player = format!(
        "data-player-src=\"/ui/static/player.js?v={}\"",
        crate::assets::player_hash()
    );
    let player_sb = format!(
        "data-player-sb-src=\"/ui/static/player-sb.js?v={}\"",
        crate::assets::player_sb_hash()
    );
    assert!(
        html.contains(&shaka),
        "the slot must carry the hashed shaka URL for the ui.js loader"
    );
    assert!(
        html.contains(&player),
        "the slot must carry the hashed player URL for the ui.js loader"
    );
    assert!(
        html.contains(&player_sb),
        "the slot must carry the hashed player-sb URL for the ui.js loader"
    );
    let player_mini = format!(
        "data-player-mini-src=\"/ui/static/player-mini.js?v={}\"",
        crate::assets::player_mini_hash()
    );
    assert!(
        html.contains(&player_mini),
        "the slot must carry the hashed player-mini URL for the ui.js loader"
    );
}

#[test]
fn watch_page_start_param_becomes_data_start_clamped() {
    let html = watch_body(&streams(), "abc", Some(123), None, None, false).into_string();
    assert!(
        html.contains("data-start=\"123\""),
        "the start offset must reach the player slot as data-start"
    );
}

#[test]
fn watch_page_without_start_has_no_data_start() {
    let html = watch_body(&streams(), "abc", None, None, None, false).into_string();
    assert!(
        !html.contains("data-start"),
        "no data-start attribute when the page was not asked to start at an offset"
    );
}

/// web-resume: the signed-in user's stored position reaches the player
/// slot, so a video started on another device goes on where it stopped.
#[test]
fn a_stored_position_becomes_data_resume() {
    let extras = WatchExtras {
        resume: Some(754),
        ..WatchExtras::default()
    };
    let page = watch_body_with(
        &streams(),
        "abc",
        None,
        None,
        (Some("csrf"), false),
        &extras,
    )
    .into_string();
    assert!(
        page.contains("data-resume=\"754\""),
        "the stored position must reach the player slot as data-resume"
    );
}

/// No stored position for a guest, or in a playlist that remembers none.
#[test]
fn no_data_resume_without_history() {
    let extras = WatchExtras {
        resume: Some(754),
        ..WatchExtras::default()
    };
    for history in [(None, false), (Some("csrf"), true)] {
        let page = watch_body_with(&streams(), "abc", None, None, history, &extras).into_string();
        assert!(
            !page.contains("data-resume"),
            "no data-resume when the page keeps no history ({history:?})"
        );
    }
}

/// The app's resume rules: a barely begun or a finished video starts over.
#[test]
fn a_stored_position_resumes_by_the_app_rules() {
    assert_eq!(resume_at(754, Some(1200)), 754);
    assert_eq!(resume_at(754, None), 754);
    assert_eq!(resume_at(5, Some(1200)), 0, "the first 5 s are the start");
    assert_eq!(resume_at(6, Some(1200)), 6);
    assert_eq!(
        resume_at(1191, Some(1200)),
        0,
        "under 10 s from the end is finished"
    );
    assert_eq!(resume_at(1190, Some(1200)), 1190);
    assert_eq!(
        resume_at(754, Some(0)),
        754,
        "an unknown length finishes nothing"
    );
}

#[test]
fn watch_page_has_no_direct_player_script_tags() {
    let html = watch_body(&streams(), "abc", None, None, None, false).into_string();
    for url in ["shaka.js", "player.js", "player-mini.js", "player-sb.js"] {
        assert!(
            !html.contains(&format!("<script src=\"/ui/static/{url}")),
            "the watch page must not embed the {url} script tag directly: the ui.js loader fetches it on demand"
        );
    }
}

/// The collapse preferences wrap the description, comments and related
/// videos in closed `<details>`; the defaults leave the markup unchanged.
#[test]
fn collapse_preferences_wrap_sections() {
    let mut video = streams();
    video.related_streams = vec![StreamItem {
        url: Some("/watch?v=dQw4w9WgXcQ".to_string()),
        title: Some("Next".to_string()),
        ..StreamItem::default()
    }];
    let plain = watch_body(&video, "abc", None, None, None, false).into_string();
    assert!(!plain.contains("watch-collapsed"), "{plain}");
    let prefs = api::UiPrefs {
        collapse: api::Collapse {
            comments: true,
            description: true,
            related: true,
        },
        ..api::UiPrefs::default()
    };
    let extras = WatchExtras {
        prefs,
        ..WatchExtras::default()
    };
    let page = watch_body_with(&video, "abc", None, None, (None, false), &extras).into_string();
    for label in ["Description", "Comments", "Up next"] {
        assert!(
            page.contains(&format!(
                r#"<details class="watch-collapsed"><summary>{label}</summary>"#
            )),
            "{label}: {page}"
        );
    }
    // No empty collapsed block for a missing description.
    video.description = None;
    let page = watch_body_with(&video, "abc", None, None, (None, false), &extras).into_string();
    assert!(!page.contains("<summary>Description</summary>"), "{page}");
}

/// With a next video the extras row carries its URL and the Autoplay
/// switch; without one, neither.
#[test]
fn the_autoplay_switch_needs_a_next_video() {
    let extras = WatchExtras {
        next_url: Some("/ui/watch?v=dQw4w9WgXcQ".to_owned()),
        ..WatchExtras::default()
    };
    let page = watch_body_with(&streams(), "abc", None, None, (None, false), &extras).into_string();
    assert!(
        page.contains(r#"data-next-url="/ui/watch?v=dQw4w9WgXcQ""#),
        "{page}"
    );
    assert!(page.contains("data-autoplay"), "{page}");
    let plain = watch_body(&streams(), "abc", None, None, None, false).into_string();
    assert!(!plain.contains("data-next-url") && !plain.contains("data-autoplay"));
}

/// yt-watch-reports: only a page fetched signed in to YouTube asks the
/// player to report what it does.
#[test]
fn only_a_signed_in_page_asks_for_watch_reports() {
    let extras = WatchExtras {
        watch_reports: true,
        ..WatchExtras::default()
    };
    let page = watch_body_with(&streams(), "abc", None, None, (None, false), &extras).into_string();
    assert!(page.contains(r#"data-watch-reports="1""#), "{page}");
    let guest = watch_body(&streams(), "abc", None, None, None, false).into_string();
    assert!(!guest.contains("data-watch-reports"), "{guest}");
}

#[test]
fn comment_item_names_an_author_youtube_left_blank() {
    let mut nameless = comment();
    nameless.author = String::new();
    let html = comment_item(&nameless, "abc").into_string();
    assert!(
        html.contains("Unnamed channel"),
        "a blank author gets a fallback name: {html}"
    );
}

/// fix-sabr-only: the audio download link appears only when an audio
/// format has a link (a SABR-only answer keeps its formats URL-less, and
/// the download then had nothing to fetch).
#[test]
fn the_audio_download_needs_a_plain_audio_link() {
    let audio = |url: &str| PipedStream {
        url: Some(url.to_owned()),
        mime_type: Some("audio/mp4".to_owned()),
        itag: 140,
        ..PipedStream::default()
    };
    let mut video = streams();
    video.audio_streams = vec![audio("")];
    let html = watch_body(&video, "abc", None, None, None, false).into_string();
    assert!(!html.contains("Download audio"), "{html}");
    video.audio_streams = vec![audio("https://example.invalid/a.m4a")];
    let html = watch_body(&video, "abc", None, None, None, false).into_string();
    assert!(html.contains("Download audio"), "{html}");
}
