use uuid::Uuid;

use super::*;

const ID: &str = "0b6f1c2e-3d4a-4b5c-8d9e-0f1a2b3c4d5e";

fn playlist(name: &str, count: i64) -> UserPlaylist {
    UserPlaylist {
        id: Uuid::parse_str(ID).unwrap(),
        name: name.to_owned(),
        description: String::new(),
        thumbnail: None,
        video_count: count,
    }
}

fn header() -> PublicUserPlaylist {
    PublicUserPlaylist {
        id: Uuid::parse_str(ID).unwrap(),
        name: "Mix <b>".to_owned(),
        description: "For the road".to_owned(),
        uploader: "alice".to_owned(),
        video_count: 1,
    }
}

fn video() -> UserPlaylistVideo {
    UserPlaylistVideo {
        position: 0,
        video_id: "dQw4w9WgXcQ".to_owned(),
        title: Some("A song".to_owned()),
        uploader_name: Some("Singer".to_owned()),
        uploader_url: Some("/channel/UCabc".to_owned()),
        thumbnail_url: None,
        duration: Some(212),
    }
}

#[test]
fn only_hyphenated_uuids_are_local_ids() {
    assert!(local_playlist_id(ID).is_some());
    assert!(local_playlist_id("0b6f1c2e3d4a4b5c8d9e0f1a2b3c4d5e").is_none());
    assert!(local_playlist_id("PLrAXtmErZgOeiKm4sgNOknGvNjby9efdf").is_none());
    assert!(local_playlist_id("").is_none());
}

#[test]
fn empty_list_shows_hint_and_create_form() {
    let page = list_body(&[], "csrf-token", None).into_string();
    assert!(page.contains("No playlists yet."));
    assert!(page.contains(r#"action="/ui/playlists""#));
    assert!(page.contains(r#"value="csrf-token""#));
    assert!(page.contains(r#"name="name""#));
}

#[test]
fn list_links_each_playlist_and_shows_the_notice() {
    let notice = Notice {
        ok: false,
        text: "Give the playlist a name (up to 100 characters).".to_owned(),
    };
    let page = list_body(&[playlist("Road trip", 3)], "c", Some(&notice)).into_string();
    assert!(page.contains(&format!(r#"href="/ui/playlist/{ID}""#)));
    assert!(page.contains("Road trip"));
    assert!(page.contains("3 videos"));
    assert!(page.contains(r#"class="form-error""#));
    assert!(page.contains("Give the playlist a name"));
}

#[test]
fn save_form_without_playlists_asks_for_a_name() {
    let page = save_form("c", "dQw4w9WgXcQ", &[], None).into_string();
    assert!(page.contains(r#"hx-post="/ui/playlists/add""#));
    assert!(page.contains(r#"action="/ui/playlists/add""#));
    assert!(page.contains(r#"name="new_name""#));
    assert!(page.contains(r#"value="dQw4w9WgXcQ""#));
    assert!(!page.contains("<select"));
}

#[test]
fn save_form_lists_playlists_and_escapes_names() {
    let notice = Notice {
        ok: true,
        text: "Saved.".to_owned(),
    };
    let page = save_form(
        "c",
        "dQw4w9WgXcQ",
        &[playlist("<i>x</i>", 0)],
        Some(&notice),
    )
    .into_string();
    assert!(page.contains(&format!(r#"option value="{ID}""#)));
    assert!(page.contains("&lt;i&gt;x&lt;/i&gt;"));
    assert!(!page.contains("<i>x</i>"));
    assert!(page.contains(r#"class="form-notice""#));
    assert!(page.contains(r#"href="/ui/playlists""#));
}

#[test]
fn visitors_see_videos_without_owner_forms() {
    let page = local_body(&header(), &[video()], None, None).into_string();
    assert!(page.contains("Mix &lt;b&gt;"));
    assert!(page.contains("by alice"));
    assert!(page.contains("For the road"));
    assert!(page.contains(&format!("/ui/watch?v=dQw4w9WgXcQ&amp;list={ID}")));
    assert!(page.contains("/ui/channel/UCabc"));
    assert!(!page.contains("/remove"));
    assert!(!page.contains("/edit"));
    assert!(!page.contains("/delete"));
}

#[test]
fn owners_get_edit_delete_and_remove_forms() {
    let page = local_body(&header(), &[video()], Some("tok"), None).into_string();
    assert!(page.contains(&format!(r#"action="/ui/playlist/{ID}/edit""#)));
    assert!(page.contains(&format!(r#"action="/ui/playlist/{ID}/delete""#)));
    assert!(page.contains(&format!(r#"action="/ui/playlist/{ID}/remove""#)));
    assert!(page.contains(r#"name="confirm""#));
    assert!(page.contains(r#"name="position" value="0""#));
    assert!(page.contains(r#"value="tok""#));
}

#[test]
fn empty_local_playlist_shows_a_hint() {
    let page = local_body(&header(), &[], Some("tok"), None).into_string();
    assert!(page.contains("No videos yet."));
}

#[test]
fn a_playlist_with_videos_offers_play_all() {
    let page = local_body(&header(), &[video()], None, None).into_string();
    assert!(
        page.contains("Play all")
            && page.contains(&format!(r#"href="/ui/watch?v=dQw4w9WgXcQ&amp;list={ID}""#)),
        "Play all starts the first video in the playlist: {page}"
    );
    let empty = local_body(&header(), &[], None, None).into_string();
    assert!(!empty.contains("Play all"), "nothing to play: {empty}");
}
