//! Integration tests for the LibreTube-compatible sync routes: /meta and the
//! /v1/* account, subscription and group routes.
//!
//! /meta and the disabled responses need no database and always run; the
//! account, subscription and group routes need the test database and are
//! marked ignored.

mod common;

use axum::Router;
use axum::http::StatusCode;
use common::accounts::{
    NOT_ENABLED, app, delete_text, get_json, get_text, patch, patch_text, post, post_text, put,
    put_text, registration_app,
};
use db::TestDb;
use serde_json::{Value, json};
use server::server_config::ServerConfig;

/// The fake password of the test accounts.
const PASSWORD: &str = "correct horse battery";
/// Fake channel ids: "UC" plus 22 characters, 24 in total.
const CHANNEL_A: &str = "UCabcdefghijklmnopqrstuv";
const CHANNEL_B: &str = "UCABCDEFGHIJKLMNOPQRSTUV";
const CHANNEL_UNKNOWN: &str = "UC0000000000000000000000";

/// The JWT of a successful register or login response.
fn jwt(value: &Value) -> String {
    value["jwt"].as_str().expect("a jwt is returned").to_owned()
}

/// Registers a new account on a /v1 route and returns its JWT.
async fn v1_register(router: Router, name: &str) -> String {
    let body = json!({"name": name, "password": PASSWORD}).to_string();
    let (status, value) = post(router, "/v1/account/register", &body, None).await;
    assert_eq!(status, StatusCode::OK, "register succeeds");
    jwt(&value)
}

/// True when the value is a UUID in its canonical hyphenated form.
fn is_uuid(value: &str) -> bool {
    let lengths = [8, 4, 4, 4, 12];
    let parts: Vec<&str> = value.split('-').collect();
    parts.len() == 5
        && parts.iter().enumerate().all(|(index, part)| {
            part.len() == lengths[index] && part.bytes().all(|byte| byte.is_ascii_hexdigit())
        })
}

#[tokio::test]
async fn meta_reports_the_sync_api() {
    let (status, value) = get_json(app(&ServerConfig::default(), None), "/meta", None).await;
    assert_eq!(status, StatusCode::OK, "/meta is public");
    assert_eq!(value["api"], json!({"libretube-sync": "1.0.0"}));
    let version = value["version"].as_str().expect("a version string");
    assert!(!version.is_empty(), "the version is a string");
    assert_eq!(value["capabilities"], json!({"oidc": false}));
}

#[tokio::test]
async fn v1_routes_are_disabled_without_database() {
    let body = json!({"name": "x", "password": PASSWORD}).to_string();
    let (status, text, content_type) = post_text(
        app(&ServerConfig::default(), None),
        "/v1/account/login",
        &body,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "login is 404");
    assert_eq!(text, NOT_ENABLED, "login is the plain-text notice");
    assert!(
        content_type.is_some_and(|value| value.starts_with("text/plain")),
        "login is plain text"
    );

    for path in ["/v1/subscriptions/", "/v1/subscriptions/groups/"] {
        let (status, text, content_type) =
            get_text(app(&ServerConfig::default(), None), path, None).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{path} is 404");
        assert_eq!(text, NOT_ENABLED, "{path} is the plain-text notice");
        assert!(
            content_type.is_some_and(|value| value.starts_with("text/plain")),
            "{path} is plain text"
        );
    }
}

