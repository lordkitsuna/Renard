//! Database tests for the twitch_accounts table: upsert and lookup, the
//! one-row-per-user replacement, token rotation, deletion, the user
//! cascade, and — the point of the envelope storage — the absence of any
//! plaintext token bytes in the stored columns.

use time::OffsetDateTime;

use super::*;
use crate::TestDb;
use crate::token_crypto;

/// The instance key the tests seal and open envelopes with.
fn key() -> token_crypto::TokenKey {
    token_crypto::TokenKey::derive("test-instance-secret", token_crypto::TOKEN_KEY_DOMAIN)
}

/// A user to own the link.
async fn user(db: &Db, name: &str) -> uuid::Uuid {
    db.create_user(name, "hash", false)
        .await
        .expect("user created")
        .id
}

/// Link input with recognisable token values.
fn input<'a>(access: &'a str, refresh: Option<&'a str>) -> TwitchAccountInput<'a> {
    TwitchAccountInput {
        twitch_user_id: "99001122",
        login: "linker",
        display_name: "Linker",
        scopes: "user:write:chat",
        access_token: access,
        refresh_token: refresh,
        expires_at: OffsetDateTime::now_utc() + time::Duration::hours(6),
    }
}

#[tokio::test]
#[ignore = "requires test database"]
async fn upsert_then_fetch_account_without_tokens() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let alice = user(db, "alice").await;

    let account = db
        .upsert_twitch_account(&key(), alice, &input("access-abc", Some("refresh-xyz")))
        .await
        .expect("account stored");
    assert_eq!(account.user_id, alice);
    assert_eq!(account.twitch_user_id, "99001122");
    assert_eq!(account.login, "linker");
    assert_eq!(account.display_name, "Linker");
    assert_eq!(account.scopes, "user:write:chat");

    let fetched = db
        .twitch_account(alice)
        .await
        .expect("lookup succeeds")
        .expect("the account is found");
    assert_eq!(fetched.login, "linker");
    assert!(
        db.twitch_account(uuid::Uuid::new_v4())
            .await
            .expect("lookup succeeds")
            .is_none(),
        "an unknown user has no linked account"
    );

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn credential_opens_the_envelopes() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let alice = user(db, "alice").await;
    db.upsert_twitch_account(&key(), alice, &input("access-abc", Some("refresh-xyz")))
        .await
        .expect("account stored");

    let credential = db
        .twitch_credential(&key(), alice)
        .await
        .expect("lookup succeeds")
        .expect("the credential is found");
    assert_eq!(
        credential.access_token, "access-abc",
        "the access token opens"
    );
    assert_eq!(
        credential.refresh_token.as_deref(),
        Some("refresh-xyz"),
        "the refresh token opens"
    );

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn stored_columns_hold_no_plaintext_tokens() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let alice = user(db, "alice").await;
    db.upsert_twitch_account(
        &key(),
        alice,
        &input("super-access-secret", Some("super-refresh-secret")),
    )
    .await
    .expect("account stored");

    let row: (Vec<u8>, Option<Vec<u8>>) = sqlx::query_as(
        "SELECT access_token_blob, refresh_token_blob FROM twitch_accounts WHERE user_id = $1",
    )
    .bind(alice)
    .fetch_one(&db.pool)
    .await
    .expect("the row reads");
    for blob in [row.0.as_slice(), row.1.as_deref().unwrap_or_default()] {
        for needle in [
            b"super-access-secret".as_slice(),
            b"super-refresh-secret".as_slice(),
        ] {
            assert!(
                !blob.windows(needle.len()).any(|window| window == needle),
                "the stored envelope contains no plaintext token bytes"
            );
        }
    }

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn a_credential_read_with_the_wrong_key_fails() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let alice = user(db, "alice").await;
    db.upsert_twitch_account(&key(), alice, &input("access-abc", None))
        .await
        .expect("account stored");

    let other =
        token_crypto::TokenKey::derive("other-instance-secret", token_crypto::TOKEN_KEY_DOMAIN);
    let opened = db.twitch_credential(&other, alice).await;
    match opened {
        Err(DbError::SecretSeal) => {}
        Err(error) => panic!("a seal failure was expected, got {error}"),
        Ok(_) => panic!("the wrong key must not open the envelope"),
    }

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn upsert_replaces_the_previous_account() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let alice = user(db, "alice").await;
    db.upsert_twitch_account(&key(), alice, &input("access-old", Some("refresh-old")))
        .await
        .expect("first link stored");
    let second = TwitchAccountInput {
        twitch_user_id: "55",
        login: "someone-else",
        display_name: "Someone Else",
        scopes: "user:write:chat",
        access_token: "access-new",
        refresh_token: None,
        expires_at: OffsetDateTime::now_utc(),
    };
    db.upsert_twitch_account(&key(), alice, &second)
        .await
        .expect("second link stored");

    let credential = db
        .twitch_credential(&key(), alice)
        .await
        .expect("lookup succeeds")
        .expect("one row remains");
    assert_eq!(
        credential.account.login, "someone-else",
        "the row was replaced"
    );
    assert_eq!(credential.access_token, "access-new");
    assert!(
        credential.refresh_token.is_none(),
        "the new link has no refresh token"
    );

    let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM twitch_accounts")
        .fetch_one(&db.pool)
        .await
        .expect("the count reads");
    assert_eq!(rows, 1, "exactly one linked account per user");

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn token_rotation_updates_only_the_tokens() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let alice = user(db, "alice").await;
    db.upsert_twitch_account(&key(), alice, &input("access-abc", Some("refresh-xyz")))
        .await
        .expect("account stored");

    // Postgres timestamptz is microsecond-precise; start from a
    // truncated time so the round-trip is exact.
    let now = OffsetDateTime::now_utc();
    let new_expiry = now
        .replace_nanosecond(now.nanosecond() / 1_000 * 1_000)
        .expect("a valid nanosecond")
        + time::Duration::hours(3);
    db.update_twitch_tokens(
        &key(),
        alice,
        "access-rotated",
        Some("refresh-rotated"),
        new_expiry,
    )
    .await
    .expect("tokens rotated");

    let credential = db
        .twitch_credential(&key(), alice)
        .await
        .expect("lookup succeeds")
        .expect("the credential is found");
    assert_eq!(credential.access_token, "access-rotated");
    assert_eq!(
        credential.refresh_token.as_deref(),
        Some("refresh-rotated"),
        "the rotated refresh token opens"
    );
    assert_eq!(
        credential.account.login, "linker",
        "the profile fields survived"
    );
    assert_eq!(
        credential.account.expires_at, new_expiry,
        "the expiry moved"
    );

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn delete_unlinks_and_is_idempotent() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let alice = user(db, "alice").await;
    db.upsert_twitch_account(&key(), alice, &input("access-abc", None))
        .await
        .expect("account stored");

    db.delete_twitch_account(alice)
        .await
        .expect("unlink succeeds");
    assert!(
        db.twitch_account(alice)
            .await
            .expect("lookup succeeds")
            .is_none(),
        "the account is gone"
    );
    db.delete_twitch_account(alice)
        .await
        .expect("unlinking again is a no-op");

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn accounts_cascade_when_user_is_deleted() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let alice = user(db, "alice").await;
    db.upsert_twitch_account(&key(), alice, &input("access-abc", Some("refresh-xyz")))
        .await
        .expect("account stored");

    let deleted = db.delete_user(alice).await.expect("user deleted");
    assert!(deleted, "the user was deleted");
    assert!(
        db.twitch_account(alice)
            .await
            .expect("lookup succeeds")
            .is_none(),
        "the linked account is gone with its owner"
    );

    test_db.drop_schema().await;
}
