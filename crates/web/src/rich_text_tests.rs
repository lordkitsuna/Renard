use super::*;

const VIDEO: &str = "dQw4w9WgXcQ";

fn render(source: &str) -> String {
    rich_markup(source, VIDEO, Some(3600)).into_string()
}

#[test]
fn breaks_and_entities_render_instead_of_showing_tags() {
    let html = render("Tom &amp; Jerry<br>line &lt;2&gt; &quot;q&quot; it&#x27;s");
    assert_eq!(html, "Tom &amp; Jerry<br>line &lt;2&gt; &quot;q&quot; it's");
}

#[test]
fn styling_tags_are_dropped_but_their_text_stays() {
    assert_eq!(render("<b>bold</b> and <i>it</i>"), "bold and it");
}

#[test]
fn a_timestamp_of_this_video_seeks_in_place() {
    let html =
        render(r#"<a href="https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=83s">1:23</a> chorus"#);
    assert_eq!(
        html,
        r#"<a href="/watch?v=dQw4w9WgXcQ&amp;t=83" data-seek="83" data-seek-video="dQw4w9WgXcQ">1:23</a> chorus"#
    );
}

#[test]
fn youtube_links_stay_on_this_site() {
    let other = render(r#"<a href="https://www.youtube.com/watch?v=jNQXAC9IVRw">zoo</a>"#);
    assert_eq!(
        other, r#"<a href="/watch?v=jNQXAC9IVRw">zoo</a>"#,
        "no seek on another video"
    );
    let short = render(r#"<a href="https://youtu.be/jNQXAC9IVRw?t=1m5s">zoo</a>"#);
    assert_eq!(short, r#"<a href="/watch?v=jNQXAC9IVRw&amp;t=65">zoo</a>"#);
    let channel = render(r#"<a href="https://www.youtube.com/@SomeChannel">@SomeChannel</a>"#);
    assert_eq!(channel, r#"<a href="/@SomeChannel">@SomeChannel</a>"#);
    let playlist = render(r#"<a href="https://www.youtube.com/playlist?list=PLx">list</a>"#);
    assert_eq!(playlist, r#"<a href="/playlist?list=PLx">list</a>"#);
}

#[test]
fn other_links_open_safely_in_a_new_tab() {
    let html = render(
        r#"<a href="https://example.com/a?b=1&amp;c=2" target="_blank" rel="noreferrer">shop</a>"#,
    );
    assert_eq!(
        html,
        r#"<a href="https://example.com/a?b=1&amp;c=2" target="_blank" rel="noopener noreferrer nofollow">shop</a>"#
    );
}

#[test]
fn unsafe_links_become_text() {
    assert_eq!(render(r#"<a href="javascript:alert(1)">x</a>"#), "x");
    assert_eq!(render(r#"<a href="data:text/html,hi">y</a>"#), "y");
    assert_eq!(render("<a>no href</a>"), "no href");
}

#[test]
fn hostile_markup_stays_inert() {
    let html = render(r#"<script>alert(1)</script><img src=x onerror=y>hi"#);
    assert_eq!(html, "alert(1)hi");
    let html = render(r#"<a href="https://x.example/&quot;onmouseover=&quot;y">t</a>"#);
    assert!(
        html.contains(r#"href="https://x.example/&quot;onmouseover=&quot;y""#),
        "{html}"
    );
    assert_eq!(render("a < b"), "a &lt; b", "a stray < stays text");
}

#[test]
fn bare_timestamps_in_text_become_seek_links() {
    let html = rich_markup(
        "intro 0:00, verse 1:05 and 1:02:03; not 12:345 or 3:61 or 10:00:00:00",
        VIDEO,
        None,
    )
    .into_string();
    assert!(
        html.contains(r#"data-seek="0" data-seek-video="dQw4w9WgXcQ">0:00</a>"#),
        "{html}"
    );
    assert!(html.contains(r#"data-seek="65""#));
    assert!(html.contains(r#"data-seek="3723""#));
    assert!(!html.contains("12:345</a>"));
    assert!(!html.contains("3:61</a>"));
    assert!(!html.contains("10:00:00:00</a>"));
}

#[test]
fn timestamps_past_the_end_stay_text() {
    let html = rich_markup("at 59:00 and 2:00", VIDEO, Some(600)).into_string();
    assert!(!html.contains("data-seek=\"3540\""));
    assert!(html.contains("data-seek=\"120\""));
}

#[test]
fn plain_text_keeps_words_and_breaks() {
    assert_eq!(
        plain_text(r#"a<br><a href="https://e.x">link</a> &amp; b"#),
        "a\nlink & b"
    );
}

/// fix-channel-links: `/channel/`, `/c/` and `/user/` are Piped JSON routes
/// on this site; a channel id link goes to the web channel page, a legacy
/// name link (no web page) opens on YouTube in a new tab.
#[test]
fn channel_links_never_open_the_json_api() {
    let id = render(
        r#"<a href="https://www.youtube.com/channel/UC01234567890123456789AB/videos">x</a>"#,
    );
    assert_eq!(
        id,
        r#"<a href="/ui/channel/UC01234567890123456789AB">x</a>"#
    );
    for url in [
        "https://www.youtube.com/c/SomeName",
        "https://www.youtube.com/user/SomeName",
        "https://www.youtube.com/channel/not-an-id",
    ] {
        let html = render(&format!(r#"<a href="{url}">x</a>"#));
        assert_eq!(
            html,
            format!(r#"<a href="{url}" target="_blank" rel="noopener noreferrer nofollow">x</a>"#)
        );
    }
}

#[test]
fn youtube_paths_that_name_another_host_stay_external() {
    for url in [
        "https://www.youtube.com//evil.example/login",
        r"https://www.youtube.com/\evil.example/login",
        "https://youtube.com?next=x",
    ] {
        let html = render(&format!(r#"<a href="{url}">x</a>"#));
        assert_eq!(
            html,
            format!(r#"<a href="{url}" target="_blank" rel="noopener noreferrer nofollow">x</a>"#)
        );
    }
    let page = render(r#"<a href="https://www.youtube.com/@SomeChannel/videos">x</a>"#);
    assert_eq!(page, r#"<a href="/@SomeChannel/videos">x</a>"#);
}
