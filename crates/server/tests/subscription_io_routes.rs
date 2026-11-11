//! Integration tests for the subscription import/export routes:
//! POST /x/import/subscriptions and GET /x/export/subscriptions.
//!
//! The account routes need the test database and are marked ignored; the
//! no-database behaviour needs neither.

mod common;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode, header};
use common::accounts::{
    INVALID_SESSION, NOT_ENABLED, app, get_json, post, register, registration_app,
};
use db::TestDb;
use serde_json::json;
use server::server_config::ServerConfig;
use tower::ServiceExt;

const CHANNEL_A: &str = "UC01234567890123456789AB";
const CHANNEL_B: &str = "UC98765432101234567890CD";
const CHANNEL_C: &str = "UC55555555555555555555EE";

/// POSTs /subscribe with the given channel id.
async fn subscribe(
    router: Router,
    token: &str,
    channel_id: &str,
) -> (StatusCode, serde_json::Value) {
    post(
        router,
        "/subscribe",
        &json!({"channelId": channel_id}).to_string(),
        Some(token),
    )
    .await
}

/// POSTs a raw body to /x/import/subscriptions with the given override flag.
async fn import_x(
    router: Router,
    token: &str,
    body: &str,
    override_flag: bool,
) -> (StatusCode, serde_json::Value) {
    post(
        router,
        &format!("/x/import/subscriptions?override={override_flag}"),
        body,
        Some(token),
    )
    .await
}

/// GETs /subscriptions.
async fn subscriptions(router: Router, token: &str) -> (StatusCode, serde_json::Value) {
    get_json(router, "/subscriptions", Some(token)).await
}

/// The status, body text, content type and content disposition of a GET.
async fn get_with_disposition(
    router: Router,
    path: &str,
    token: Option<&str>,
) -> (StatusCode, String, Option<String>, Option<String>) {
    let mut builder = Request::builder().method("GET").uri(path);
    if let Some(token) = token {
        builder = builder.header(header::AUTHORIZATION, token);
    }
    let request = builder.body(Body::empty()).expect("the request builds");
    let response = router.oneshot(request).await.expect("the request succeeds");
    let status = response.status();
    let content_type = response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned);
    let disposition = response
        .headers()
        .get(header::CONTENT_DISPOSITION)
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned);
    let bytes = to_bytes(response.into_body(), 65_536)
        .await
        .expect("the body reads");
    (
        status,
        String::from_utf8_lossy(&bytes).into_owned(),
        content_type,
        disposition,
    )
}

