//! Database tests for the user_preferences table: nothing stored at first,
//! store and replace, per-user isolation and the user cascade.

use serde_json::json;

use super::*;
use crate::TestDb;

async fn user(db: &Db, name: &str) -> Uuid {
    db.create_user(name, "hash", false)
        .await
        .expect("user created")
        .id
}

#[tokio::test]
#[ignore = "requires test database"]
async fn store_replace_isolate_and_cascade() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let alice = user(db, "alice").await;
    let bob = user(db, "bob").await;
    assert_eq!(db.user_preferences(alice).await.expect("read"), None);

    db.set_user_preferences(alice, &json!({"theme": "dark"}))
        .await
        .expect("stored");
    db.set_user_preferences(alice, &json!({"theme": "light", "quality": 1080}))
        .await
        .expect("replaced");
    assert_eq!(
        db.user_preferences(alice).await.expect("read"),
        Some(json!({"theme": "light", "quality": 1080}))
    );
    assert_eq!(
        db.user_preferences(bob).await.expect("read"),
        None,
        "per user"
    );

    db.delete_user(alice).await.expect("user deleted");
    let rows: (i64,) = sqlx::query_as("SELECT count(*) FROM user_preferences")
        .fetch_one(&db.pool)
        .await
        .expect("count");
    assert_eq!(rows.0, 0, "the row goes with the user");
    test_db.drop_schema().await;
}
