//! The subscription import and export of the server-rendered UI: the
//! export downloads the session user's channels in the four formats the
//! /x export route serves, and the import uploads a file through a
//! CSRF-protected multipart form, both built on the same import parser
//! and export serializers as the /x routes.

use std::collections::HashMap;

use axum::extract::{Multipart, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use extractor::Extractor;
use maud::{Markup, html};

use api::PeerAddr;
use api::sub_formats::ExportChannel;
use api::{
    ApiError, ApiState, WebSession, WebSessionRejection, export_parts, request_origin_ok,
    sub_formats, verify_csrf,
};

use crate::subscriptions::{subscriptions_body, text};

/// The service the subscriptions are stored for (same as the /x routes).
const SERVICE: &str = "youtube";
/// The 404 text for an instance without an account database.
const NOT_ENABLED: &str = "Accounts are not enabled on this instance.";
/// The 403 text for a cross-site request.
const CROSS_SITE: &str = "Cross-site request rejected.";
/// The 403 text for a missing or wrong CSRF token.
const INVALID_CSRF: &str = "Invalid CSRF token.";
/// The 413 text for an oversized upload.
const TOO_LARGE: &str = "The request body is too large.";
/// The 400 text for a file the import core does not recognize.
const UNRECOGNIZED: &str = "Unrecognized or empty import file.";
/// The 400 text for a read failure of the uploaded form data.
const BAD_UPLOAD: &str = "The upload could not be read.";
/// The 400 text when no file field was uploaded.
const NO_FILE: &str = "No file was uploaded.";
/// The 400 text for an unknown export format.
const UNKNOWN_FORMAT: &str = "Unknown export format.";
/// The login redirect target for the subscription routes.
const LOGIN_TARGET: &str = "/ui/login?next=/ui/subscriptions";

/// The body of the subscription list page: the import notice (when the
/// query carries a valid count), the channel list, the export section with
/// one link per format, and the CSRF-protected import form.
pub fn subscriptions_page_body(
    rows: Vec<api::SubscriptionRow>,
    csrf: &str,
    imported: Option<u32>,
) -> Markup {
    let notice = match imported {
        Some(count) => html! {
            p class="sub-notice" { "Imported " (count) " channels." }
        },
        None => html! {},
    };
    html! {
        (notice)
        (subscriptions_body(rows, csrf))
        (export_section())
        (import_form(csrf))
    }
}

/// The export section of the subscription list page: one download link per
/// format, each pointing at `/ui/subscriptions/export?format=...`.
pub fn export_section() -> Markup {
    html! {
        section class="sub-export" {
            h2 { "Export" }
            p class="sub-export-links" {
                a href="/ui/subscriptions/export?format=piped" { "Piped JSON" }
                a href="/ui/subscriptions/export?format=newpipe" { "NewPipe JSON" }
                a href="/ui/subscriptions/export?format=freetube" { "FreeTube" }
                a href="/ui/subscriptions/export?format=takeout" { "Google Takeout CSV" }
            }
        }
    }
}

/// The import section of the subscription list page: the multipart form
/// with the hidden CSRF field and the file input, disabled from htmx
/// boosting because it posts a file.
pub fn import_form(csrf: &str) -> Markup {
    html! {
        section class="sub-import" {
            h2 { "Import" }
            form class="sub-import-form" method="post" action="/ui/subscriptions/import" enctype="multipart/form-data" hx-boost="false" {
                input type="hidden" name="csrf" value=(csrf) ;
                label { "Subscription file"
                    input type="file" name="file" accept=".json,.csv,.db,.txt,application/json,text/csv,text/plain" ;
                }
                button type="submit" { "Import" }
            }
        }
    }
}

/// `GET /ui/subscriptions/export?format=piped|newpipe|freetube|takeout`:
/// the session user's subscriptions in the requested format (absent means
/// piped), as an attachment download with the same body, content type and
/// filename the /x export route produces.
pub async fn export_page<E>(
    state: State<ApiState<E>>,
    session: Result<WebSession, WebSessionRejection>,
    query: Query<HashMap<String, String>>,
) -> Response
where
    E: Extractor + Send + Sync + 'static,
{
    let session = match session {
        Ok(session) => session,
        Err(WebSessionRejection::NotEnabled) => {
            return WebSessionRejection::NotEnabled.into_response();
        }
        Err(WebSessionRejection::Unauthorized) => return crate::pages::redirect(LOGIN_TARGET),
    };
    let Some(db) = &state.db else {
        return ApiError::not_found(NOT_ENABLED)
            .user_facing()
            .into_response();
    };
    let Ok(Some((user, _))) = db.session_user(&session.token_hash).await else {
        return crate::pages::redirect(LOGIN_TARGET);
    };
    let rows = match db.list_subscriptions(user.id, SERVICE).await {
        Ok(rows) => rows,
        Err(_) => {
            return ApiError::unavailable("subscription storage failed")
                .user_facing()
                .into_response();
        }
    };
    let channels: Vec<ExportChannel> = rows
        .iter()
        .map(|row| ExportChannel {
            channel_id: row.channel_id.clone(),
            // The display name falls back to the channel id when unknown.
            name: row.name.clone().unwrap_or(row.channel_id.clone()),
        })
        .collect();
    let format = query.get("format").map(String::as_str).unwrap_or("piped");
    let Some((content_type, filename, body)) = export_parts(&channels, format) else {
        return ApiError::invalid_request(UNKNOWN_FORMAT)
            .user_facing()
            .into_response();
    };
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, content_type),
            (
                header::CONTENT_DISPOSITION,
                format!("attachment; filename=\"{filename}\""),
            ),
        ],
        body,
    )
        .into_response()
}