#[tokio::test]
#[ignore = "requires test database"]
async fn import_piped_json_subscribes_channels() {
    let test_db = TestDb::new().await;
    let token = register(registration_app(&test_db), "alice").await;
    let body = json!({
        "format": "Piped",
        "version": 1,
        "subscriptions": [
            {"service_id": 0, "url": format!("https://www.youtube.com/channel/{CHANNEL_A}"), "name": "Channel A"},
            {"service_id": 0, "url": format!("https://www.youtube.com/channel/{CHANNEL_B}"), "name": "Channel B"}
        ]
    })
    .to_string();
    let (status, value) = import_x(registration_app(&test_db), &token, &body, false).await;
    assert_eq!(status, StatusCode::OK, "the import succeeds");
    assert_eq!(value["imported"], 2);
    assert_eq!(value["skipped"], 0);

    let (status, value) = subscriptions(registration_app(&test_db), &token).await;
    assert_eq!(status, StatusCode::OK);
    let items = value.as_array().expect("an array is returned");
    assert_eq!(items.len(), 2, "both channels are subscribed");

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn import_newpipe_json_subscribes_channels() {
    let test_db = TestDb::new().await;
    let token = register(registration_app(&test_db), "alice").await;
    let body = json!({
        "app_version": "0.0.0",
        "app_version_int": 0,
        "subscriptions": [
            {"service_id": 0, "url": format!("https://www.youtube.com/channel/{CHANNEL_A}"), "name": "Channel A"}
        ]
    })
    .to_string();
    let (status, value) = import_x(registration_app(&test_db), &token, &body, true).await;
    assert_eq!(status, StatusCode::OK, "the import succeeds");
    assert_eq!(value["imported"], 1);

    let (status, value) = subscriptions(registration_app(&test_db), &token).await;
    assert_eq!(status, StatusCode::OK);
    let items = value.as_array().expect("an array is returned");
    assert_eq!(items.len(), 1, "the channel is subscribed");

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn import_takeout_csv_subscribes_channels() {
    let test_db = TestDb::new().await;
    let token = register(registration_app(&test_db), "alice").await;
    let body = format!(
        "Channel Id,Channel Url,Channel Title\n\
         {CHANNEL_A},https://www.youtube.com/channel/{CHANNEL_A},Channel A\n\
         {CHANNEL_B},https://www.youtube.com/channel/{CHANNEL_B},Channel B\n"
    );
    let (status, value) = import_x(registration_app(&test_db), &token, &body, false).await;
    assert_eq!(status, StatusCode::OK, "the import succeeds");
    assert_eq!(value["imported"], 2);
    assert_eq!(value["format"], "takeoutCsv");

    let (status, value) = subscriptions(registration_app(&test_db), &token).await;
    assert_eq!(status, StatusCode::OK);
    let items = value.as_array().expect("an array is returned");
    assert_eq!(items.len(), 2, "both channels are subscribed");

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn import_freetube_db_lines_subscribe_channels() {
    let test_db = TestDb::new().await;
    let token = register(registration_app(&test_db), "alice").await;
    let body = format!(
        "{}\n{}\n",
        json!({"id": CHANNEL_A, "name": "Channel A", "thumbnail": "", "_id": CHANNEL_A}),
        json!({"id": CHANNEL_B, "name": "Channel B", "thumbnail": "", "_id": CHANNEL_B})
    );
    let (status, value) = import_x(registration_app(&test_db), &token, &body, false).await;
    assert_eq!(status, StatusCode::OK, "the import succeeds");
    assert_eq!(value["imported"], 2);
    assert_eq!(value["format"], "freeTubeDb");

    let (status, value) = subscriptions(registration_app(&test_db), &token).await;
    assert_eq!(status, StatusCode::OK);
    let items = value.as_array().expect("an array is returned");
    assert_eq!(items.len(), 2, "both channels are subscribed");

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn import_plain_id_array_via_x_route() {
    let test_db = TestDb::new().await;
    let token = register(registration_app(&test_db), "alice").await;
    let body = json!([CHANNEL_A, CHANNEL_B]).to_string();
    let (status, value) = import_x(registration_app(&test_db), &token, &body, true).await;
    assert_eq!(status, StatusCode::OK, "the import succeeds");
    assert_eq!(value["imported"], 2);
    assert_eq!(value["format"], "plainIds");

    let (status, value) = subscriptions(registration_app(&test_db), &token).await;
    assert_eq!(status, StatusCode::OK);
    let items = value.as_array().expect("an array is returned");
    assert_eq!(items.len(), 2, "both channels are subscribed");

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn import_override_true_replaces_and_false_merges() {
    let test_db = TestDb::new().await;
    let token = register(registration_app(&test_db), "alice").await;
    let first = json!([CHANNEL_A, CHANNEL_B]).to_string();
    let (status, _value) = import_x(registration_app(&test_db), &token, &first, true).await;
    assert_eq!(status, StatusCode::OK);

    let second = json!([CHANNEL_C]).to_string();
    let (status, value) = import_x(registration_app(&test_db), &token, &second, false).await;
    assert_eq!(status, StatusCode::OK, "the merge import succeeds");
    assert_eq!(value["imported"], 1, "the new channel is stored");

    let (_status, value) = subscriptions(registration_app(&test_db), &token).await;
    let items = value.as_array().expect("an array is returned");
    assert_eq!(items.len(), 3, "the merge keeps the existing channels");

    let third = json!([CHANNEL_B]).to_string();
    let (status, value) = import_x(registration_app(&test_db), &token, &third, true).await;
    assert_eq!(status, StatusCode::OK, "the replace import succeeds");
    assert_eq!(value["imported"], 1);

    let (_status, value) = subscriptions(registration_app(&test_db), &token).await;
    let items = value.as_array().expect("an array is returned");
    assert_eq!(items.len(), 1, "the replace drops the other channels");
    assert_eq!(
        items[0]["url"],
        format!("/channel/{CHANNEL_B}"),
        "only the imported channel remains"
    );

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn import_response_reports_imported_skipped_and_format() {
    let test_db = TestDb::new().await;
    let token = register(registration_app(&test_db), "alice").await;
    // A valid id and an @handle, which the plain id form does not accept.
    let body = json!([CHANNEL_A, "@notachannelid"]).to_string();
    let (status, value) = import_x(registration_app(&test_db), &token, &body, true).await;
    assert_eq!(status, StatusCode::OK, "the import succeeds");
    assert_eq!(value["imported"], 1, "only the valid id is stored");
    assert_eq!(value["skipped"], 1, "the invalid entry is counted");
    assert_eq!(value["format"], "plainIds");

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn import_rejects_empty_unrecognized_and_oversized_with_error_status() {
    let test_db = TestDb::new().await;
    let token = register(registration_app(&test_db), "alice").await;

    let (status, value) = import_x(registration_app(&test_db), &token, "", false).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "the empty body is a 400");
    assert_eq!(value["error"], "Unrecognized or empty import file.");

    let marker = "ZZQX-not-a-subscription-file-7788";
    let (status, value) = import_x(registration_app(&test_db), &token, marker, false).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "the junk body is a 400");
    assert_eq!(value["error"], "Unrecognized or empty import file.");
    assert!(
        !value.to_string().contains(marker),
        "the input is not echoed in the error"
    );

    let oversized = "a".repeat(2_000_001);
    let (status, value) = import_x(registration_app(&test_db), &token, &oversized, false).await;
    assert!(
        matches!(
            status,
            StatusCode::BAD_REQUEST | StatusCode::PAYLOAD_TOO_LARGE
        ),
        "the oversized body is a 400/413, got {status}"
    );
    assert_eq!(value["error"], "Import file is too large.");

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn import_requires_authentication() {
    let test_db = TestDb::new().await;
    let (status, value) = post(
        registration_app(&test_db),
        "/x/import/subscriptions",
        "[]",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "no token is a 401");
    assert_eq!(value["error"], INVALID_SESSION);

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn export_formats_have_expected_content_type_and_disposition() {
    let test_db = TestDb::new().await;
    let token = register(registration_app(&test_db), "alice").await;
    let (status, _value) = subscribe(registration_app(&test_db), &token, CHANNEL_A).await;
    assert_eq!(status, StatusCode::OK);

    let expected = [
        (
            "piped",
            "application/json; charset=utf-8",
            "attachment; filename=\"piped-subscriptions.json\"",
        ),
        (
            "newpipe",
            "application/json; charset=utf-8",
            "attachment; filename=\"newpipe-subscriptions.json\"",
        ),
        (
            "freetube",
            "text/plain; charset=utf-8",
            "attachment; filename=\"freetube-subscriptions.db\"",
        ),
        (
            "takeout",
            "text/csv; charset=utf-8",
            "attachment; filename=\"subscriptions.csv\"",
        ),
    ];
    for (format, content_type, disposition) in expected {
        let (status, _body, got_type, got_disposition) = get_with_disposition(
            registration_app(&test_db),
            &format!("/x/export/subscriptions?format={format}"),
            Some(&token),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "the {format} export succeeds");
        assert_eq!(
            got_type.as_deref(),
            Some(content_type),
            "the {format} content type"
        );
        assert_eq!(
            got_disposition.as_deref(),
            Some(disposition),
            "the {format} disposition"
        );
    }

    let (status, value) = get_json(
        registration_app(&test_db),
        "/x/export/subscriptions?format=nope",
        Some(&token),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::BAD_REQUEST,
        "the unknown format is a 400"
    );
    assert_eq!(value["error"], "Unknown export format.");

    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn export_then_import_round_trip_between_two_users() {
    let formats = ["piped", "newpipe", "freetube", "takeout"];
    for format in formats {
        let test_db = TestDb::new().await;
        let token_a = register(registration_app(&test_db), "alice").await;
        let router = registration_app(&test_db);
        for channel_id in [CHANNEL_A, CHANNEL_B, CHANNEL_C] {
            let (status, _value) = subscribe(router.clone(), &token_a, channel_id).await;
            assert_eq!(status, StatusCode::OK, "alice subscribes to {channel_id}");
        }
        let (status, exported, _type, _disposition) = get_with_disposition(
            registration_app(&test_db),
            &format!("/x/export/subscriptions?format={format}"),
            Some(&token_a),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "alice exports in {format}");

        let token_b = register(registration_app(&test_db), "bob").await;
        let (status, value) = import_x(registration_app(&test_db), &token_b, &exported, true).await;
        assert_eq!(status, StatusCode::OK, "bob imports the {format} export");
        assert_eq!(value["imported"], 3, "bob stores all three channels");

        let (status, value) = subscriptions(registration_app(&test_db), &token_b).await;
        assert_eq!(status, StatusCode::OK);
        let items = value.as_array().expect("an array is returned");
        assert_eq!(items.len(), 3, "bob ends with the same three channels");
        let ids: Vec<String> = items
            .iter()
            .map(|item| item["url"].as_str().unwrap_or_default().to_string())
            .collect();
        for channel_id in [CHANNEL_A, CHANNEL_B, CHANNEL_C] {
            assert!(
                ids.contains(&format!("/channel/{channel_id}")),
                "bob has {channel_id}"
            );
        }
        test_db.drop_schema().await;
    }
}

#[tokio::test]
#[ignore = "requires test database"]
async fn export_uses_channel_id_when_no_name_is_known() {
    let test_db = TestDb::new().await;
    let token = register(registration_app(&test_db), "alice").await;
    let (status, _value) = subscribe(registration_app(&test_db), &token, CHANNEL_A).await;
    assert_eq!(status, StatusCode::OK);

    let (status, body, _type, _disposition) = get_with_disposition(
        registration_app(&test_db),
        "/x/export/subscriptions?format=piped",
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let value: serde_json::Value = serde_json::from_str(&body).expect("the export is JSON");
    let entry = &value["subscriptions"][0];
    assert_eq!(
        entry["name"], CHANNEL_A,
        "the channel id is the fallback name"
    );

    test_db.drop_schema().await;
}

#[tokio::test]
async fn import_and_export_without_database_return_the_accounts_disabled_404() {
    let (status, value) = post(
        app(&ServerConfig::default(), None),
        "/x/import/subscriptions",
        "[]",
        None,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::NOT_FOUND,
        "POST /x/import/subscriptions is 404"
    );
    assert_eq!(value["error"], NOT_ENABLED);

    let (status, _value) = get_json(
        app(&ServerConfig::default(), None),
        "/x/export/subscriptions?format=piped",
        None,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::NOT_FOUND,
        "GET /x/export/subscriptions is 404"
    );
}
