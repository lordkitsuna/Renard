//! Tests for the watch history repository (require a test database).

use std::time::Duration;

use crate::TestDb;

/// Upserts, ordering, paging, clamping, deletion and the per-user switch
/// round-trip without SQL errors.
#[tokio::test]
#[ignore = "requires test database"]
async fn watch_history_round_trip() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let alice = db
        .create_user("alice", "hash", true)
        .await
        .expect("create alice succeeds");
    let bob = db
        .create_user("bob", "hash", false)
        .await
        .expect("create bob succeeds");

    // One row per video, newest watched_at first.
    db.record_watch(
        alice.id,
        "aBcDeFgHiJk",
        10,
        Some(100),
        Some("A title"),
        Some("An uploader"),
        Some("/channel/a"),
        Some("https://example.com/a.png"),
    )
    .await
    .expect("record a succeeds");
    std::thread::sleep(Duration::from_millis(5));
    db.record_watch(
        alice.id,
        "kLmNoPqRsTu",
        -5,
        Some(120),
        None,
        None,
        None,
        None,
    )
    .await
    .expect("record b succeeds");
    std::thread::sleep(Duration::from_millis(5));
    db.record_watch(
        alice.id,
        "xYzAbCdEfGh",
        500,
        Some(60),
        None,
        None,
        None,
        None,
    )
    .await
    .expect("record c succeeds");

    let all = db
        .list_history(alice.id, 10, None)
        .await
        .expect("list succeeds");
    assert_eq!(all.len(), 3, "one row per video");
    assert_eq!(all[0].video_id, "xYzAbCdEfGh", "newest watch first");
    assert_eq!(all[1].video_id, "kLmNoPqRsTu");
    assert_eq!(all[2].video_id, "aBcDeFgHiJk");
    assert_eq!(all[0].position_seconds, 60, "position clamps to duration");
    assert_eq!(all[1].position_seconds, 0, "negative position clamps to 0");
    assert_eq!(all[2].title.as_deref(), Some("A title"));

    let page = db
        .list_history(alice.id, 2, None)
        .await
        .expect("page succeeds");
    assert_eq!(page.len(), 2, "limit caps the page");
    let before = page[1].watched_at;
    let older = db
        .list_history(alice.id, 10, Some((before, None)))
        .await
        .expect("paged list succeeds");
    assert_eq!(older.len(), 1, "before excludes the newer rows");
    assert_eq!(older[0].video_id, "aBcDeFgHiJk");

    // Upsert keeps one row and refreshes position and metadata.
    db.record_watch(
        alice.id,
        "aBcDeFgHiJk",
        42,
        None,
        Some("New title"),
        None,
        None,
        None,
    )
    .await
    .expect("re-record succeeds");
    let again = db
        .list_history(alice.id, 10, None)
        .await
        .expect("list succeeds");
    assert_eq!(again.len(), 3, "upsert does not duplicate");
    let updated = again
        .iter()
        .find(|row| row.video_id == "aBcDeFgHiJk")
        .expect("the row still exists");
    assert_eq!(updated.position_seconds, 42, "latest watch wins");
    assert_eq!(
        updated.title.as_deref(),
        Some("New title"),
        "new metadata wins"
    );
    assert_eq!(updated.duration, Some(100), "old metadata is kept");

    // Deleting one row, twice, and the whole history.
    let removed = db
        .delete_watch(alice.id, "kLmNoPqRsTu")
        .await
        .expect("delete succeeds");
    assert!(removed, "the row was removed");
    let gone = db
        .get_watch(alice.id, "kLmNoPqRsTu")
        .await
        .expect("get succeeds");
    assert!(gone.is_none(), "the row is gone");
    let absent = db
        .delete_watch(alice.id, "kLmNoPqRsTu")
        .await
        .expect("second delete succeeds");
    assert!(!absent, "deleting twice reports no row");

    // The per-user switch defaults to enabled and toggles.
    let user = db
        .user_by_username("alice")
        .await
        .expect("user lookup succeeds")
        .expect("alice exists");
    assert!(user.history_enabled, "history defaults to enabled");
    db.set_history_enabled(alice.id, false)
        .await
        .expect("switch off succeeds");
    let user = db
        .user_by_username("alice")
        .await
        .expect("user lookup succeeds")
        .expect("alice exists");
    assert!(!user.history_enabled, "history is switched off");
    db.set_history_enabled(alice.id, true)
        .await
        .expect("switch on succeeds");

    // Users never see each other's watches.
    let other = db
        .list_history(bob.id, 10, None)
        .await
        .expect("bob list succeeds");
    assert!(other.is_empty(), "bob has no watches");

    // Deleting the user removes their rows via the foreign key.
    let carol = db
        .create_user("carol", "hash", false)
        .await
        .expect("create carol succeeds");
    db.record_watch(carol.id, "aBcDeFgHiJk", 1, None, None, None, None, None)
        .await
        .expect("carol record succeeds");
    let deleted = db.delete_user(carol.id).await.expect("delete succeeds");
    assert!(deleted, "the user was removed");
    let gone = db
        .list_history(carol.id, 10, None)
        .await
        .expect("carol list succeeds");
    assert!(gone.is_empty(), "cascade removed the rows");

    test_db.drop_schema().await;
}

