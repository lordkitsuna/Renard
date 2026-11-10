//! Tests for the LibreTube v1 playlist repository (require a test database).

use crate::TestDb;
use crate::V1Video;

fn video(id: &str) -> V1Video {
    V1Video {
        video_id: id.to_string(),
        title: None,
        thumbnail_url: None,
        duration: None,
        upload_date: None,
        uploader_channel_id: None,
        uploader_name: None,
        uploader_avatar: None,
        uploader_verified: false,
    }
}

#[tokio::test]
#[ignore = "requires test database"]
async fn v1_playlist_round_trip() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let user = db
        .create_user("alice", "hash", true)
        .await
        .expect("create succeeds");
    let other = db
        .create_user("bob", "hash", true)
        .await
        .expect("create succeeds");

    let id = db
        .create_playlist_v1(
            user.id,
            "Watchlist",
            "my list",
            Some("https://img/thumb.jpg"),
        )
        .await
        .expect("create succeeds");
    let got = db
        .get_playlist_v1(user.id, id)
        .await
        .expect("get succeeds")
        .expect("the playlist exists");
    assert_eq!(got.id, id, "the id round-trips");
    assert_eq!(got.name, "Watchlist", "the name round-trips");
    assert_eq!(got.description, "my list", "the description round-trips");
    assert_eq!(
        got.thumbnail_url.as_deref(),
        Some("https://img/thumb.jpg"),
        "the thumbnail round-trips"
    );
    assert_eq!(got.video_count, 0, "a fresh playlist has no videos");

    let listed = db.list_playlists_v1(user.id).await.expect("list succeeds");
    assert_eq!(listed.len(), 1, "the playlist is listed");
    assert_eq!(listed[0].id, id, "the listed id round-trips");

    std::thread::sleep(std::time::Duration::from_millis(5));
    let newer = db
        .create_playlist_v1(user.id, "Newer", "", None)
        .await
        .expect("create succeeds");
    let listed = db.list_playlists_v1(user.id).await.expect("list succeeds");
    assert_eq!(
        listed.first().map(|p| p.id),
        Some(id),
        "the older playlist comes first, same order as list_playlists"
    );
    assert_eq!(
        listed.get(1).map(|p| p.id),
        Some(newer),
        "the newer playlist follows"
    );

    assert!(
        db.update_playlist_v1(user.id, id, "Renamed", "updated", None)
            .await
            .expect("update succeeds"),
        "the update is stored"
    );
    let updated = db
        .get_playlist_v1(user.id, id)
        .await
        .expect("get succeeds")
        .expect("the playlist exists");
    assert_eq!(updated.name, "Renamed", "the rename is stored");
    assert_eq!(updated.description, "updated", "the description is stored");
    assert_eq!(updated.thumbnail_url, None, "an absent thumbnail clears it");

    assert!(
        !db.update_playlist_v1(other.id, id, "Nope", "nope", None)
            .await
            .expect("update succeeds"),
        "someone else's playlist cannot be updated"
    );
    assert!(
        db.get_playlist_v1(other.id, id)
            .await
            .expect("get succeeds")
            .is_none(),
        "someone else's playlist is hidden"
    );
}

#[tokio::test]
#[ignore = "requires test database"]
async fn v1_playlist_thumbnail_falls_back_to_first_video() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let user = db
        .create_user("alice", "hash", true)
        .await
        .expect("create succeeds");

    let id = db
        .create_playlist_v1(user.id, "NoThumb", "", None)
        .await
        .expect("create succeeds");
    let mut first = video("first");
    first.thumbnail_url = Some("https://img/video1.jpg".to_string());
    db.append_playlist_videos_v1(id, &[first])
        .await
        .expect("append succeeds");

    let got = db
        .get_playlist_v1(user.id, id)
        .await
        .expect("get succeeds")
        .expect("the playlist exists");
    assert_eq!(
        got.thumbnail_url.as_deref(),
        Some("https://img/video1.jpg"),
        "the first video's thumbnail is used when the playlist has none"
    );
    let listed = db.list_playlists_v1(user.id).await.expect("list succeeds");
    assert_eq!(
        listed[0].thumbnail_url.as_deref(),
        Some("https://img/video1.jpg"),
        "the fallback applies in the listing too"
    );

    assert!(
        db.update_playlist_v1(user.id, id, "NoThumb", "", Some("https://img/explicit.jpg"))
            .await
            .expect("update succeeds"),
        "the update is stored"
    );
    let updated = db
        .get_playlist_v1(user.id, id)
        .await
        .expect("get succeeds")
        .expect("the playlist exists");
    assert_eq!(
        updated.thumbnail_url.as_deref(),
        Some("https://img/explicit.jpg"),
        "the explicit thumbnail wins over the first video's"
    );
}

