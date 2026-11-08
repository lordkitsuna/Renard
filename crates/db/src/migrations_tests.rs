//! Migration tests (require a test database).

use crate::TestDb;

#[tokio::test]
#[ignore = "requires test database"]
async fn migrate_twice_is_idempotent() {
    let test_db = TestDb::new().await;
    let db = test_db.db();

    db.migrate().await.expect("re-migrating succeeds");

    test_db.drop_schema().await;
}
