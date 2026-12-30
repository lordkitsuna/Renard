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

#[tokio::test]
#[ignore = "requires test database"]
async fn a_device_session_renews_itself_on_use() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let user = db
        .create_user("alice", "hash", false)
        .await
        .expect("create succeeds");
    db.create_device_session(user.id, b"phone", "Pixel", 86_400)
        .await
        .expect("device session created");
    db.create_session(user.id, b"web", 86_400)
        .await
        .expect("session created");
    sqlx::query("UPDATE sessions SET expires_at = now() + make_interval(secs => 60)")
        .execute(db.pool())
        .await
        .expect("both nearly expire");

    for hash in [b"phone".as_slice(), b"web".as_slice()] {
        db.session_user(hash)
            .await
            .expect("lookup succeeds")
            .expect("still valid");
    }
    for session in db.list_sessions(user.id).await.expect("list succeeds") {
        let left = (session.expires_at - time::OffsetDateTime::now_utc()).whole_seconds();
        if session.device_name.is_some() {
            assert!(left > 80_000, "the device session was renewed: {left} s");
        } else {
            assert!(left <= 60, "other sessions keep their expiry: {left} s");
        }
    }
    test_db.drop_schema().await;
}

/// decisions-d: a lookup writes `last_used_at` at most once a minute.
#[tokio::test]
#[ignore = "requires test database"]
async fn last_used_is_refreshed_at_most_once_a_minute() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let user = db
        .create_user("alice", "hash", false)
        .await
        .expect("create succeeds");
    db.create_session(user.id, b"web", 3600)
        .await
        .expect("session created");
    let stamp = || async {
        sqlx::query_scalar::<_, time::OffsetDateTime>(
            "SELECT last_used_at FROM sessions WHERE token_hash = 'web'",
        )
        .fetch_one(db.pool())
        .await
        .expect("the stamp reads")
    };

    // Thirty seconds ago: a use within the minute writes nothing.
    sqlx::query("UPDATE sessions SET last_used_at = now() - interval '30 seconds'")
        .execute(db.pool())
        .await
        .expect("backdate succeeds");
    let before = stamp().await;
    db.session_user(b"web")
        .await
        .expect("lookup succeeds")
        .expect("still valid");
    assert_eq!(stamp().await, before, "a recent stamp is not rewritten");

    // Two minutes ago: the use is stamped.
    sqlx::query("UPDATE sessions SET last_used_at = now() - interval '2 minutes'")
        .execute(db.pool())
        .await
        .expect("backdate succeeds");
    let before = stamp().await;
    db.session_user(b"web")
        .await
        .expect("lookup succeeds")
        .expect("still valid");
    let after = stamp().await;
    assert!(
        after - before >= time::Duration::seconds(110),
        "an old stamp is refreshed: {before} -> {after}"
    );
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn sessions_are_listed_and_deleted_per_user() {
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
    let phone = db
        .create_device_session(alice.id, b"phone", "Pixel", 3600)
        .await
        .expect("device session created");
    db.create_session(alice.id, b"expired", -1)
        .await
        .expect("expired session created");

    let listed = db.list_sessions(alice.id).await.expect("list succeeds");
    assert_eq!(listed.len(), 1, "expired sessions are not listed");
    assert_eq!(listed[0].device_name.as_deref(), Some("Pixel"));
    assert!(
        !db.delete_user_session(bob.id, phone.id)
            .await
            .expect("delete succeeds"),
        "another user cannot delete it"
    );
    assert!(
        db.delete_user_session(alice.id, phone.id)
            .await
            .expect("delete succeeds"),
        "its owner can"
    );
    assert!(
        db.session_user(b"phone")
            .await
            .expect("lookup succeeds")
            .is_none(),
        "the token stops working"
    );
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn the_session_cap_keeps_an_old_session_in_use() {
    use crate::sessions::MAX_USER_SESSIONS;

    let test_db = TestDb::new().await;
    let db = test_db.db();
    let user = db
        .create_user("alice", "hash", false)
        .await
        .expect("create succeeds");
    db.create_device_session(user.id, b"phone", "Pixel", 3600)
        .await
        .expect("device session created");
    for n in 0..MAX_USER_SESSIONS {
        db.create_session(user.id, format!("hash-{n}").as_bytes(), 3600)
            .await
            .expect("session created");
    }
    // decisions-d: a use refreshes `last_used_at` at most once a minute, so
    // every session is made two minutes older first (keeping their order),
    // as a phone used again later would be.
    sqlx::query("UPDATE sessions SET last_used_at = last_used_at - interval '2 minutes'")
        .execute(db.pool())
        .await
        .expect("backdate succeeds");
    // Using the phone makes it the most recent, though it is the oldest.
    db.session_user(b"phone")
        .await
        .expect("lookup succeeds")
        .expect("still signed in");

    db.delete_user_sessions_beyond_cap(user.id)
        .await
        .expect("cap delete succeeds");
    let kept = db.session_user(b"phone").await.expect("lookup succeeds");
    assert!(kept.is_some(), "the phone stays signed in");
    let dropped = db.session_user(b"hash-0").await.expect("lookup succeeds");
    assert!(dropped.is_none(), "the longest unused one is removed");
    test_db.drop_schema().await;
}
