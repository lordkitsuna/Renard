//! Database tests for the twitch_sessions table: store and read back,
//! replacement, deletion, the user cascade, and the envelope: no plaintext
//! token bytes in the row, no opening under another key or in another
//! user's row. Token values are fakes.

use super::*;
use crate::TestDb;
use crate::token_crypto;

fn key() -> TokenKey {
    TokenKey::derive(
        "test-instance-secret",
        token_crypto::TWITCH_SESSION_KEY_DOMAIN,
    )
}

async fn user(db: &Db, name: &str) -> Uuid {
    db.create_user(name, "hash", false)
        .await
        .expect("user created")
        .id
}

const TOKEN: &str = "fakeauthtoken0123456789abcdefg";

#[tokio::test]
#[ignore = "requires test database"]
async fn store_read_replace_and_remove() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let alice = user(db, "alice").await;
    assert_eq!(db.twitch_session(alice).await.expect("status"), None);

    let stored = db
        .upsert_twitch_session(&key(), alice, TOKEN, "alice_tv")
        .await
        .expect("stored");
    assert_eq!(stored.login, "alice_tv");
    let token = db
        .twitch_session_token(&key(), alice)
        .await
        .expect("read")
        .expect("present");
    assert_eq!(token.expose(), TOKEN);
    assert!(
        !format!("{token:?}").contains(TOKEN),
        "Debug never shows the token"
    );

    db.upsert_twitch_session(&key(), alice, "otherfaketoken9876543210zyxwvu", "alice2")
        .await
        .expect("replaced");
    let status = db
        .twitch_session(alice)
        .await
        .expect("status")
        .expect("row");
    assert_eq!(status.login, "alice2");

    db.delete_twitch_session(alice).await.expect("deleted");
    db.delete_twitch_session(alice).await.expect("idempotent");
    assert_eq!(db.twitch_session(alice).await.expect("status"), None);
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn the_row_holds_no_plaintext_and_opens_only_for_its_owner() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let alice = user(db, "alice").await;
    let bob = user(db, "bob").await;
    db.upsert_twitch_session(&key(), alice, TOKEN, "alice_tv")
        .await
        .expect("stored");
    let blob: Vec<u8> =
        sqlx::query_scalar("SELECT token_blob FROM twitch_sessions WHERE user_id = $1")
            .bind(alice)
            .fetch_one(db.pool())
            .await
            .expect("blob");
    assert!(
        !blob
            .windows(TOKEN.len())
            .any(|window| window == TOKEN.as_bytes()),
        "no plaintext in the row"
    );
    let other = TokenKey::derive("another-secret", token_crypto::TWITCH_SESSION_KEY_DOMAIN);
    assert!(matches!(
        db.twitch_session_token(&other, alice).await,
        Err(DbError::SecretSeal)
    ));
    // Alice's blob moved into Bob's row does not open.
    db.upsert_twitch_session(&key(), bob, "bobfaketoken000000000000000000", "bob_tv")
        .await
        .expect("stored");
    sqlx::query("UPDATE twitch_sessions SET token_blob = $1 WHERE user_id = $2")
        .bind(&blob)
        .bind(bob)
        .execute(db.pool())
        .await
        .expect("moved");
    assert!(matches!(
        db.twitch_session_token(&key(), bob).await,
        Err(DbError::SecretSeal)
    ));
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn the_row_goes_with_the_user() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let alice = user(db, "alice").await;
    db.upsert_twitch_session(&key(), alice, TOKEN, "alice_tv")
        .await
        .expect("stored");
    sqlx::query("DELETE FROM users WHERE id = $1")
        .bind(alice)
        .execute(db.pool())
        .await
        .expect("user deleted");
    let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM twitch_sessions")
        .fetch_one(db.pool())
        .await
        .expect("count");
    assert_eq!(rows, 0);
    test_db.drop_schema().await;
}
