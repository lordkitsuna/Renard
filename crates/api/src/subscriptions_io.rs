//! The subscription import/export routes: `POST /x/import/subscriptions`
//! auto-detects the Piped, NewPipe, FreeTube (JSON or `.db`) and Google
//! Takeout CSV forms and a plain id list; `GET /x/export/subscriptions`
//! serves the same channels in those four formats.

use axum::body::Bytes;
use axum::extract::{Query, State};
use axum::http::HeaderMap;
use axum::http::HeaderName;
use axum::http::header;
use axum::response::IntoResponse;
use axum::response::Json;
use axum::response::Response;
use serde::Deserialize;
use serde::Serialize;

use extractor::Extractor;

use crate::accounts::{NOT_ENABLED, authenticate};
use crate::api_error::ApiError;
use crate::config::ApiState;
use crate::sub_formats;
use crate::sub_formats::{ExportChannel, FormatError};

const SERVICE: &str = "youtube";
const TOO_LARGE: &str = "Import file is too large.";
const UNRECOGNIZED: &str = "Unrecognized or empty import file.";
const UNKNOWN_FORMAT: &str = "Unknown export format.";

/// The `format` query of /x/export/subscriptions; absent means piped.
#[derive(Deserialize)]
pub(crate) struct ExportQuery {
    format: Option<String>,
}

/// The `override` query of /x/import/subscriptions; same semantics as the
/// /import flag (absent means merge into the existing list).
#[derive(Deserialize)]
pub(crate) struct ImportOverride {
    #[serde(default)]
    r#override: bool,
}

/// The JSON body of POST /x/import/subscriptions.
#[derive(Serialize)]
pub(crate) struct ImportSubscriptionsResponse {
    imported: u64,
    skipped: usize,
    format: String,
}

/// Import the account's subscriptions from a file in any supported format;
/// `override=true` replaces the existing list (same semantics as /import).
pub(crate) async fn import_subscriptions<E>(
    State(state): State<ApiState<E>>,
    headers: HeaderMap,
    query: Query<ImportOverride>,
    body: Bytes,
) -> Result<Json<ImportSubscriptionsResponse>, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    let Some(db) = &state.db else {
        return Err(ApiError::not_found(NOT_ENABLED).user_facing());
    };
    let (user, _session) = authenticate(&state, &headers).await?;
    if body.len() > sub_formats::MAX_IMPORT_BYTES {
        return Err(ApiError::invalid_request(TOO_LARGE).user_facing());
    }
    let text = std::str::from_utf8(&body)
        .map_err(|_| ApiError::invalid_request(UNRECOGNIZED).user_facing())?;
    let parsed = sub_formats::parse_subscription_import(text).map_err(|error| match error {
        FormatError::TooLarge => ApiError::invalid_request(TOO_LARGE).user_facing(),
        FormatError::Empty | FormatError::Unrecognized | FormatError::Malformed => {
            ApiError::invalid_request(UNRECOGNIZED).user_facing()
        }
    })?;
    let ids: Vec<String> = parsed
        .channels
        .iter()
        .map(|channel| channel.channel_id.clone())
        .collect();
    let imported = db
        .import_subscriptions(user.id, SERVICE, &ids, query.r#override)
        .await
        .map_err(|_| ApiError::unavailable("subscription storage failed").user_facing())?;
    Ok(Json(ImportSubscriptionsResponse {
        imported,
        skipped: parsed.skipped,
        format: format_name(parsed.format),
    }))
}

/// Export the account's subscriptions in the requested format.
pub(crate) async fn export_subscriptions<E>(
    State(state): State<ApiState<E>>,
    headers: HeaderMap,
    query: Query<ExportQuery>,
) -> Result<Response, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    let format = query.format.as_deref().unwrap_or("piped");
    if !matches!(format, "piped" | "newpipe" | "freetube" | "takeout") {
        return Err(ApiError::invalid_request(UNKNOWN_FORMAT).user_facing());
    }
    let Some(db) = &state.db else {
        return Err(ApiError::not_found(NOT_ENABLED).user_facing());
    };
    let (user, _session) = authenticate(&state, &headers).await?;
    let rows = db
        .list_subscriptions(user.id, SERVICE)
        .await
        .map_err(|_| ApiError::unavailable("subscription storage failed").user_facing())?;
    let channels: Vec<ExportChannel> = rows
        .iter()
        .map(|row| ExportChannel {
            channel_id: row.channel_id.clone(),
            // The display name falls back to the channel id when unknown.
            name: row.name.clone().unwrap_or(row.channel_id.clone()),
        })
        .collect();
    let Some((content_type, filename, body)) = export_parts(&channels, format) else {
        return Err(ApiError::invalid_request(UNKNOWN_FORMAT).user_facing());
    };
    let headers: [(HeaderName, String); 3] = [
        (header::CONTENT_TYPE, content_type.to_string()),
        (
            header::CONTENT_DISPOSITION,
            format!("attachment; filename=\"{filename}\""),
        ),
        (header::CACHE_CONTROL, "no-store".to_string()),
    ];
    Ok((headers, body).into_response())
}

/// The content type, filename and body of the subscriptions export in the
/// requested format (`piped`, `newpipe`, `freetube` or `takeout`), or
/// `None` for any other format name; the same table the /x export route
/// and the /ui export route serve.
pub fn export_parts(channels: &[ExportChannel], format: &str) -> Option<(String, String, String)> {
    Some(match format {
        "piped" => (
            "application/json; charset=utf-8".to_string(),
            "piped-subscriptions.json".to_string(),
            sub_formats::export_piped(channels),
        ),
        "newpipe" => (
            "application/json; charset=utf-8".to_string(),
            "newpipe-subscriptions.json".to_string(),
            sub_formats::export_newpipe(channels),
        ),
        "freetube" => (
            "text/plain; charset=utf-8".to_string(),
            "freetube-subscriptions.db".to_string(),
            sub_formats::export_freetube(channels),
        ),
        "takeout" => (
            "text/csv; charset=utf-8".to_string(),
            "subscriptions.csv".to_string(),
            sub_formats::export_takeout_csv(channels),
        ),
        _ => return None,
    })
}

/// The format name in the import response body.
fn format_name(format: sub_formats::ImportFormat) -> String {
    let name = match format {
        sub_formats::ImportFormat::PlainIds => "plainIds",
        sub_formats::ImportFormat::PipedOrNewPipe => "pipedOrNewPipe",
        sub_formats::ImportFormat::FreeTubeJson => "freeTubeJson",
        sub_formats::ImportFormat::FreeTubeDb => "freeTubeDb",
        sub_formats::ImportFormat::TakeoutCsv => "takeoutCsv",
    };
    name.to_string()
}