#[tokio::test]
#[ignore = "requires test database"]
async fn v1_playlist_append_and_list_keep_order_and_extras() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let user = db
        .create_user("alice", "hash", true)
        .await
        .expect("create succeeds");

    let id = db
        .create_playlist_v1(user.id, "Extras", "", None)
        .await
        .expect("create succeeds");

    let mut first = video("aaa");
    first.title = Some("First".to_string());
    first.thumbnail_url = Some("https://img/a.jpg".to_string());
    first.duration = Some(1000);
    first.upload_date = Some(1_700_000_000_000);
    first.uploader_channel_id = Some("UCa".to_string());
    first.uploader_name = Some("Chan A".to_string());
    first.uploader_avatar = Some("https://img/chanA.jpg".to_string());
    first.uploader_verified = true;
    let second = video("bbb");
    let third = video("ccc");

    db.append_playlist_videos_v1(id, &[first.clone(), second])
        .await
        .expect("first append succeeds");
    db.append_playlist_videos_v1(id, &[third])
        .await
        .expect("second append succeeds");

    let listed = db.list_playlist_videos_v1(id).await.expect("list succeeds");
    assert_eq!(listed.len(), 3, "all three videos are stored");
    assert_eq!(
        listed
            .iter()
            .map(|v| v.video_id.as_str())
            .collect::<Vec<_>>(),
        ["aaa", "bbb", "ccc"],
        "the videos keep the append order"
    );
    assert_eq!(
        listed[0].title.as_deref(),
        Some("First"),
        "the title round-trips"
    );
    assert_eq!(
        listed[0].thumbnail_url.as_deref(),
        Some("https://img/a.jpg"),
        "the thumbnail round-trips"
    );
    assert_eq!(listed[0].duration, Some(1000), "the duration round-trips");
    assert_eq!(
        listed[0].upload_date,
        Some(1_700_000_000_000),
        "the upload date round-trips"
    );
    assert_eq!(
        listed[0].uploader_channel_id.as_deref(),
        Some("UCa"),
        "the uploader channel id round-trips"
    );
    assert_eq!(
        listed[0].uploader_name.as_deref(),
        Some("Chan A"),
        "the uploader name round-trips"
    );
    assert_eq!(
        listed[0].uploader_avatar.as_deref(),
        Some("https://img/chanA.jpg"),
        "the uploader avatar round-trips"
    );
    assert!(listed[0].uploader_verified, "the verified flag round-trips");
    assert!(
        listed[1].title.is_none()
            && listed[1].thumbnail_url.is_none()
            && listed[1].duration.is_none()
            && listed[1].upload_date.is_none()
            && listed[1].uploader_channel_id.is_none()
            && listed[1].uploader_name.is_none()
            && listed[1].uploader_avatar.is_none()
            && !listed[1].uploader_verified,
        "absent extras stay absent"
    );

    db.append_playlist_videos_v1(id, &[video("aaa")])
        .await
        .expect("duplicate append succeeds");
    let listed = db.list_playlist_videos_v1(id).await.expect("list succeeds");
    assert_eq!(listed.len(), 4, "a duplicate video id is allowed");
    let got = db
        .get_playlist_v1(user.id, id)
        .await
        .expect("get succeeds")
        .expect("the playlist exists");
    assert_eq!(got.video_count, 4, "the video count is correct");
}

