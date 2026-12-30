//! The per-request session memo (decisions-d), against the test database.

use std::cell::RefCell;

use db::TestDb;

use super::{LOOKUPS, forget, session_user};

#[tokio::test]
#[ignore = "requires test database"]
async fn a_request_looks_a_session_up_once() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let user = db
        .create_user("alice", "hash", false)
        .await
        .expect("create succeeds");
    db.create_session(user.id, b"memo-hash", 3600)
        .await
        .expect("session created");

    let (first, second, after_forget) = LOOKUPS
        .scope(RefCell::new(Vec::new()), async {
            let first = session_user(db, b"memo-hash")
                .await
                .expect("lookup succeeds");
            // Gone from the database, still answered from the memo.
            db.delete_session(b"memo-hash")
                .await
                .expect("delete succeeds");
            let second = session_user(db, b"memo-hash")
                .await
                .expect("lookup succeeds");
            forget();
            let after_forget = session_user(db, b"memo-hash")
                .await
                .expect("lookup succeeds");
            (first, second, after_forget)
        })
        .await;
    assert!(first.is_some(), "the first lookup finds the session");
    assert_eq!(
        second.map(|(found, _)| found.id),
        Some(user.id),
        "the second lookup of the request is answered from memory"
    );
    assert!(
        after_forget.is_none(),
        "after forget() the database is asked again"
    );

    db.create_session(user.id, b"outside", 3600)
        .await
        .expect("session created");
    session_user(db, b"outside")
        .await
        .expect("lookup succeeds")
        .expect("found outside a request");
    db.delete_session(b"outside")
        .await
        .expect("delete succeeds");
    assert!(
        session_user(db, b"outside")
            .await
            .expect("lookup succeeds")
            .is_none(),
        "outside a request nothing is remembered"
    );
    test_db.drop_schema().await;
}
