//! The GET /config endpoint: Piped's `configResponse` field set.

use axum::Router;
use axum::extract::State;
use axum::response::Json;
use axum::routing::get;

/// The state of the public API.
#[derive(Clone)]
pub struct ApiState {
    /// The base of the proxy URLs handed out in API responses.
    pub public_url_proxy_base: String,
}

/// The GET /config response.
///
/// The field set of Piped's `configResponse` (Constants.java:189-198): the
/// `frontend.*` properties (`statusPageUrl`, `donationUrl`) plus
/// `imageProxyUrl`, `countries`, `s3Enabled` and `registrationDisabled`.
#[derive(Debug, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConfigResponse {
    donation_url: Option<String>,
    status_page_url: Option<String>,
    image_proxy_url: String,
    s3_enabled: bool,
    registration_disabled: bool,
    countries: Option<Vec<String>>,
}

impl ConfigResponse {
    /// The response of this deployment: `imageProxyUrl` points at the local
    /// proxy; the unsupported URL fields are null, `registrationDisabled` is
    /// true (accounts arrive in phase 4) and every other boolean is false.
    pub fn new(image_proxy_url: String) -> Self {
        Self {
            donation_url: None,
            status_page_url: None,
            image_proxy_url,
            s3_enabled: false,
            registration_disabled: true,
            countries: None,
        }
    }
}

/// The GET /config handler.
async fn config(State(state): State<ApiState>) -> Json<ConfigResponse> {
    Json(ConfigResponse::new(state.public_url_proxy_base.clone()))
}

/// The axum router of the public API.
pub fn router(state: ApiState) -> Router {
    Router::new()
        .route("/config", get(config))
        .with_state(state)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn json_fields_match_piped() {
        let response = ConfigResponse::new("https://ex.com/proxy".to_string());
        let value: serde_json::Value = serde_json::to_value(&response).expect("serializes");
        let object = value.as_object().expect("the response is a JSON object");
        let keys = object.keys().cloned().collect::<BTreeSet<_>>();
        let expected = [
            "countries",
            "donationUrl",
            "imageProxyUrl",
            "registrationDisabled",
            "s3Enabled",
            "statusPageUrl",
        ];
        assert_eq!(
            keys,
            expected
                .map(String::from)
                .into_iter()
                .collect::<BTreeSet<_>>(),
            "the JSON key set equals Piped's /config field set"
        );
        assert_eq!(
            object.get("imageProxyUrl"),
            Some(&serde_json::Value::String(
                "https://ex.com/proxy".to_string()
            )),
            "imageProxyUrl is the given base"
        );
        assert_eq!(
            object.get("registrationDisabled"),
            Some(&serde_json::Value::Bool(true)),
            "registration is disabled until phase 4"
        );
    }
}
