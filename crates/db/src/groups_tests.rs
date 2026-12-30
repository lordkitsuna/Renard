//! Tests for the subscription-group repository (require a test database).

use uuid::Uuid;

use crate::TestDb;

#[tokio::test]
#[ignore = "requires test database"]
async fn group_round_trip() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let user = db
        .create_user("alice", "hash", true)
        .await
        .expect("create succeeds");

    let group_id = Uuid::new_v4();
    db.create_group(user.id, group_id, "News")
        .await
        .expect("create group succeeds");

    let listed = db
        .list_groups_with_channels(user.id)
        .await
        .expect("list succeeds");
    assert_eq!(listed.len(), 1, "one group is stored");
    assert_eq!(listed[0].id, group_id, "the group id round-trips");
    assert_eq!(listed[0].title, "News", "the title round-trips");
    assert!(
        listed[0].channel_ids.is_empty(),
        "a fresh group has no channels"
    );

    db.rename_group(user.id, group_id, "Sports")
        .await
        .expect("rename succeeds");
    let renamed = db
        .get_group(user.id, group_id)
        .await
        .expect("get succeeds")
        .expect("the group exists");
    assert_eq!(renamed.title, "Sports", "the rename is stored");

    db.subscribe(user.id, "youtube", "UC01234567890123456789AB")
        .await
        .expect("subscribe succeeds");
    db.add_group_channel(user.id, group_id, "youtube", "UC01234567890123456789AB")
        .await
        .expect("add channel succeeds");
    db.add_group_channel(user.id, group_id, "youtube", "UC01234567890123456789AB")
        .await
        .expect("duplicate add is a no-op");

    let channels = db
        .group_channels(user.id, group_id)
        .await
        .expect("list channels succeeds");
    assert_eq!(channels.len(), 1, "the duplicate is not stored twice");

    db.remove_group_channel(user.id, group_id, "youtube", "UC01234567890123456789AB")
        .await
        .expect("remove channel succeeds");
    let channels = db
        .group_channels(user.id, group_id)
        .await
        .expect("list channels succeeds");
    assert!(channels.is_empty(), "the channel is removed");

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn unsubscribe_cascades_channel_out_of_groups() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let user = db
        .create_user("bob", "hash", true)
        .await
        .expect("create succeeds");

    let group_id = Uuid::new_v4();
    db.create_group(user.id, group_id, "News")
        .await
        .expect("create group succeeds");
    db.subscribe(user.id, "youtube", "UC01234567890123456789AB")
        .await
        .expect("subscribe succeeds");
    db.add_group_channel(user.id, group_id, "youtube", "UC01234567890123456789AB")
        .await
        .expect("add channel succeeds");

    db.unsubscribe(user.id, "youtube", "UC01234567890123456789AB")
        .await
        .expect("unsubscribe succeeds");

    let channels = db
        .group_channels(user.id, group_id)
        .await
        .expect("list channels succeeds");
    assert!(
        channels.is_empty(),
        "unsubscribing removes the channel from its groups"
    );

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn user_delete_cascades_groups() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let user = db
        .create_user("carol", "hash", true)
        .await
        .expect("create succeeds");

    let group_id = Uuid::new_v4();
    db.create_group(user.id, group_id, "News")
        .await
        .expect("create group succeeds");
    db.subscribe(user.id, "youtube", "UC01234567890123456789AB")
        .await
        .expect("subscribe succeeds");
    db.add_group_channel(user.id, group_id, "youtube", "UC01234567890123456789AB")
        .await
        .expect("add channel succeeds");

    db.delete_user(user.id).await.expect("delete user succeeds");

    let listed = db
        .list_groups_with_channels(user.id)
        .await
        .expect("list succeeds");
    assert!(listed.is_empty(), "deleting the user removes their groups");

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn group_ownership_isolation() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let owner = db
        .create_user("owner", "hash", true)
        .await
        .expect("create owner succeeds");
    let other = db
        .create_user("other", "hash", true)
        .await
        .expect("create other succeeds");

    let group_id = Uuid::new_v4();
    db.create_group(owner.id, group_id, "Mine")
        .await
        .expect("create group succeeds");

    let listed = db
        .list_groups_with_channels(other.id)
        .await
        .expect("list succeeds");
    assert!(listed.is_empty(), "another user's groups are not listed");

    let fetched = db
        .get_group(other.id, group_id)
        .await
        .expect("get succeeds");
    assert!(fetched.is_none(), "another user's group cannot be fetched");

    test_db.drop_schema().await;
}

