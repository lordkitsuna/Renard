use super::*;

const GID: &str = "0b6f1c2e-3d4a-4b5c-8d9e-0f1a2b3c4d5e";

fn group(title: &str, channels: &[&str]) -> GroupView {
    GroupView {
        id: Uuid::parse_str(GID).unwrap(),
        title: title.to_owned(),
        channel_ids: channels.iter().map(|c| (*c).to_owned()).collect(),
    }
}

fn row(id: &str, name: &str, service: &str) -> SubscriptionRow {
    SubscriptionRow {
        channel_id: id.to_owned(),
        service: service.to_owned(),
        name: name.to_owned(),
        avatar_url: None,
        verified: false,
        handle: None,
        gone: false,
        live: false,
    }
}

#[test]
fn a_group_narrows_the_ids() {
    let ids = vec!["UCa".to_owned(), "UCb".to_owned(), "UCc".to_owned()];
    let chosen = group("G", &["UCc", "UCa", "UCzz"]);
    assert_eq!(
        restrict_to_group(ids.clone(), Some(&chosen)),
        ["UCa", "UCc"]
    );
    assert_eq!(restrict_to_group(ids.clone(), None), ids);
}

#[test]
fn no_groups_no_chooser() {
    assert_eq!(
        feed_group_bar(&[], false, &FeedFilters::default()).into_string(),
        ""
    );
}

#[test]
fn the_chooser_marks_the_group_and_keeps_the_other_options() {
    let filters = FeedFilters {
        hide_watched: true,
        subscription_group: Some(Uuid::parse_str(GID).unwrap()),
        ..FeedFilters::default()
    };
    let html = feed_group_bar(&[group("Music <3", &[])], true, &filters).into_string();
    assert!(
        html.contains(&format!(
            r#"class="active" href="/ui/feed?group=channel&amp;hide_watched=1&amp;sgroup={GID}""#
        )),
        "{html}"
    );
    assert!(html.contains("Music &lt;3"));
    assert!(html.contains(r#"href="/ui/feed?group=channel&amp;hide_watched=1">All channels"#));
    assert!(html.contains(r#"href="/ui/subscriptions/groups""#));
}

#[test]
fn the_groups_page_lists_and_creates() {
    let html = groups_body(&[group("News", &["UCa"])], "tok", None).into_string();
    assert!(html.contains(&format!(r#"href="/ui/subscriptions/groups/{GID}""#)));
    assert!(html.contains("1 channel"));
    assert!(html.contains(r#"action="/ui/subscriptions/groups""#));
    assert!(html.contains(r#"value="tok""#));
    let empty = groups_body(&[], "tok", None).into_string();
    assert!(empty.contains("No groups yet."));
}

#[test]
fn the_group_page_checks_members_and_lists_youtube_only() {
    let rows = vec![
        row("UCb", "Beta", "youtube"),
        row("UCa", "alpha", "youtube"),
        row("123", "Streamer", "twitch"),
    ];
    let html = group_body(&group("News", &["UCb"]), &rows, "tok", None).into_string();
    assert!(html.contains(r#"value="UCb" checked"#), "{html}");
    assert!(html.contains(r#"name="c" value="UCa">"#), "{html}");
    assert!(
        !html.contains("Streamer"),
        "Twitch follows are not in groups"
    );
    assert!(
        html.find("alpha").unwrap() < html.find("Beta").unwrap(),
        "sorted by name"
    );
    assert!(html.contains(&format!(r#"href="/ui/feed?sgroup={GID}""#)));
    assert!(html.contains(&format!(
        r#"action="/ui/subscriptions/groups/{GID}/delete""#
    )));
    assert!(html.contains(r#"name="confirm""#));
}