/// `POST /ui/subscriptions/import`: the multipart form upload of a
/// subscription file, with the same checks as the subscribe form in the
/// same order: the database, the body size (the route's body limit), the
/// Origin or Referer, the cookie session, and the constant-time CSRF
/// match; the file is then parsed by the same import core as the /x
/// route and imported for the session user (idempotent), and a success
/// redirects to the list page with the newly added count.
pub async fn import_post<E>(
    state: State<ApiState<E>>,
    session: Result<WebSession, WebSessionRejection>,
    peer: PeerAddr,
    headers: HeaderMap,
    mut multipart: Multipart,
) -> Response
where
    E: Extractor + Send + Sync + 'static,
{
    if state.db.is_none() {
        return ApiError::not_found(NOT_ENABLED)
            .user_facing()
            .into_response();
    }
    if !request_origin_ok(&headers, peer) {
        return text(StatusCode::FORBIDDEN, CROSS_SITE);
    }
    let session = match session {
        Ok(session) => session,
        Err(WebSessionRejection::NotEnabled) => {
            return ApiError::not_found(NOT_ENABLED)
                .user_facing()
                .into_response();
        }
        Err(WebSessionRejection::Unauthorized) => return crate::pages::redirect(LOGIN_TARGET),
    };
    // The fields are read only after the checks above; the body size is
    // capped by the route's body limit, which rejects oversized uploads.
    let mut csrf: Option<String> = None;
    let mut file: Option<Vec<u8>> = None;
    'fields: while let Ok(Some(field)) = multipart.next_field().await {
        let name = field.name().unwrap_or_default().to_string();
        match name.as_str() {
            "csrf" => {
                let Ok(value) = field.text().await else {
                    break 'fields;
                };
                csrf = Some(value);
            }
            "file" => {
                let Ok(bytes) = field.bytes().await else {
                    break 'fields;
                };
                file = Some(bytes.into());
            }
            _ => {}
        }
    }
    let read_error = || text(StatusCode::BAD_REQUEST, BAD_UPLOAD);
    if csrf.is_none() || file.is_none() {
        if file.is_none() && csrf.is_some() {
            return text(StatusCode::BAD_REQUEST, NO_FILE);
        }
        return read_error();
    }
    let csrf = csrf.expect("checked above");
    if !verify_csrf(&session, &csrf) {
        return text(StatusCode::FORBIDDEN, INVALID_CSRF);
    }
    let file = file.expect("checked above");
    if file.len() > sub_formats::MAX_IMPORT_BYTES {
        return text(StatusCode::PAYLOAD_TOO_LARGE, TOO_LARGE);
    }
    let Ok(content) = std::str::from_utf8(&file) else {
        return text(StatusCode::BAD_REQUEST, UNRECOGNIZED);
    };
    let parsed = match sub_formats::parse_subscription_import(content) {
        Ok(parsed) => parsed,
        Err(error) => {
            return match error {
                sub_formats::FormatError::TooLarge => {
                    text(StatusCode::PAYLOAD_TOO_LARGE, TOO_LARGE)
                }
                sub_formats::FormatError::Empty
                | sub_formats::FormatError::Unrecognized
                | sub_formats::FormatError::Malformed => {
                    text(StatusCode::BAD_REQUEST, UNRECOGNIZED)
                }
            };
        }
    };
    let db = state.db.as_ref().expect("the database was checked above");
    let Ok(Some((user, _))) = db.session_user(&session.token_hash).await else {
        return crate::pages::redirect(LOGIN_TARGET);
    };
    let ids: Vec<String> = parsed
        .channels
        .iter()
        .map(|channel| channel.channel_id.clone())
        .collect();
    let imported = match db.import_subscriptions(user.id, SERVICE, &ids, false).await {
        Ok(imported) => imported,
        Err(_) => {
            return ApiError::unavailable("subscription storage failed")
                .user_facing()
                .into_response();
        }
    };
    crate::pages::redirect(&format!("/ui/subscriptions?imported={imported}")).into_response()
}