#[tokio::test]
#[ignore = "requires test database"]
async fn v1_playlist_remove_first_occurrence() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let user = db
        .create_user("alice", "hash", true)
        .await
        .expect("create succeeds");

    let id = db
        .create_playlist_v1(user.id, "Dupes", "", None)
        .await
        .expect("create succeeds");
    db.append_playlist_videos_v1(id, &[video("a"), video("b"), video("a")])
        .await
        .expect("append succeeds");

    assert!(
        db.remove_playlist_video_by_id_v1(id, "a")
            .await
            .expect("remove succeeds"),
        "the duplicated id is removed"
    );
    let listed = db.list_playlist_videos_v1(id).await.expect("list succeeds");
    assert_eq!(
        listed
            .iter()
            .map(|v| v.video_id.as_str())
            .collect::<Vec<_>>(),
        ["b", "a"],
        "only the first occurrence was removed"
    );
    let positions = db.list_playlist_videos(id).await.expect("list succeeds");
    assert_eq!(
        positions.iter().map(|v| v.position).collect::<Vec<_>>(),
        [0, 1],
        "the positions stay dense"
    );

    assert!(
        !db.remove_playlist_video_by_id_v1(id, "zzz")
            .await
            .expect("remove succeeds"),
        "an absent video id is not removed"
    );
}

#[tokio::test]
#[ignore = "requires test database"]
async fn v1_playlist_append_empty_is_noop() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let user = db
        .create_user("alice", "hash", true)
        .await
        .expect("create succeeds");

    let id = db
        .create_playlist_v1(user.id, "Empty", "", None)
        .await
        .expect("create succeeds");
    db.append_playlist_videos_v1(id, &[])
        .await
        .expect("append succeeds");
    let listed = db.list_playlist_videos_v1(id).await.expect("list succeeds");
    assert!(listed.is_empty(), "appending nothing stores nothing");
    let got = db
        .get_playlist_v1(user.id, id)
        .await
        .expect("get succeeds")
        .expect("the playlist exists");
    assert_eq!(got.video_count, 0, "the video count stays zero");
}

#[tokio::test]
#[ignore = "requires test database"]
async fn v1_playlist_delete_cascades_videos() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let user = db
        .create_user("alice", "hash", true)
        .await
        .expect("create succeeds");

    let id = db
        .create_playlist_v1(user.id, "Doomed", "", None)
        .await
        .expect("create succeeds");
    db.append_playlist_videos_v1(id, &[video("a"), video("b")])
        .await
        .expect("append succeeds");

    db.delete_playlist(user.id, id)
        .await
        .expect("delete succeeds");
    let listed = db.list_playlist_videos_v1(id).await.expect("list succeeds");
    assert!(
        listed.is_empty(),
        "deleting the playlist removes its videos"
    );
}

/// Two appends to the same playlist, started at the same time, both succeed
/// and the videos land on distinct positions.
#[tokio::test]
#[ignore = "requires test database"]
async fn concurrent_playlist_appends_both_succeed() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let user = db
        .create_user("alice", "hash", true)
        .await
        .expect("create succeeds");
    let id = db
        .create_playlist_v1(user.id, "Shared", "", None)
        .await
        .expect("create succeeds");

    let first = [video("aBcDeFgHiJk")];
    let second = [video("kLmNoPqRsTu")];
    let (left, right) = tokio::join!(
        db.append_playlist_videos_v1(id, &first),
        db.append_playlist_videos_v1(id, &second),
    );
    assert!(left.is_ok(), "the first append succeeds");
    assert!(right.is_ok(), "the concurrent append succeeds");

    let got = db
        .get_playlist_v1(user.id, id)
        .await
        .expect("get succeeds")
        .expect("the playlist exists");
    assert_eq!(got.video_count, 2, "both videos are stored");
    let listed = db.list_playlist_videos_v1(id).await.expect("list succeeds");
    let mut ids: Vec<_> = listed.iter().map(|video| video.video_id.as_str()).collect();
    ids.sort_unstable();
    assert_eq!(
        ids,
        ["aBcDeFgHiJk", "kLmNoPqRsTu"],
        "the two distinct videos are on distinct positions"
    );
}