/// sec-accounts: a channel cannot be linked into another user's group, even
/// by a caller that skipped the ownership check.
#[tokio::test]
#[ignore = "requires test database"]
async fn add_group_channel_ignores_foreign_group() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let owner = db
        .create_user("owner", "hash", false)
        .await
        .expect("create owner succeeds");
    let other = db
        .create_user("other", "hash", false)
        .await
        .expect("create other succeeds");
    let channel = "UC01234567890123456789AB";
    db.subscribe(other.id, "youtube", channel)
        .await
        .expect("subscribe succeeds");
    let group_id = Uuid::new_v4();
    db.create_group(owner.id, group_id, "Mine")
        .await
        .expect("create group succeeds");

    db.add_group_channel(other.id, group_id, "youtube", channel)
        .await
        .expect("a foreign group is a no-op, not an error");

    for user in [owner.id, other.id] {
        let channels = db
            .group_channels(user, group_id)
            .await
            .expect("list channels succeeds");
        assert!(
            channels.is_empty(),
            "nothing was linked into another user's group: {channels:?}"
        );
    }
    db.subscribe(owner.id, "youtube", channel)
        .await
        .expect("subscribe succeeds");
    db.add_group_channel(owner.id, group_id, "youtube", channel)
        .await
        .expect("add channel succeeds");
    let channels = db
        .group_channels(owner.id, group_id)
        .await
        .expect("list channels succeeds");
    assert_eq!(
        channels,
        [channel],
        "the owner can still link the same channel"
    );

    test_db.drop_schema().await;
}

/// Each listed group carries its own members, and only its owner's.
#[tokio::test]
#[ignore = "requires test database"]
async fn listed_groups_carry_their_own_channels() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let owner = db
        .create_user("owner", "hash", false)
        .await
        .expect("create owner succeeds");
    let other = db
        .create_user("other", "hash", false)
        .await
        .expect("create other succeeds");
    let channels = [
        "UCaaaaaaaaaaaaaaaaaaaaaa",
        "UCbbbbbbbbbbbbbbbbbbbbbb",
        "UCcccccccccccccccccccccc",
    ];
    for user in [owner.id, other.id] {
        for channel in channels {
            db.subscribe(user, "youtube", channel)
                .await
                .expect("subscribe succeeds");
        }
    }
    let (news, music, empty, foreign) = (
        Uuid::new_v4(),
        Uuid::new_v4(),
        Uuid::new_v4(),
        Uuid::new_v4(),
    );
    for (group, title) in [(news, "News"), (music, "Music"), (empty, "Empty")] {
        db.create_group(owner.id, group, title)
            .await
            .expect("create group succeeds");
    }
    db.create_group(other.id, foreign, "Theirs")
        .await
        .expect("create group succeeds");
    for (user, group, channel) in [
        (owner.id, news, channels[0]),
        (owner.id, news, channels[1]),
        (owner.id, music, channels[2]),
        (other.id, foreign, channels[0]),
    ] {
        db.add_group_channel(user, group, "youtube", channel)
            .await
            .expect("add channel succeeds");
    }

    let listed = db
        .list_groups_with_channels(owner.id)
        .await
        .expect("list succeeds");
    let mut found: Vec<(String, Vec<String>)> = listed
        .into_iter()
        .map(|group| {
            let mut ids = group.channel_ids;
            ids.sort();
            (group.title, ids)
        })
        .collect();
    found.sort();
    let titles: Vec<&str> = found.iter().map(|(title, _)| title.as_str()).collect();
    assert_eq!(titles, ["Empty", "Music", "News"], "the owner's groups");
    assert!(found[0].1.is_empty(), "the empty group has no members");
    assert_eq!(found[1].1, [channels[2]], "music has its one member");
    assert_eq!(found[2].1, [channels[0], channels[1]], "news has its two");

    test_db.drop_schema().await;
}

/// decisions-c: the cascade from subscriptions has its index, and the two
/// indexes that repeated a primary key are gone.
#[tokio::test]
#[ignore = "requires test database"]
async fn the_index_cleanup_migration_ran() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let names: Vec<String> = sqlx::query_scalar(
        "SELECT indexname::text FROM pg_indexes WHERE schemaname = current_schema()",
    )
    .fetch_all(db.pool())
    .await
    .expect("index names read");
    assert!(
        names
            .iter()
            .any(|name| name == "subscription_group_channels_subscription_idx"),
        "the cascade index exists: {names:?}"
    );
    for dropped in [
        "subscriptions_user_service_idx",
        "playlist_videos_playlist_id_idx",
    ] {
        assert!(
            !names.iter().any(|name| name == dropped),
            "{dropped} is dropped"
        );
    }
}
