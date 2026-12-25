use axum::body::to_bytes;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::response::Json;
use axum::response::Response;
use extractor::ExtractError;
use serde_json::{Value, json};

use super::with_code;
use crate::api_error::ApiError;

/// `response` after [`with_code`]: its status and JSON body.
async fn coded(response: Response) -> (StatusCode, Value) {
    let response = with_code(response).await;
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 4096)
        .await
        .expect("the body reads");
    (status, serde_json::from_slice(&bytes).expect("JSON"))
}

#[tokio::test]
async fn a_code_names_the_cause_whatever_the_error_field_holds() {
    let automod = (
        StatusCode::UNPROCESSABLE_ENTITY,
        Json(json!({ "error": "unprocessable", "dropReason": ["x"] })),
    );
    let bot_check = ExtractError::unavailable("Sign in to confirm you're not a bot");
    let send_limit = ApiError::conflict(StatusCode::TOO_MANY_REQUESTS, "slow down");
    let cases = [
        (
            ApiError::unauthorized("no session")
                .user_facing()
                .into_response(),
            StatusCode::UNAUTHORIZED,
            "login_required",
        ),
        (
            ApiError::invalid_request("bad")
                .user_facing()
                .into_response(),
            StatusCode::BAD_REQUEST,
            "invalid_request",
        ),
        (
            ApiError::from(bot_check).into_response(),
            StatusCode::INTERNAL_SERVER_ERROR,
            "bot_check",
        ),
        (
            ApiError::from(ExtractError::CredentialsRejected).into_response(),
            StatusCode::INTERNAL_SERVER_ERROR,
            "youtube_session_expired",
        ),
        (
            send_limit.into_response(),
            StatusCode::TOO_MANY_REQUESTS,
            "too_many_requests",
        ),
        (
            automod.into_response(),
            StatusCode::UNPROCESSABLE_ENTITY,
            "unprocessable",
        ),
    ];
    for (response, status, code) in cases {
        let (answered, body) = coded(response).await;
        assert_eq!(answered, status, "{code}: the status is unchanged");
        assert_eq!(body["code"], code, "{body}");
        assert!(body["error"].is_string(), "`error` stays: {body}");
    }
}

#[tokio::test]
async fn an_answer_without_an_error_field_stays_as_it_is() {
    let pending = json!({ "status": "pending" });
    let response = (StatusCode::TOO_MANY_REQUESTS, Json(pending.clone())).into_response();
    let (_, body) = coded(response).await;
    assert_eq!(body, pending, "a pending Twitch link is not an error");
}
