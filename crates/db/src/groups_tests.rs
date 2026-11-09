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