/// The "hide watched" lookup answers only for the ids it is asked about,
/// and only the user's own watches.
#[tokio::test]
#[ignore = "requires test database"]
async fn watched_video_ids_answers_only_for_the_ids_asked() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let alice = db
        .create_user("alice", "hash", true)
        .await
        .expect("create alice succeeds");
    let bob = db
        .create_user("bob", "hash", true)
        .await
        .expect("create bob succeeds");
    for id in ["aBcDeFgHiJk", "kLmNoPqRsTu"] {
        db.record_watch(alice.id, id, 10, Some(100), None, None, None, None)
            .await
            .expect("record succeeds");
    }
    db.record_watch(bob.id, "xYzAbCdEfGh", 10, Some(100), None, None, None, None)
        .await
        .expect("record succeeds");
    let asked = [
        "aBcDeFgHiJk".to_owned(),
        "xYzAbCdEfGh".to_owned(),
        "nOtWaTcHeD1".to_owned(),
    ];
    let watched = db
        .watched_video_ids(alice.id, &asked)
        .await
        .expect("lookup succeeds");
    assert_eq!(
        watched.into_iter().collect::<Vec<_>>(),
        vec!["aBcDeFgHiJk".to_owned()],
        "only alice's watch among the asked ids (not her other one, not bob's)"
    );
    assert!(
        db.watched_video_ids(alice.id, &[])
            .await
            .expect("an empty lookup succeeds")
            .is_empty(),
        "no ids asked, none answered"
    );
}

/// Paging walks every row once even when several share one millisecond:
/// the cursor's video id breaks the tie.
#[tokio::test]
#[ignore = "requires test database"]
async fn history_pages_do_not_skip_rows_of_one_millisecond() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let alice = db
        .create_user("alice", "hash", true)
        .await
        .expect("create alice succeeds");
    let ids = ["aaaaaaaaaaa", "bbbbbbbbbbb", "ccccccccccc", "ddddddddddd"];
    for id in ids {
        db.record_watch(alice.id, id, 10, Some(100), None, None, None, None)
            .await
            .expect("record succeeds");
    }
    // All four in one millisecond, at different microseconds.
    sqlx::query(
        "UPDATE watch_history SET watched_at = \
             '2026-12-30 10:00:00.123'::timestamptz \
             + (ascii(video_id) - 97) * interval '1 microsecond' \
         WHERE user_id = $1",
    )
    .bind(alice.id)
    .execute(db.pool())
    .await
    .expect("set the times");
    let mut seen = Vec::new();
    let mut cursor: Option<(time::OffsetDateTime, String)> = None;
    for _ in 0..10 {
        let page = db
            .list_history(
                alice.id,
                3,
                cursor.as_ref().map(|(at, id)| (*at, Some(id.as_str()))),
            )
            .await
            .expect("page succeeds");
        let Some(last) = page.last() else {
            break;
        };
        cursor = Some((last.watched_at, last.video_id.clone()));
        seen.extend(page.iter().map(|row| row.video_id.clone()));
    }
    assert_eq!(
        seen,
        ids.to_vec(),
        "every row once, in id order inside the millisecond"
    );
}
