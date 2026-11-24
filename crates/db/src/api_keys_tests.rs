//! Database tests for the api_keys table: create and lookup by hash, the
//! once-per-minute touch, revocation with owner isolation, the per-user
//! count, and the cascade when the user is deleted.

use super::*;
use crate::TestDb;

/// A user to own keys.
async fn user(db: &Db, name: &str) -> uuid::Uuid {
    db.create_user(name, "hash", false)
        .await
        .expect("user created")
        .id
}

#[tokio::test]
#[ignore = "requires test database"]
async fn create_api_key_and_lookup_by_hash() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let owner = user(db, "alice").await;

    let key = db
        .create_api_key(owner, "ltsync", b"hash-a", "rpk_a1b2")
        .await
        .expect("key created");
    assert_eq!(key.user_id, owner);
    assert_eq!(key.name, "ltsync");
    assert_eq!(key.prefix, "rpk_a1b2");
    assert!(key.last_used_at.is_none(), "a fresh key was never used");

    let (found_user, found) = db
        .api_key_user_by_hash(b"hash-a")
        .await
        .expect("lookup succeeds")
        .expect("the key is found by its hash");
    assert_eq!(found.id, key.id, "lookup finds the same row");
    assert_eq!(found_user.username, "alice", "lookup resolves the owner");
    assert!(
        db.api_key_user_by_hash(b"nope")
            .await
            .expect("lookup succeeds")
            .is_none()
    );

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn key_hash_is_unique() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let owner = user(db, "alice").await;

    db.create_api_key(owner, "one", b"same", "rpk_0000")
        .await
        .expect("first key created");
    let second = db.create_api_key(owner, "two", b"same", "rpk_0000").await;
    assert!(second.is_err(), "the same hash cannot be stored twice");

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn touch_api_key_stamps_then_throttles() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let owner = user(db, "alice").await;
    let key = db
        .create_api_key(owner, "k", b"hash-a", "rpk_a1b2")
        .await
        .expect("key created");

    db.touch_api_key(key.id)
        .await
        .expect("first touch succeeds");
    let stamped = db
        .api_key_user_by_hash(b"hash-a")
        .await
        .expect("lookup succeeds")
        .expect("the key is found")
        .1;
    let first = stamped.last_used_at.expect("the touch stamped the key");

    db.touch_api_key(key.id)
        .await
        .expect("second touch succeeds");
    let again = db
        .api_key_user_by_hash(b"hash-a")
        .await
        .expect("lookup succeeds")
        .expect("the key is found")
        .1;
    assert_eq!(
        again.last_used_at,
        Some(first),
        "a touch within the minute does not rewrite the stamp"
    );

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn delete_api_key_is_owner_only() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let alice = user(db, "alice").await;
    let bob = user(db, "bob").await;
    let alice_key = db
        .create_api_key(alice, "alice key", b"hash-a", "rpk_a1b2")
        .await
        .expect("alice's key created");

    let revoked = db
        .delete_api_key(bob, alice_key.id)
        .await
        .expect("delete call succeeds");
    assert!(!revoked, "another user cannot revoke the key");
    assert!(
        db.api_key_user_by_hash(b"hash-a")
            .await
            .expect("lookup succeeds")
            .is_some(),
        "the key survives the failed revoke"
    );

    let revoked = db
        .delete_api_key(alice, alice_key.id)
        .await
        .expect("delete call succeeds");
    assert!(revoked, "the owner can revoke the key");
    assert!(
        db.api_key_user_by_hash(b"hash-a")
            .await
            .expect("lookup succeeds")
            .is_none(),
        "the revoked key is gone"
    );
    let again = db
        .delete_api_key(alice, alice_key.id)
        .await
        .expect("delete succeeds");
    assert!(!again, "revoking twice reports the second as absent");

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn list_and_count_are_per_user() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let alice = user(db, "alice").await;
    let bob = user(db, "bob").await;
    db.create_api_key(alice, "one", b"hash-a", "rpk_a1b2")
        .await
        .expect("key created");
    db.create_api_key(alice, "two", b"hash-b", "rpk_a1b3")
        .await
        .expect("key created");
    db.create_api_key(bob, "three", b"hash-c", "rpk_a1b4")
        .await
        .expect("key created");

    let alice_keys = db.list_api_keys(alice).await.expect("list succeeds");
    assert_eq!(alice_keys.len(), 2, "alice sees only her two keys");
    assert_eq!(db.count_api_keys(alice).await.expect("count succeeds"), 2);
    assert_eq!(db.count_api_keys(bob).await.expect("count succeeds"), 1);
    assert!(
        alice_keys.iter().all(|key| key.user_id == alice),
        "no foreign rows leak into the list"
    );

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn keys_cascade_when_user_is_deleted() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let alice = user(db, "alice").await;
    db.create_api_key(alice, "one", b"hash-a", "rpk_a1b2")
        .await
        .expect("key created");

    let deleted = db.delete_user(alice).await.expect("user deleted");
    assert!(deleted, "the user was deleted");
    assert!(
        db.api_key_user_by_hash(b"hash-a")
            .await
            .expect("lookup succeeds")
            .is_none(),
        "the key is gone with its owner"
    );
    assert_eq!(db.count_api_keys(alice).await.expect("count succeeds"), 0);

    test_db.drop_schema().await;
}