#[tokio::test]
#[ignore = "requires test database"]
async fn ltsync_register_login_delete() {
    let test_db = TestDb::new().await;
    let token = v1_register(registration_app(&test_db), "syncalice").await;

    let body = json!({"name": "syncalice", "password": PASSWORD}).to_string();
    let (status, value) = post(registration_app(&test_db), "/v1/account/login", &body, None).await;
    assert_eq!(status, StatusCode::OK, "login succeeds");
    assert!(!jwt(&value).is_empty(), "login returns a jwt");

    let wrong = json!({"name": "syncalice", "password": "wrong fake password"}).to_string();
    let (status, text, content_type) = post_text(
        registration_app(&test_db),
        "/v1/account/login",
        &wrong,
        None,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::UNAUTHORIZED,
        "a wrong password is rejected"
    );
    assert_eq!(text, "Invalid username or password.");
    assert!(
        content_type.is_some_and(|value| value.starts_with("text/plain")),
        "the login failure is plain text"
    );

    let (status, text, _) = post_text(
        registration_app(&test_db),
        "/v1/account/register",
        &body,
        None,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::CONFLICT,
        "a duplicate register is rejected"
    );
    assert_eq!(text, "Username already taken.");

    let wrong_password = r#"{"password": "wrong fake password"}"#;
    let (status, text, _) = delete_text(
        registration_app(&test_db),
        "/v1/account/delete",
        wrong_password,
        Some(&token),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::UNAUTHORIZED,
        "a wrong password is rejected"
    );
    assert_eq!(text, "Invalid password.");

    let right_password = json!({"password": PASSWORD}).to_string();
    let (status, text, _) = delete_text(
        registration_app(&test_db),
        "/v1/account/delete",
        &right_password,
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "delete succeeds");
    assert_eq!(text, "", "the success body is empty");

    let (status, _, _) = get_text(
        registration_app(&test_db),
        "/v1/subscriptions/",
        Some(&token),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::UNAUTHORIZED,
        "the token no longer works"
    );

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn ltsync_shares_identity_with_piped() {
    let test_db = TestDb::new().await;
    let token = v1_register(registration_app(&test_db), "syncbob").await;

    let (status, _) = get_json(registration_app(&test_db), "/subscriptions", Some(&token)).await;
    assert_eq!(
        status,
        StatusCode::OK,
        "the token works on the Piped routes"
    );

    let (status, value) = post(
        registration_app(&test_db),
        "/subscribe",
        &json!({"channelId": CHANNEL_A}).to_string(),
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the Piped subscribe succeeds");
    assert_eq!(value["message"], "ok");

    let (status, value) = get_json(
        registration_app(&test_db),
        "/v1/subscriptions/",
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the /v1 list succeeds");
    let subs = value.as_array().expect("an array is returned");
    assert_eq!(subs.len(), 1, "the Piped subscription is visible");
    assert_eq!(subs[0]["url"], CHANNEL_A);
    assert_eq!(subs[0]["name"], CHANNEL_A, "the name falls back to the id");
    assert_eq!(subs[0]["verified"], false);

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn ltsync_subscriptions_round_trip() {
    let test_db = TestDb::new().await;
    let token = v1_register(registration_app(&test_db), "synccarol").await;

    let rename = json!({
        "id": CHANNEL_A,
        "name": "Renamed",
        "avatar": "https://fake/avatar",
        "verified": true
    })
    .to_string();
    let (status, text, _) = put_text(
        registration_app(&test_db),
        &format!("/v1/subscriptions/{CHANNEL_A}"),
        &rename,
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the subscribe/rename succeeds");
    assert_eq!(text, "", "the success body is empty");

    let second = json!({"name": "Second channel"}).to_string();
    let (status, text, _) = put_text(
        registration_app(&test_db),
        &format!("/v1/subscriptions/{CHANNEL_B}"),
        &second,
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the second subscribe succeeds");
    assert_eq!(text, "", "the success body is empty");

    for path in ["/v1/subscriptions", "/v1/subscriptions/"] {
        let (status, value) = get_json(registration_app(&test_db), path, Some(&token)).await;
        assert_eq!(status, StatusCode::OK, "{path} lists");
        let subs = value.as_array().expect("an array is returned");
        assert_eq!(subs.len(), 2, "{path} lists both subscriptions");
        let urls: Vec<&str> = subs.iter().filter_map(|sub| sub["url"].as_str()).collect();
        assert!(
            urls.contains(&CHANNEL_A) && urls.contains(&CHANNEL_B),
            "{path}"
        );
    }

    for path in [
        format!("/v1/subscriptions/{CHANNEL_A}"),
        format!("/v1/subscriptions/{CHANNEL_A}/"),
    ] {
        let (status, value) = get_json(registration_app(&test_db), &path, Some(&token)).await;
        assert_eq!(status, StatusCode::OK, "{path} fetches");
        assert_eq!(value["url"], CHANNEL_A, "{path}");
        assert_eq!(value["name"], "Renamed", "{path} keeps the name");
    }

    let (status, text, content_type) = get_text(
        registration_app(&test_db),
        &format!("/v1/subscriptions/{CHANNEL_UNKNOWN}"),
        Some(&token),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::NOT_FOUND,
        "an unknown channel is not found"
    );
    assert_eq!(text, "Not subscribed.");
    assert!(
        content_type.is_some_and(|value| value.starts_with("text/plain")),
        "the failure is plain text"
    );

    let (status, text, _) = delete_text(
        registration_app(&test_db),
        &format!("/v1/subscriptions/{CHANNEL_A}"),
        "",
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the unsubscribe succeeds");
    assert_eq!(text, "", "the success body is empty");

    let (status, text, _) = get_text(
        registration_app(&test_db),
        &format!("/v1/subscriptions/{CHANNEL_A}"),
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "the subscription is gone");
    assert_eq!(text, "Not subscribed.");

    let (status, value) = get_json(
        registration_app(&test_db),
        "/v1/subscriptions/",
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the list succeeds");
    let subs = value.as_array().expect("an array is returned");
    assert_eq!(subs.len(), 1, "only the other channel remains");
    assert_eq!(subs[0]["url"], CHANNEL_B);
    assert_eq!(subs[0]["name"], "Second channel", "the rename is kept");

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn ltsync_groups_lifecycle() {
    let test_db = TestDb::new().await;
    let token = v1_register(registration_app(&test_db), "syncdave").await;

    let (status, value) = post(
        registration_app(&test_db),
        "/v1/subscriptions/groups/",
        r#"{"id": "", "title": "Music"}"#,
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the group is created");
    let gid = value["id"].as_str().expect("an id is returned").to_string();
    assert_eq!(value["title"], "Music");
    assert!(is_uuid(&gid), "the id is a uuid");
    assert!(!gid.is_empty(), "the id is fresh");

    let (status, value) = get_json(
        registration_app(&test_db),
        "/v1/subscriptions/groups/",
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the list succeeds");
    let entries = value.as_array().expect("an array is returned");
    assert_eq!(entries.len(), 1, "one group is listed");
    assert_eq!(entries[0]["group"]["id"], gid);
    assert_eq!(entries[0]["group"]["title"], "Music");
    assert_eq!(
        entries[0]["channels"],
        json!([]),
        "the group has no channels"
    );

    let channel_path = format!("/v1/subscriptions/groups/{gid}/channels/{CHANNEL_A}");
    let (status, text, _) =
        put_text(registration_app(&test_db), &channel_path, "", Some(&token)).await;
    assert_eq!(
        status,
        StatusCode::NOT_FOUND,
        "a channel the user does not subscribe is rejected"
    );
    assert_eq!(text, "Not subscribed.");

    let (status, text, _) = post_text(
        registration_app(&test_db),
        "/v1/subscriptions/",
        &json!({"channelId": CHANNEL_A}).to_string(),
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the subscribe succeeds");
    assert_eq!(text, "", "the success body is empty");

    let (status, text, _) =
        put_text(registration_app(&test_db), &channel_path, "", Some(&token)).await;
    assert_eq!(status, StatusCode::OK, "the channel joins the group");
    assert_eq!(text, "", "the success body is empty");

    let (status, value) = get_json(
        registration_app(&test_db),
        "/v1/subscriptions/groups/",
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let entries = value.as_array().expect("an array is returned");
    let channels = &entries[0]["channels"];
    assert_eq!(channels.as_array().expect("a channel array").len(), 1);
    assert_eq!(channels[0]["id"], CHANNEL_A);
    assert_eq!(
        channels[0]["name"], CHANNEL_A,
        "the name falls back to the id"
    );
    assert_eq!(channels[0]["verified"], false);

    let (status, value) = patch(
        registration_app(&test_db),
        &format!("/v1/subscriptions/groups/{gid}/"),
        r#"{"title": "Music mix"}"#,
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the rename succeeds");
    assert_eq!(value["id"], gid);
    assert_eq!(value["title"], "Music mix");

    let (status, text, _) =
        delete_text(registration_app(&test_db), &channel_path, "", Some(&token)).await;
    assert_eq!(status, StatusCode::OK, "the channel leaves the group");
    assert_eq!(text, "", "the success body is empty");
    let (status, value) = get_json(
        registration_app(&test_db),
        "/v1/subscriptions/groups/",
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(value[0]["channels"], json!([]), "the group is empty again");

    let (status, _, _) =
        put_text(registration_app(&test_db), &channel_path, "", Some(&token)).await;
    assert_eq!(status, StatusCode::OK, "the channel joins again");
    let (status, text, _) = delete_text(
        registration_app(&test_db),
        &format!("/v1/subscriptions/{CHANNEL_A}"),
        "",
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the unsubscribe succeeds");
    assert_eq!(text, "", "the success body is empty");
    let (status, value) = get_json(
        registration_app(&test_db),
        "/v1/subscriptions/groups/",
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        value[0]["channels"],
        json!([]),
        "the unsubscribe removed the group channel"
    );

    let (status, text, _) = delete_text(
        registration_app(&test_db),
        &format!("/v1/subscriptions/groups/{gid}/"),
        "",
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the group is deleted");
    assert_eq!(text, "", "the success body is empty");

    let (status, text, _) = get_text(
        registration_app(&test_db),
        &format!("/v1/subscriptions/groups/{gid}/"),
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "the group is gone");
    assert_eq!(text, "Group not found.");

    let (status, text, _) = get_text(
        registration_app(&test_db),
        "/v1/subscriptions/groups/not-a-uuid/",
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "a non-uuid is not found");
    assert_eq!(text, "Group not found.");

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn ltsync_groups_are_isolated_between_users() {
    let test_db = TestDb::new().await;
    let alice = v1_register(registration_app(&test_db), "syncea").await;
    let bob = v1_register(registration_app(&test_db), "synceb").await;

    let (status, value) = post(
        registration_app(&test_db),
        "/v1/subscriptions/groups/",
        r#"{"id": "", "title": "Alice only"}"#,
        Some(&alice),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let gid = value["id"].as_str().expect("an id is returned").to_string();

    let (status, text, content_type) = get_text(
        registration_app(&test_db),
        &format!("/v1/subscriptions/groups/{gid}"),
        Some(&bob),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::NOT_FOUND,
        "the foreign group is not found"
    );
    assert_eq!(text, "Group not found.");
    assert!(
        content_type.is_some_and(|value| value.starts_with("text/plain")),
        "the failure is plain text"
    );

    let (status, text, content_type) = patch_text(
        registration_app(&test_db),
        &format!("/v1/subscriptions/groups/{gid}/"),
        r#"{"title": "Bob's"}"#,
        Some(&bob),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::NOT_FOUND,
        "the foreign group is not found"
    );
    assert_eq!(text, "Group not found.");
    assert!(
        content_type.is_some_and(|value| value.starts_with("text/plain")),
        "the failure is plain text"
    );

    let (status, text, _) = delete_text(
        registration_app(&test_db),
        &format!("/v1/subscriptions/groups/{gid}/"),
        "",
        Some(&bob),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::NOT_FOUND,
        "the foreign group is not found"
    );
    assert_eq!(text, "Group not found.");

    let (status, value) = get_json(
        registration_app(&test_db),
        "/v1/subscriptions/groups/",
        Some(&bob),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(value, json!([]), "the foreign group is not listed");

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn ltsync_requires_token() {
    let test_db = TestDb::new().await;

    for path in ["/v1/subscriptions/", "/v1/subscriptions/groups/"] {
        let (status, text, content_type) = get_text(registration_app(&test_db), path, None).await;
        assert_eq!(
            status,
            StatusCode::UNAUTHORIZED,
            "{path} without a token is 401"
        );
        assert!(!text.is_empty(), "{path} has a body");
        assert!(
            content_type.is_some_and(|value| value.starts_with("text/plain")),
            "{path} is plain text"
        );

        let (status, _, _) =
            get_text(registration_app(&test_db), path, Some("not a real jwt")).await;
        assert_eq!(
            status,
            StatusCode::UNAUTHORIZED,
            "{path} with a bogus token is 401"
        );
    }

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn ltsync_subscription_put_upserts() {
    let test_db = TestDb::new().await;
    let token = v1_register(registration_app(&test_db), "syncdave").await;

    let body = json!({
        "id": CHANNEL_A,
        "name": "Upserted",
        "avatar": "https://fake/avatar",
        "verified": true
    })
    .to_string();
    let (status, value) = put(
        registration_app(&test_db),
        "/v1/subscriptions/",
        &body,
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the upsert succeeds");
    assert_eq!(value["id"], CHANNEL_A, "the response is the stored channel");
    assert_eq!(value["name"], "Upserted");
    assert_eq!(value["avatar"], "https://fake/avatar");
    assert_eq!(value["verified"], true);

    let (status, value) = get_json(
        registration_app(&test_db),
        &format!("/v1/subscriptions/{CHANNEL_A}"),
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the single get succeeds");
    assert_eq!(value["url"], CHANNEL_A);
    assert_eq!(value["name"], "Upserted", "the stored name is kept");
    assert_eq!(
        value["avatar"], "https://fake/avatar",
        "the stored avatar is kept"
    );
    assert_eq!(value["verified"], true, "the stored flag is kept");

    let (status, value) = get_json(
        registration_app(&test_db),
        "/v1/subscriptions",
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the list succeeds");
    let subs = value.as_array().expect("an array is returned");
    assert_eq!(subs.len(), 1, "only the new subscription exists");
    assert_eq!(subs[0]["url"], CHANNEL_A);

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn ltsync_subscription_put_updates_existing() {
    let test_db = TestDb::new().await;
    let token = v1_register(registration_app(&test_db), "synceve").await;

    let first = json!({
        "id": CHANNEL_A,
        "name": "First name",
        "avatar": "https://fake/avatar",
        "verified": true
    })
    .to_string();
    let (status, _) = put(
        registration_app(&test_db),
        "/v1/subscriptions/",
        &first,
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the first upsert succeeds");

    let second = json!({
        "id": CHANNEL_A,
        "name": "Second name",
        "avatar": Value::Null,
        "verified": false
    })
    .to_string();
    let (status, value) = put(
        registration_app(&test_db),
        "/v1/subscriptions/",
        &second,
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the second upsert succeeds");
    assert_eq!(
        value["name"], "Second name",
        "the response shows the new name"
    );
    assert!(value["avatar"].is_null(), "the response shows no avatar");
    assert_eq!(value["verified"], false, "the response shows the new flag");

    let (status, value) = get_json(
        registration_app(&test_db),
        &format!("/v1/subscriptions/{CHANNEL_A}"),
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the single get succeeds");
    assert_eq!(value["name"], "Second name", "the stored name is updated");
    assert!(value["avatar"].is_null(), "the stored avatar is cleared");
    assert_eq!(value["verified"], false, "the stored flag is updated");

    let (status, value) = get_json(
        registration_app(&test_db),
        "/v1/subscriptions",
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the list succeeds");
    let subs = value.as_array().expect("an array is returned");
    let mine: Vec<&Value> = subs.iter().filter(|sub| sub["url"] == CHANNEL_A).collect();
    assert_eq!(
        mine.len(),
        1,
        "the list has exactly one entry for the channel"
    );

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn ltsync_subscription_put_both_slash_forms() {
    let test_db = TestDb::new().await;
    let token = v1_register(registration_app(&test_db), "syncfrank").await;

    let first = json!({"id": CHANNEL_A, "name": "No slash"}).to_string();
    let (status, value) = put(
        registration_app(&test_db),
        "/v1/subscriptions",
        &first,
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "/v1/subscriptions upserts");
    assert_eq!(value["id"], CHANNEL_A);

    let second = json!({"id": CHANNEL_B, "name": "With slash"}).to_string();
    let (status, value) = put(
        registration_app(&test_db),
        "/v1/subscriptions/",
        &second,
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "/v1/subscriptions/ upserts");
    assert_eq!(value["id"], CHANNEL_B);

    let (status, value) = get_json(
        registration_app(&test_db),
        "/v1/subscriptions",
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the list succeeds");
    let subs = value.as_array().expect("an array is returned");
    let urls: Vec<&str> = subs.iter().filter_map(|sub| sub["url"].as_str()).collect();
    assert_eq!(subs.len(), 2, "both channels are stored");
    assert!(urls.contains(&CHANNEL_A) && urls.contains(&CHANNEL_B));

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn ltsync_subscription_put_invalid_id() {
    let test_db = TestDb::new().await;
    let token = v1_register(registration_app(&test_db), "syncgrace").await;

    let body = json!({"id": "not a channel id", "name": "Whatever"}).to_string();
    let (status, text, content_type) = put_text(
        registration_app(&test_db),
        "/v1/subscriptions/",
        &body,
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "an invalid id is rejected");
    assert_eq!(text, "Invalid request sent.");
    assert!(
        content_type.is_some_and(|value| value.starts_with("text/plain")),
        "the failure is plain text"
    );

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn ltsync_subscription_put_requires_token() {
    let test_db = TestDb::new().await;

    let body = json!({"id": CHANNEL_A}).to_string();
    let (status, text, content_type) = put_text(
        registration_app(&test_db),
        "/v1/subscriptions/",
        &body,
        None,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::UNAUTHORIZED,
        "a missing token is rejected"
    );
    assert!(!text.is_empty(), "the failure has a body");
    assert!(
        content_type.is_some_and(|value| value.starts_with("text/plain")),
        "the failure is plain text"
    );

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn ltsync_subscription_rename_keeps_avatar() {
    let test_db = TestDb::new().await;
    let token = v1_register(registration_app(&test_db), "syncirene").await;

    let body = json!({
        "id": CHANNEL_A,
        "name": "Original",
        "avatar": "https://fake/avatar",
        "verified": true
    })
    .to_string();
    let (status, _) = put(
        registration_app(&test_db),
        "/v1/subscriptions/",
        &body,
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the upsert succeeds");

    let rename = json!({"name": "New"}).to_string();
    let (status, text, _) = put_text(
        registration_app(&test_db),
        &format!("/v1/subscriptions/{CHANNEL_A}"),
        &rename,
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the rename succeeds");
    assert_eq!(text, "", "the success body is empty");

    let (status, value) = get_json(
        registration_app(&test_db),
        &format!("/v1/subscriptions/{CHANNEL_A}"),
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the single get succeeds");
    assert_eq!(value["name"], "New", "the rename is stored");
    assert_eq!(
        value["avatar"], "https://fake/avatar",
        "the rename keeps the avatar"
    );
    assert_eq!(
        value["verified"], true,
        "the rename keeps the verified flag"
    );

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn ltsync_channel_objects_have_id() {
    let test_db = TestDb::new().await;
    let token = v1_register(registration_app(&test_db), "syncjordan").await;

    let body = json!({
        "id": CHANNEL_A,
        "name": "Id channel"
    })
    .to_string();
    let (status, value) = put(
        registration_app(&test_db),
        "/v1/subscriptions/",
        &body,
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the upsert succeeds");
    let id = value["id"].as_str().expect("the id is a string");
    assert_eq!(id.len(), 24, "the id is 24 characters");
    assert!(id.starts_with("UC"), "the id starts with UC");
    assert_eq!(value["id"], CHANNEL_A, "the PUT response carries the id");
    assert_eq!(value["name"], "Id channel");
    assert!(value["avatar"].is_null(), "no avatar is stored");
    assert_eq!(value["verified"], false);

    let (status, value) = get_json(
        registration_app(&test_db),
        "/v1/subscriptions",
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the list succeeds");
    let subs = value.as_array().expect("an array is returned");
    assert_eq!(subs.len(), 1, "only the new subscription exists");
    assert_eq!(subs[0]["id"], CHANNEL_A, "the list entry carries the id");
    assert_eq!(subs[0]["url"], CHANNEL_A, "the legacy url is kept");
    assert_eq!(subs[0]["name"], "Id channel");
    assert!(subs[0]["avatar"].is_null(), "no avatar is stored");
    assert_eq!(subs[0]["verified"], false);

    let (status, value) = get_json(
        registration_app(&test_db),
        &format!("/v1/subscriptions/{CHANNEL_A}"),
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the single get succeeds");
    assert_eq!(value["id"], CHANNEL_A, "the single entry carries the id");
    assert_eq!(value["name"], "Id channel");
    assert!(value["avatar"].is_null(), "no avatar is stored");
    assert_eq!(value["verified"], false);

    let (status, value) = post(
        registration_app(&test_db),
        "/v1/subscriptions/groups/",
        r#"{"id": "", "title": "Id group"}"#,
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the group is created");
    let gid = value["id"].as_str().expect("an id is returned").to_string();
    assert!(is_uuid(&gid), "the id is a uuid");

    let channel_path = format!("/v1/subscriptions/groups/{gid}/channels/{CHANNEL_A}");
    let (status, text, _) =
        put_text(registration_app(&test_db), &channel_path, "", Some(&token)).await;
    assert_eq!(status, StatusCode::OK, "the channel joins the group");
    assert_eq!(text, "", "the success body is empty");

    let (status, value) = get_json(
        registration_app(&test_db),
        "/v1/subscriptions/groups/",
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the group list succeeds");
    let entries = value.as_array().expect("an array is returned");
    let channels = &entries[0]["channels"];
    assert_eq!(channels.as_array().expect("a channel array").len(), 1);
    assert_eq!(
        channels[0]["id"], CHANNEL_A,
        "the group list channel carries the id"
    );
    assert_eq!(channels[0]["name"], "Id channel");
    assert!(channels[0]["avatar"].is_null(), "no avatar is stored");
    assert_eq!(channels[0]["verified"], false);

    let (status, value) = get_json(
        registration_app(&test_db),
        &format!("/v1/subscriptions/groups/{gid}/"),
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "the single group succeeds");
    let channels = value["channels"].as_array().expect("a channel array");
    assert_eq!(channels.len(), 1);
    assert_eq!(
        channels[0]["id"], CHANNEL_A,
        "the single group channel carries the id"
    );
    assert_eq!(channels[0]["name"], "Id channel");
    assert!(channels[0]["avatar"].is_null(), "no avatar is stored");
    assert_eq!(channels[0]["verified"], false);

    test_db.drop_schema().await;
}

/// fix-login-limit: /v1/account/login used to check the password itself,
/// with no attempt limit. It now shares the other login routes' limits.
#[tokio::test]
#[ignore = "requires test database"]
async fn v1_login_is_limited_like_the_other_login_routes() {
    let test_db = TestDb::new().await;
    let router = registration_app(&test_db);
    v1_register(router.clone(), "alice").await;
    let wrong = json!({"name": "alice", "password": "wrong password here"}).to_string();
    for attempt in 1..=10 {
        let (status, _text, _type) =
            post_text(router.clone(), "/v1/account/login", &wrong, None).await;
        assert_eq!(
            status,
            StatusCode::UNAUTHORIZED,
            "failure {attempt} is a 401"
        );
    }
    let right = json!({"name": "alice", "password": PASSWORD}).to_string();
    let (status, text, content_type) =
        post_text(router.clone(), "/v1/account/login", &right, None).await;
    assert_eq!(
        status,
        StatusCode::TOO_MANY_REQUESTS,
        "after ten failures even the right password waits"
    );
    assert_eq!(text, "Too many login attempts. Try again later.");
    assert!(content_type.is_some_and(|value| value.starts_with("text/plain")));
    // The limit is per account name, across the login routes.
    let piped = json!({"username": "alice", "password": PASSWORD}).to_string();
    let (status, _value) = post(router, "/login", &piped, None).await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS, "/login shares it");
    test_db.drop_schema().await;
}

/// fix-login-limit: /v1/account/register counts against the same
/// per-address register limit as /register.
#[tokio::test]
#[ignore = "requires test database"]
async fn v1_register_shares_the_register_address_limit() {
    let test_db = TestDb::new().await;
    let router = registration_app(&test_db);
    // REGISTER_ADDR_LIMIT (crates/api/src/login_limit.rs) is 20.
    for number in 1..=20 {
        let name = format!("user{number:02}");
        let body = json!({"name": name, "password": PASSWORD}).to_string();
        let path = if number % 2 == 0 {
            "/v1/account/register"
        } else {
            "/register"
        };
        let body = if path == "/register" {
            json!({"username": name, "password": PASSWORD}).to_string()
        } else {
            body
        };
        let (status, _text, _type) = post_text(router.clone(), path, &body, None).await;
        assert_eq!(
            status,
            StatusCode::OK,
            "register {number} via {path} succeeds"
        );
    }
    let body = json!({"name": "user21", "password": PASSWORD}).to_string();
    let (status, text, _type) = post_text(router, "/v1/account/register", &body, None).await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS, "the 21st is refused");
    assert_eq!(text, "Too many login attempts. Try again later.");
    test_db.drop_schema().await;
}
