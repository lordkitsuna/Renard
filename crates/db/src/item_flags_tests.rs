//! Database tests for item_flags: unknown at first, partial answers keep
//! what they don't know, later answers win, per service.

use super::*;
use crate::TestDb;

fn ids(list: &[&str]) -> Vec<String> {
    list.iter().map(|id| (*id).to_owned()).collect()
}

#[tokio::test]
#[ignore = "requires test database"]
async fn record_merge_and_read() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    assert!(
        db.item_flags("youtube", &ids(&["aaa", "bbb"]))
            .await
            .expect("read")
            .is_empty()
    );
    assert!(
        db.item_flags("youtube", &[])
            .await
            .expect("read")
            .is_empty()
    );

    let members = ItemFlags {
        members_only: Some(true),
        age_restricted: None,
    };
    db.record_item_flags("youtube", "aaa", members)
        .await
        .expect("recorded");
    let age = ItemFlags {
        members_only: None,
        age_restricted: Some(true),
    };
    db.record_item_flags("youtube", "aaa", age)
        .await
        .expect("merged");
    let playable = ItemFlags {
        members_only: Some(false),
        age_restricted: Some(false),
    };
    db.record_item_flags("youtube", "bbb", playable)
        .await
        .expect("recorded");

    let flags = db
        .item_flags("youtube", &ids(&["aaa", "bbb", "ccc"]))
        .await
        .expect("read");
    assert_eq!(
        flags.get("aaa"),
        Some(&ItemFlags {
            members_only: Some(true),
            age_restricted: Some(true),
        }),
        "a partial answer keeps the other flag"
    );
    assert_eq!(flags.get("bbb"), Some(&playable));
    assert_eq!(flags.get("ccc"), None, "unknown videos are absent");

    db.record_item_flags("youtube", "aaa", playable)
        .await
        .expect("replaced");
    let flags = db
        .item_flags("youtube", &ids(&["aaa"]))
        .await
        .expect("read");
    assert_eq!(flags.get("aaa"), Some(&playable), "a later answer wins");
    assert!(
        db.item_flags("twitch", &ids(&["aaa"]))
            .await
            .expect("read")
            .is_empty(),
        "per service"
    );
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn listing_badges_fill_only_unknown_flags() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let played = ItemFlags {
        members_only: Some(false),
        age_restricted: Some(false),
    };
    db.record_item_flags("youtube", "played", played)
        .await
        .expect("recorded");
    let age_only = ItemFlags {
        members_only: None,
        age_restricted: Some(true),
    };
    db.record_item_flags("youtube", "aged", age_only)
        .await
        .expect("recorded");
    db.mark_members_only_if_unknown("youtube", &ids(&["played", "aged", "fresh"]))
        .await
        .expect("marked");
    db.mark_members_only_if_unknown("youtube", &[])
        .await
        .expect("nothing to mark");

    let flags = db
        .item_flags("youtube", &ids(&["played", "aged", "fresh"]))
        .await
        .expect("read");
    assert_eq!(flags.get("played"), Some(&played), "a player answer wins");
    assert_eq!(
        flags.get("aged"),
        Some(&ItemFlags {
            members_only: Some(true),
            age_restricted: Some(true),
        }),
        "an unknown flag is filled, the other kept"
    );
    assert_eq!(
        flags.get("fresh"),
        Some(&ItemFlags {
            members_only: Some(true),
            age_restricted: None,
        })
    );
    test_db.drop_schema().await;
}
