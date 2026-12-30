//! Database tests for the feed_tokens table: set and look up by hash, a new
//! token replaces the old, owner isolation, removal, and the cascade when
//! the user is deleted.

use super::*;
use crate::TestDb;

/// A user to own a feed token.
async fn user(db: &Db, name: &str) -> Uuid {
    db.create_user(name, "hash", false)
        .await
        .expect("user created")
        .id
}

#[tokio::test]
#[ignore = "requires test database"]
async fn set_and_look_up_a_feed_token() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let alice = user(db, "alice").await;

    assert!(
        db.feed_token_created(alice)
            .await
            .expect("lookup succeeds")
            .is_none(),
        "no token before one is made"
    );
    let created = db
        .set_feed_token(alice, b"hash-a")
        .await
        .expect("token stored");
    assert_eq!(
        db.feed_token_created(alice).await.expect("lookup succeeds"),
        Some(created),
        "the creation time is kept"
    );
    let found = db
        .feed_token_user(b"hash-a")
        .await
        .expect("lookup succeeds")
        .expect("the token is found by its hash");
    assert_eq!(found.id, alice, "the token resolves to its owner");
    assert!(
        db.feed_token_user(b"nope")
            .await
            .expect("lookup succeeds")
            .is_none(),
        "an unknown hash finds nobody"
    );

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn a_new_feed_token_replaces_the_old_one() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let alice = user(db, "alice").await;
    let bob = user(db, "bob").await;

    db.set_feed_token(alice, b"old").await.expect("stored");
    db.set_feed_token(bob, b"bobs").await.expect("stored");
    db.set_feed_token(alice, b"new").await.expect("replaced");
    assert!(
        db.feed_token_user(b"old")
            .await
            .expect("lookup succeeds")
            .is_none(),
        "the replaced token no longer works"
    );
    let found = db.feed_token_user(b"new").await.expect("lookup succeeds");
    assert_eq!(found.map(|user| user.id), Some(alice), "the new one does");
    let bobs = db.feed_token_user(b"bobs").await.expect("lookup succeeds");
    assert_eq!(
        bobs.map(|user| user.id),
        Some(bob),
        "bob's token is untouched"
    );

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn delete_feed_token_and_cascade() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let alice = user(db, "alice").await;
    let bob = user(db, "bob").await;

    db.set_feed_token(alice, b"a").await.expect("stored");
    db.set_feed_token(bob, b"b").await.expect("stored");
    assert!(
        db.delete_feed_token(alice).await.expect("delete runs"),
        "the token is removed"
    );
    assert!(
        !db.delete_feed_token(alice).await.expect("delete runs"),
        "a second delete finds nothing"
    );
    assert!(
        db.feed_token_user(b"a")
            .await
            .expect("lookup succeeds")
            .is_none(),
        "the removed token no longer works"
    );
    db.delete_user(bob).await.expect("user deleted");
    assert!(
        db.feed_token_user(b"b")
            .await
            .expect("lookup succeeds")
            .is_none(),
        "deleting the user deletes their token"
    );

    test_db.drop_schema().await;
}
