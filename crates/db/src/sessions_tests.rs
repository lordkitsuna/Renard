//! Tests for the sessions repository (require a test database).

use crate::TestDb;

#[tokio::test]
#[ignore = "requires test database"]
async fn session_roundtrip() {
    let test_db = TestDb::new().await;
    let db = test_db.db();

    let user = db
        .create_user("alice", "hash", false)
        .await
        .expect("create succeeds");
    db.create_session(user.id, b"hash-a", 3600)
        .await
        .expect("session created");

    let found = db.session_user(b"hash-a").await.expect("lookup succeeds");
    let Some((found_user, session)) = found else {
        panic!("the live session is returned");
    };
    assert_eq!(found_user.id, user.id, "the session belongs to the user");
    assert!(
        session.expires_at > session.created_at,
        "the session has a future expiry"
    );

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn expired_session_is_not_returned() {
    let test_db = TestDb::new().await;
    let db = test_db.db();

    let user = db
        .create_user("alice", "hash", false)
        .await
        .expect("create succeeds");
    db.create_session(user.id, b"hash-a", -1)
        .await
        .expect("expired session created");

    let found = db.session_user(b"hash-a").await.expect("lookup succeeds");
    assert!(found.is_none(), "an expired session is not returned");

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn delete_session_revokes() {
    let test_db = TestDb::new().await;
    let db = test_db.db();

    let user = db
        .create_user("alice", "hash", false)
        .await
        .expect("create succeeds");
    db.create_session(user.id, b"hash-a", 3600)
        .await
        .expect("session created");

    assert!(
        db.delete_session(b"hash-a").await.expect("delete succeeds"),
        "the first delete removes the session"
    );
    assert!(
        !db.delete_session(b"hash-a").await.expect("delete succeeds"),
        "the second delete removes nothing"
    );

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn delete_user_sessions_removes_only_that_users() {
    let test_db = TestDb::new().await;
    let db = test_db.db();

    let alice = db
        .create_user("alice", "hash", false)
        .await
        .expect("create succeeds");
    let bob = db
        .create_user("bob", "hash", false)
        .await
        .expect("create succeeds");
    db.create_session(alice.id, b"hash-a", 3600)
        .await
        .expect("session created");
    db.create_session(bob.id, b"hash-b", 3600)
        .await
        .expect("session created");

    let removed = db
        .delete_user_sessions(alice.id)
        .await
        .expect("delete succeeds");
    assert_eq!(removed, 1, "only alice's session is removed");
    assert!(
        db.session_user(b"hash-a")
            .await
            .expect("lookup succeeds")
            .is_none(),
        "alice's session is gone"
    );
    assert!(
        db.session_user(b"hash-b")
            .await
            .expect("lookup succeeds")
            .is_some(),
        "bob's session survives"
    );

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn delete_expired_sessions_removes_only_expired() {
    let test_db = TestDb::new().await;
    let db = test_db.db();

    let user = db
        .create_user("alice", "hash", false)
        .await
        .expect("create succeeds");
    db.create_session(user.id, b"hash-expired", -1)
        .await
        .expect("expired session created");
    db.create_session(user.id, b"hash-live", 3600)
        .await
        .expect("live session created");

    let removed = db.delete_expired_sessions().await.expect("delete succeeds");
    assert_eq!(removed, 1, "only the expired session is removed");
    assert!(
        db.session_user(b"hash-expired")
            .await
            .expect("lookup succeeds")
            .is_none(),
        "the expired session is gone"
    );
    assert!(
        db.session_user(b"hash-live")
            .await
            .expect("lookup succeeds")
            .is_some(),
        "the live session survives"
    );

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn session_cap_removes_oldest_beyond_cap() {
    use crate::sessions::MAX_USER_SESSIONS;

    let test_db = TestDb::new().await;
    let db = test_db.db();

    let user = db
        .create_user("alice", "hash", false)
        .await
        .expect("create succeeds");
    for n in 0..=MAX_USER_SESSIONS {
        db.create_session(user.id, format!("hash-{n}").as_bytes(), 3600)
            .await
            .expect("session created");
    }
    // Backdate the first session so it is unambiguously the oldest.
    sqlx::query(
        "UPDATE sessions SET created_at = now() - make_interval(secs => 86400) \
         WHERE token_hash = 'hash-0'",
    )
    .execute(db.pool())
    .await
    .expect("backdate succeeds");

    let removed = db
        .delete_user_sessions_beyond_cap(user.id)
        .await
        .expect("cap delete succeeds");
    assert_eq!(removed, 1, "only the session beyond the cap is removed");
    assert!(
        db.session_user(b"hash-0")
            .await
            .expect("lookup succeeds")
            .is_none(),
        "the oldest session is gone"
    );
    let count = sqlx::query_scalar::<_, i64>("SELECT count(*) FROM sessions")
        .fetch_one(db.pool())
        .await
        .expect("count succeeds");
    assert_eq!(
        count, MAX_USER_SESSIONS,
        "exactly the cap of sessions remains"
    );

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn session_cap_below_cap_removes_nothing() {
    let test_db = TestDb::new().await;
    let db = test_db.db();

    let user = db
        .create_user("alice", "hash", false)
        .await
        .expect("create succeeds");
    db.create_session(user.id, b"hash-a", 3600)
        .await
        .expect("session created");

    let removed = db
        .delete_user_sessions_beyond_cap(user.id)
        .await
        .expect("cap delete succeeds");
    assert_eq!(removed, 0, "a session within the cap is kept");
    assert!(
        db.session_user(b"hash-a")
            .await
            .expect("lookup succeeds")
            .is_some(),
        "the session survives the cap check"
    );

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn deleting_a_user_cascades_its_sessions() {
    let test_db = TestDb::new().await;
    let db = test_db.db();

    let user = db
        .create_user("alice", "hash", false)
        .await
        .expect("create succeeds");
    db.create_session(user.id, b"hash-a", 3600)
        .await
        .expect("session created");

    sqlx::query("DELETE FROM users WHERE id = $1")
        .bind(user.id)
        .execute(db.pool())
        .await
        .expect("raw delete succeeds");

    assert!(
        db.session_user(b"hash-a")
            .await
            .expect("lookup succeeds")
            .is_none(),
        "the session is cascade-deleted with its user"
    );

    test_db.drop_schema().await;
}
