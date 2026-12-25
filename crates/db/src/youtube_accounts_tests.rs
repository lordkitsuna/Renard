//! Database tests for the youtube_accounts table: store and read back,
//! replacement clearing the test result, test recording, deletion, the
//! user cascade, the CHECK constraint, and — the point of the envelope —
//! no plaintext cookie bytes in the row and no opening under another key
//! or in another user's row. Cookie values are fakes.

use super::*;
use crate::TestDb;
use crate::token_crypto;

/// The instance key the tests seal and open envelopes with.
fn key() -> TokenKey {
    TokenKey::derive(
        "test-instance-secret",
        token_crypto::YOUTUBE_COOKIE_KEY_DOMAIN,
    )
}

async fn user(db: &Db, name: &str) -> Uuid {
    db.create_user(name, "hash", false)
        .await
        .expect("user created")
        .id
}

const COOKIE: &str = "SAPISID=fake-sapisid-value; SID=fake-sid-value";

#[tokio::test]
#[ignore = "requires test database"]
async fn store_then_read_back_the_cookie_and_status() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let alice = user(db, "alice").await;

    let account = db
        .upsert_youtube_cookie(&key(), alice, COOKIE)
        .await
        .expect("cookie stored");
    assert_eq!(account.user_id, alice);
    assert_eq!(account.last_test_at, None, "a new cookie is untested");
    assert_eq!(account.last_test_result, None);

    let status = db
        .youtube_account(alice)
        .await
        .expect("lookup succeeds")
        .expect("the account is found");
    assert_eq!(status, account);
    let cookie = db
        .youtube_cookie(&key(), alice)
        .await
        .expect("lookup succeeds")
        .expect("the cookie is found");
    assert_eq!(cookie.expose(), COOKIE);
    assert!(
        !format!("{cookie:?}").contains("fake-sid-value"),
        "Debug never shows the cookie"
    );

    let stranger = Uuid::new_v4();
    assert!(
        db.youtube_account(stranger)
            .await
            .expect("lookup")
            .is_none()
    );
    assert!(
        db.youtube_cookie(&key(), stranger)
            .await
            .expect("lookup")
            .is_none()
    );

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn tests_are_recorded_and_a_new_cookie_clears_them() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let alice = user(db, "alice").await;
    assert!(
        !db.record_youtube_cookie_test(alice, YouTubeCookieTest::Working)
            .await
            .expect("update runs"),
        "nothing to record without a stored cookie"
    );

    db.upsert_youtube_cookie(&key(), alice, COOKIE)
        .await
        .expect("cookie stored");
    for result in [
        YouTubeCookieTest::Working,
        YouTubeCookieTest::BotCheck,
        YouTubeCookieTest::Expired,
        YouTubeCookieTest::Invalid,
    ] {
        assert!(
            db.record_youtube_cookie_test(alice, result)
                .await
                .expect("update runs")
        );
        let status = db
            .youtube_account(alice)
            .await
            .expect("lookup")
            .expect("found");
        assert_eq!(status.last_test_result, Some(result));
        assert!(status.last_test_at.is_some());
    }

    let replaced = db
        .upsert_youtube_cookie(&key(), alice, "SAPISID=other-fake")
        .await
        .expect("cookie replaced");
    assert_eq!(replaced.last_test_result, None, "the old result is cleared");
    assert_eq!(replaced.last_test_at, None);
    let cookie = db
        .youtube_cookie(&key(), alice)
        .await
        .expect("lookup")
        .expect("found");
    assert_eq!(cookie.expose(), "SAPISID=other-fake");

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn the_row_holds_no_plaintext_and_opens_only_for_its_owner() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let alice = user(db, "alice").await;
    let bob = user(db, "bob").await;
    db.upsert_youtube_cookie(&key(), alice, COOKIE)
        .await
        .expect("cookie stored");
    db.upsert_youtube_cookie(&key(), bob, "SAPISID=bob-fake")
        .await
        .expect("cookie stored");

    let blob: Vec<u8> =
        sqlx::query_scalar("SELECT cookie_blob FROM youtube_accounts WHERE user_id = $1")
            .bind(alice)
            .fetch_one(&db.pool)
            .await
            .expect("the row reads");
    for needle in [b"fake-sapisid-value".as_slice(), b"SAPISID".as_slice()] {
        assert!(
            !blob.windows(needle.len()).any(|window| window == needle),
            "the stored envelope contains no plaintext cookie bytes"
        );
    }

    // Another instance key does not open it.
    let other_key = TokenKey::derive("another-secret", token_crypto::YOUTUBE_COOKIE_KEY_DOMAIN);
    assert!(matches!(
        db.youtube_cookie(&other_key, alice).await,
        Err(DbError::SecretSeal)
    ));

    // Alice's blob copied into Bob's row does not open as Bob's.
    sqlx::query("UPDATE youtube_accounts SET cookie_blob = $2 WHERE user_id = $1")
        .bind(bob)
        .bind(&blob)
        .execute(&db.pool)
        .await
        .expect("the row updates");
    assert!(
        matches!(
            db.youtube_cookie(&key(), bob).await,
            Err(DbError::SecretSeal)
        ),
        "a blob is bound to its owner"
    );

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn delete_is_idempotent_and_users_cascade() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let alice = user(db, "alice").await;
    let bob = user(db, "bob").await;
    db.upsert_youtube_cookie(&key(), alice, COOKIE)
        .await
        .expect("cookie stored");
    db.upsert_youtube_cookie(&key(), bob, COOKIE)
        .await
        .expect("cookie stored");

    db.delete_youtube_account(alice).await.expect("deleted");
    db.delete_youtube_account(alice)
        .await
        .expect("deleting again is fine");
    assert!(db.youtube_account(alice).await.expect("lookup").is_none());

    assert!(db.delete_user(bob).await.expect("user deleted"));
    let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM youtube_accounts")
        .fetch_one(&db.pool)
        .await
        .expect("count reads");
    assert_eq!(rows, 0, "the cookie goes with its user");

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn the_test_result_column_only_takes_known_values() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let alice = user(db, "alice").await;
    db.upsert_youtube_cookie(&key(), alice, COOKIE)
        .await
        .expect("cookie stored");
    let bad =
        sqlx::query("UPDATE youtube_accounts SET last_test_result = 'maybe' WHERE user_id = $1")
            .bind(alice)
            .execute(&db.pool)
            .await;
    assert!(bad.is_err(), "the CHECK constraint rejects unknown results");

    test_db.drop_schema().await;
}

