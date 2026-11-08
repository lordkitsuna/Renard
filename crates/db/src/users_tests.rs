//! Tests for the users repository (require a test database).

use crate::DbError;
use crate::TestDb;

#[tokio::test]
#[ignore = "requires test database"]
async fn create_user_and_lookup() {
    let test_db = TestDb::new().await;
    let db = test_db.db();

    let user = db
        .create_user("alice", "hash", true)
        .await
        .expect("create succeeds");
    assert_eq!(user.username, "alice", "username is stored as given");
    assert_eq!(user.password_hash, "hash", "fake hash is stored as given");
    assert!(user.is_admin, "admin flag is stored as given");
    assert!(user.history_enabled, "history is on by default");

    let found = db.user_by_username("ALICE").await.expect("lookup succeeds");
    let found = found.expect("the user exists");
    assert_eq!(found.id, user.id, "lookup is case-insensitive");

    let missing = db.user_by_username("bob").await.expect("lookup succeeds");
    assert!(missing.is_none(), "unknown username is not found");

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn duplicate_username_is_rejected_case_insensitively() {
    let test_db = TestDb::new().await;
    let db = test_db.db();

    db.create_user("Alice", "hash", false)
        .await
        .expect("first user is created");
    let result = db.create_user("alice", "other", false).await;
    assert!(
        matches!(result, Err(DbError::UsernameTaken)),
        "a duplicate username in different case is rejected"
    );

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn user_count_counts() {
    let test_db = TestDb::new().await;
    let db = test_db.db();

    db.create_user("alice", "hash", false)
        .await
        .expect("create succeeds");
    db.create_user("bob", "hash", false)
        .await
        .expect("create succeeds");
    let count = db.user_count().await.expect("count succeeds");
    assert_eq!(count, 2, "two registered users");

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn set_history_enabled_toggles() {
    let test_db = TestDb::new().await;
    let db = test_db.db();

    let user = db
        .create_user("alice", "hash", false)
        .await
        .expect("create succeeds");
    assert!(user.history_enabled, "history is on by default");

    db.set_history_enabled(user.id, false)
        .await
        .expect("toggle succeeds");
    let updated = db
        .user_by_username("alice")
        .await
        .expect("lookup succeeds")
        .expect("the user exists");
    assert!(!updated.history_enabled, "history is off after toggling");

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn delete_user_removes_user_and_sessions() {
    let test_db = TestDb::new().await;
    let db = test_db.db();

    let user = db
        .create_user("alice", "hash", false)
        .await
        .expect("create succeeds");
    let hash = [7u8; 32];
    db.create_session(user.id, &hash, 3_600)
        .await
        .expect("session create succeeds");
    let session = db
        .session_user(&hash)
        .await
        .expect("session lookup succeeds");
    assert!(session.is_some(), "the session exists before deletion");

    let deleted = db.delete_user(user.id).await.expect("delete succeeds");
    assert!(deleted, "an existing user is deleted");

    let user = db.user_by_username("alice").await.expect("lookup succeeds");
    assert!(user.is_none(), "the user is gone");
    let session = db
        .session_user(&hash)
        .await
        .expect("session lookup succeeds");
    assert!(session.is_none(), "the session is gone with its user");

    test_db.drop_schema().await;
}
