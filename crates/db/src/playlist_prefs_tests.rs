//! Tests for the playlist-pref repository (require a test database).

use uuid::Uuid;

use crate::TestDb;

#[tokio::test]
#[ignore = "requires test database"]
async fn playlist_pref_set_get_list_delete_round_trip() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let user = db
        .create_user("alice", "hash", true)
        .await
        .expect("create succeeds");

    db.set_playlist_pref(user.id, "PL1", false)
        .await
        .expect("set succeeds");

    assert_eq!(
        db.get_playlist_pref(user.id, "PL1")
            .await
            .expect("get succeeds"),
        Some(false),
        "the stored flag is returned"
    );
    assert_eq!(
        db.get_playlist_pref(user.id, "PL-missing")
            .await
            .expect("get succeeds"),
        None,
        "no pref was stored for the other playlist"
    );

    let listed = db
        .list_playlist_prefs(user.id)
        .await
        .expect("list succeeds");
    assert_eq!(listed.len(), 1, "the one pref is listed");
    assert_eq!(listed[0].playlist_id, "PL1", "the id round-trips");
    assert!(!listed[0].remember_positions, "the flag round-trips");

    assert!(
        db.delete_playlist_pref(user.id, "PL1")
            .await
            .expect("delete succeeds"),
        "the pref was deleted"
    );
    assert_eq!(
        db.get_playlist_pref(user.id, "PL1")
            .await
            .expect("get succeeds"),
        None,
        "the pref is gone"
    );
}

#[tokio::test]
#[ignore = "requires test database"]
async fn playlist_pref_upsert_updates_value_and_keeps_one_row() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let user = db
        .create_user("alice", "hash", true)
        .await
        .expect("create succeeds");

    db.set_playlist_pref(user.id, "PL1", true)
        .await
        .expect("first set succeeds");
    db.set_playlist_pref(user.id, "PL1", false)
        .await
        .expect("second set succeeds");

    assert_eq!(
        db.get_playlist_pref(user.id, "PL1")
            .await
            .expect("get succeeds"),
        Some(false),
        "the latest value wins"
    );

    let listed = db
        .list_playlist_prefs(user.id)
        .await
        .expect("list succeeds");
    assert_eq!(listed.len(), 1, "the upsert keeps one row");
    assert!(!listed[0].remember_positions, "the latest value is listed");
}

#[tokio::test]
#[ignore = "requires test database"]
async fn playlist_prefs_are_isolated_between_users() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let alice = db
        .create_user("alice", "hash", true)
        .await
        .expect("create succeeds");
    let bob = db
        .create_user("bob", "hash", true)
        .await
        .expect("create succeeds");

    db.set_playlist_pref(alice.id, "PL1", false)
        .await
        .expect("set succeeds");

    assert_eq!(
        db.list_playlist_prefs(bob.id).await.expect("list succeeds"),
        Vec::<crate::PlaylistPref>::new(),
        "bob sees no prefs"
    );
    assert_eq!(
        db.get_playlist_pref(bob.id, "PL1")
            .await
            .expect("get succeeds"),
        None,
        "bob cannot read alice's pref"
    );
    assert!(
        !db.delete_playlist_pref(bob.id, "PL1")
            .await
            .expect("delete succeeds"),
        "bob cannot delete alice's pref"
    );
    assert_eq!(
        db.get_playlist_pref(alice.id, "PL1")
            .await
            .expect("get succeeds"),
        Some(false),
        "alice's pref survives bob's attempts"
    );
}

#[tokio::test]
#[ignore = "requires test database"]
async fn playlist_prefs_accept_external_ids_and_own_uuid_ids() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let user = db
        .create_user("alice", "hash", true)
        .await
        .expect("create succeeds");
    let own = Uuid::new_v4().to_string();

    db.set_playlist_pref(user.id, "PLxxxxxxxx", true)
        .await
        .expect("set succeeds");
    db.set_playlist_pref(user.id, &own, false)
        .await
        .expect("set succeeds");

    let listed = db
        .list_playlist_prefs(user.id)
        .await
        .expect("list succeeds");
    assert_eq!(listed.len(), 2, "both ids round-trip");
    let by_id = |id: &str| -> bool { listed.iter().any(|row| row.playlist_id == id) };
    assert!(by_id("PLxxxxxxxx"), "the external id round-trips");
    assert!(by_id(&own), "the uuid id round-trips");
    assert_eq!(
        db.get_playlist_pref(user.id, &own)
            .await
            .expect("get succeeds"),
        Some(false),
        "the uuid id's flag round-trips"
    );
}

#[tokio::test]
#[ignore = "requires test database"]
async fn deleting_own_playlist_removes_its_pref_only() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let alice = db
        .create_user("alice", "hash", true)
        .await
        .expect("create succeeds");
    let bob = db
        .create_user("bob", "hash", true)
        .await
        .expect("create succeeds");

    let own = db
        .create_playlist(alice.id, "Mix")
        .await
        .expect("playlist created");
    let bob_playlist = db
        .create_playlist(bob.id, "Bob's mix")
        .await
        .expect("playlist created");

    db.set_playlist_pref(alice.id, &own.to_string(), false)
        .await
        .expect("set succeeds");
    db.set_playlist_pref(alice.id, "PLother", true)
        .await
        .expect("set succeeds");
    db.set_playlist_pref(alice.id, &bob_playlist.to_string(), true)
        .await
        .expect("set succeeds");

    db.delete_playlist(alice.id, own)
        .await
        .expect("delete succeeds");
    assert_eq!(
        db.get_playlist_pref(alice.id, &own.to_string())
            .await
            .expect("get succeeds"),
        None,
        "the own playlist's pref is deleted with it"
    );
    assert_eq!(
        db.get_playlist_pref(alice.id, "PLother")
            .await
            .expect("get succeeds"),
        Some(true),
        "the other pref stays"
    );

    db.delete_playlist(alice.id, bob_playlist)
        .await
        .expect("delete succeeds");
    assert_eq!(
        db.get_playlist_pref(alice.id, &bob_playlist.to_string())
            .await
            .expect("get succeeds"),
        Some(true),
        "deleting someone else's playlist leaves the pref"
    );

    let missing = Uuid::new_v4();
    db.delete_playlist(alice.id, missing)
        .await
        .expect("delete succeeds");
    assert_eq!(
        db.list_playlist_prefs(alice.id)
            .await
            .expect("list succeeds")
            .len(),
        2,
        "deleting a missing playlist removes no pref"
    );
}

#[tokio::test]
#[ignore = "requires test database"]
async fn deleting_user_cascades_prefs() {
    let test_db = TestDb::new().await;
    let db = test_db.db();
    let user = db
        .create_user("alice", "hash", true)
        .await
        .expect("create succeeds");

    db.set_playlist_pref(user.id, "PL1", false)
        .await
        .expect("set succeeds");

    assert!(
        db.delete_user(user.id).await.expect("delete succeeds"),
        "the user was deleted"
    );
    assert_eq!(
        db.get_playlist_pref(user.id, "PL1")
            .await
            .expect("get succeeds"),
        None,
        "the pref cascaded with the user"
    );
}