#[test]
fn test_results_round_trip_through_their_stored_text() {
    for result in [
        YouTubeCookieTest::Working,
        YouTubeCookieTest::BotCheck,
        YouTubeCookieTest::Expired,
        YouTubeCookieTest::Invalid,
    ] {
        assert_eq!(
            result.as_str().parse::<YouTubeCookieTest>().ok(),
            Some(result)
        );
    }
    assert!("maybe".parse::<YouTubeCookieTest>().is_err());
}

#[tokio::test]
#[ignore = "requires test database"]
async fn a_refresh_replaces_the_cookie_but_keeps_the_save_and_the_test() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let alice = user(db, "alice").await;
    let saved = db
        .upsert_youtube_cookie(&key(), alice, COOKIE)
        .await
        .expect("cookie stored");
    assert!(
        db.record_youtube_cookie_test(alice, YouTubeCookieTest::Working)
            .await
            .expect("test recorded")
    );
    let renewed = "SAPISID=fake-sapisid-value; SID=fake-renewed-sid";
    assert!(
        db.refresh_youtube_cookie(&key(), alice, renewed)
            .await
            .expect("refresh succeeds"),
        "a stored cookie is refreshed"
    );
    let cookie = db
        .youtube_cookie(&key(), alice)
        .await
        .expect("lookup succeeds")
        .expect("the cookie is found");
    assert_eq!(cookie.expose(), renewed);
    let status = db
        .youtube_account(alice)
        .await
        .expect("lookup succeeds")
        .expect("the account is found");
    assert_eq!(status.updated_at, saved.updated_at, "the save time stays");
    assert_eq!(
        status.last_test_result,
        Some(YouTubeCookieTest::Working),
        "the test result stays"
    );
}

#[tokio::test]
#[ignore = "requires test database"]
async fn a_refresh_after_removal_writes_nothing() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let alice = user(db, "alice").await;
    assert!(
        !db.refresh_youtube_cookie(&key(), alice, COOKIE)
            .await
            .expect("refresh succeeds"),
        "nothing stored: nothing refreshed"
    );
    assert!(
        db.youtube_cookie(&key(), alice)
            .await
            .expect("lookup succeeds")
            .is_none(),
        "the refresh did not create a row"
    );
}

#[tokio::test]
#[ignore = "requires test database"]
async fn cookie_users_lists_exactly_the_users_with_a_cookie() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let alice = user(db, "alice").await;
    let bob = user(db, "bob").await;
    let _carol = user(db, "carol").await;
    db.upsert_youtube_cookie(&key(), alice, COOKIE)
        .await
        .expect("cookie stored");
    db.upsert_youtube_cookie(&key(), bob, COOKIE)
        .await
        .expect("cookie stored");
    let mut users = db.youtube_cookie_users().await.expect("listed");
    users.sort();
    let mut expected = vec![alice, bob];
    expected.sort();
    assert_eq!(users, expected);
}
