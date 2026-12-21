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
    ApiError, ApiState, TwitchImportResponse, WebSession, WebSessionRejection, export_parts,
    request_origin_ok, sub_formats, verify_csrf,
};

use crate::subscriptions::{subscriptions_body, text};

/// The service the subscriptions are stored for (same as the /x routes).
const SERVICE: &str = "youtube";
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

/// A one-shot notice shown above the subscription list, set through the
/// redirect query of the import handlers.
pub enum ImportNotice {
    /// The YouTube file import added this many channels.
    Youtube(u32),
    /// The Twitch paste import reported this result.
    Twitch(TwitchImportResponse),
}

/// Reads the one-shot import notice from the page query: `imported=N` for
/// the file import, or `added=N&existing=M&notFound=a,b` for the Twitch
/// paste import.
pub fn import_notice(query: &HashMap<String, String>) -> Option<ImportNotice> {
    if let Some(count) = query
        .get("imported")
        .and_then(|value| value.parse::<u32>().ok())
    {
        return Some(ImportNotice::Youtube(count));
    }
    let added = query.get("added")?.parse::<usize>().ok()?;
    let not_found = query
        .get("notFound")
        .filter(|value| !value.is_empty())
        .map(|value| value.split(',').map(str::to_string).collect())
        .unwrap_or_default();
    Some(ImportNotice::Twitch(TwitchImportResponse {
        added,
        existing: query
            .get("existing")
            .and_then(|value| value.parse::<usize>().ok())
            .unwrap_or(0),
        not_found,
    }))
}

/// The body of the subscription list page: the import notice (when the
/// query carries a valid count), the channel list, the export section with
/// one link per format, the CSRF-protected import form and the Twitch
/// follow form.
pub fn subscriptions_page_body(
    rows: Vec<api::SubscriptionRow>,
    csrf: &str,
    notice: Option<ImportNotice>,
) -> Markup {
    let notice = match notice {
        Some(ImportNotice::Youtube(count)) => html! {
            p class="sub-notice" { "Imported " (count) " channels." }
        },
        Some(ImportNotice::Twitch(result)) => {
            let mut line = format!(
                "Twitch import: added {}, already followed {}",
                result.added, result.existing
            );
            if !result.not_found.is_empty() {
                line.push_str(", not found: ");
                line.push_str(&result.not_found.join(", "));
            }
            html! {
                p class="sub-notice" { (line) }
            }
        }
        None => html! {},
    };
    html! {
        (notice)
        (subscriptions_body(rows, csrf))
        (export_section())
        (import_form(csrf))
        (twitch_import_form(csrf))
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

/// The Twitch section of the subscription list page: the CSRF-protected
/// paste form. Entries are Twitch logins, @handles or channel URLs, one
/// per line; they are stored as follows of service `twitch`, which the
/// Piped-compatible endpoints never show.
pub fn twitch_import_form(csrf: &str) -> Markup {
    html! {
        section class="sub-import sub-import-twitch" {
            h2 { "Import Twitch follows" }
            form class="sub-import-form" method="post" action="/ui/import/twitch" hx-boost="false" {
                input type="hidden" name="csrf" value=(csrf) ;
                label class="sub-import-stack" {
                    "Twitch channels, one per line (logins or full twitch.tv links)"
                    textarea name="logins" rows="6" spellcheck="false" {
                    }
                }
                // ux-5: the old "Follow on Twitch" read as acting on the
                // Twitch account; this only adds them to the list here.
                button type="submit" { "Add to my follows" }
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
        Err(WebSessionRejection::NotEnabled) => return crate::pages::not_enabled_page(),
        Err(WebSessionRejection::Unauthorized) => return crate::pages::redirect(LOGIN_TARGET),
    };
    let Some(db) = &state.db else {
        return crate::pages::not_enabled_page();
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
        return crate::pages::not_enabled_page();
    }
    let trust = state.limits.trust_forwarded_for();
    if !request_origin_ok(&headers, peer, trust) {
        return text(StatusCode::FORBIDDEN, CROSS_SITE);
    }
    let session = match session {
        Ok(session) => session,
        Err(WebSessionRejection::NotEnabled) => return crate::pages::not_enabled_page(),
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

/// The 400 text for a paste with too many entries.
const TOO_MANY_LOGINS: &str = "At most 500 Twitch logins per import.";
/// The largest paste accepted by the web form (same as the /x route).
const MAX_TWITCH_LOGINS: usize = 500;

/// `POST /ui/import/twitch`: the paste form of Twitch follows, with the
/// same checks as the file import in the same order (body size via the
/// default limit, Origin or Referer, session, CSRF). The entries are split
/// on commas and line breaks, resolved against Twitch by the shared import
/// helper, stored as follows of service `twitch`, and a success redirects
/// to the list page with the counts and the unresolved entries.
pub async fn twitch_import_post<E>(
    state: State<ApiState<E>>,
    session: Result<WebSession, WebSessionRejection>,
    peer: PeerAddr,
    headers: HeaderMap,
    form: axum::Form<HashMap<String, String>>,
) -> Response
where
    E: Extractor + Send + Sync + 'static,
{
    if state.db.is_none() {
        return crate::pages::not_enabled_page();
    }
    let trust = state.limits.trust_forwarded_for();
    if !request_origin_ok(&headers, peer, trust) {
        return text(StatusCode::FORBIDDEN, CROSS_SITE);
    }
    let session = match session {
        Ok(session) => session,
        Err(WebSessionRejection::NotEnabled) => return crate::pages::not_enabled_page(),
        Err(WebSessionRejection::Unauthorized) => return crate::pages::redirect(LOGIN_TARGET),
    };
    if !verify_csrf(
        &session,
        form.get("csrf").map(String::as_str).unwrap_or_default(),
    ) {
        return text(StatusCode::FORBIDDEN, INVALID_CSRF);
    }
    let logins: Vec<String> = form
        .get("logins")
        .map(|value| {
            value
                .split(['\r', '\n', ','])
                .map(str::trim)
                .filter(|entry| !entry.is_empty())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    if logins.len() > MAX_TWITCH_LOGINS {
        return text(StatusCode::BAD_REQUEST, TOO_MANY_LOGINS);
    }
    let db = state.db.as_ref().expect("the database was checked above");
    let Ok(Some((user, _))) = db.session_user(&session.token_hash).await else {
        return crate::pages::redirect(LOGIN_TARGET);
    };
    let result = match api::import_twitch_follows(&state, db, user.id, &logins).await {
        Ok(result) => result,
        Err(error) => return error.into_response(),
    };
    let mut target = format!(
        "/ui/subscriptions?added={}&existing={}",
        result.added, result.existing
    );
    if !result.not_found.is_empty() {
        target.push_str(&format!(
            "&notFound={}",
            crate::urlenc::url_encode(&result.not_found.join(","))
        ));
    }
    crate::pages::redirect(&target).into_response()
}
