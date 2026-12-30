//! A signed-in user's own playlists in the web UI (2026-12-06): the
//! `/ui/playlists` list with the create form, the local playlist page
//! (`/ui/playlist/<uuid>`, public by link like Piped) with the owner's
//! edit, delete and remove-video forms, and the "Save to playlist" form of
//! the watch page. The operations live in the API crate, shared with the
//! Piped `/user/playlists/*` routes.

use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{Html, IntoResponse, Response};
use extractor::Extractor;
use maud::{Markup, html};
use model::video_id::VideoId;
use uuid::Uuid;

use api::{
    ApiState, PeerAddr, PlaylistOpError, PublicUserPlaylist, UserPlaylist, UserPlaylistVideo,
    WebSession, WebSessionRejection, parse_form,
};

use crate::api_keys::{FormPolicy, form_checks_with, render, session_user_id};
use crate::card::{CardItem, PlaylistCard, item_card, playlist_card, stream_kind};
use crate::layout::{SessionView, layout};
use crate::urlenc::url_encode;
use crate::youtube_cookies::Notice;

/// The largest button-form post (CSRF plus a few short fields).
const MAX_FORM_BODY: usize = 4096;
/// The largest edit post: a 100-character name and a 1000-character
/// description, percent-encoded UTF-8, plus the CSRF field.
const MAX_EDIT_BODY: usize = 16 * 1024;
/// Where a signed-out visitor returns after signing in.
const LIST_PAGE: &str = "/ui/playlists";

/// Whether `id` is a local playlist id: a hyphenated UUID (36 characters),
/// a shape no YouTube playlist id has.
pub(crate) fn local_playlist_id(id: &str) -> Option<Uuid> {
    (id.len() == 36).then(|| Uuid::parse_str(id).ok()).flatten()
}

fn notice_markup(notice: Option<&Notice>) -> Option<Markup> {
    notice.map(|notice| {
        let class = if notice.ok {
            "form-notice"
        } else {
            "form-error"
        };
        html! { p class=(class) role="status" { (notice.text) } }
    })
}

fn failure(error: PlaylistOpError) -> Notice {
    Notice {
        ok: false,
        text: error.message().to_owned(),
    }
}

/// The body of `/ui/playlists`: the heading, the outcome of the last post,
/// the user's playlists as cards, and the create form.
pub(crate) fn list_body(playlists: &[UserPlaylist], csrf: &str, notice: Option<&Notice>) -> Markup {
    html! {
        h1 { "Your playlists" }
        @if let Some(notice) = notice_markup(notice) { (notice) }
        @if playlists.is_empty() {
            p class="user-playlists-empty" {
                "No playlists yet. Create one here, or use \"Save to playlist\" on a video."
            }
        } @else {
            div class="results" {
                @for playlist in playlists {
                    (playlist_card(&PlaylistCard {
                        title: playlist.name.clone(),
                        thumbnail: playlist.thumbnail.clone().filter(|t| !t.is_empty()),
                        uploader: None,
                        videos: playlist.video_count,
                        url: Some(format!("/ui/playlist/{}", playlist.id)),
                    }))
                }
            }
        }
        form class="user-playlists-create" method="post" action=(LIST_PAGE) hx-boost="false" {
            input type="hidden" name="csrf" value=(csrf) ;
            label {
                "New playlist "
                input type="text" name="name" required maxlength="100" autocomplete="off" ;
            }
            button type="submit" { "Create" }
        }
    }
}

/// The "Save to playlist" form of the watch page. With playlists it offers
/// them in a list plus a link to manage them; without, a name field that
/// creates the first one. It posts through htmx and is swapped in place
/// (with the outcome), so a playing video keeps playing.
pub(crate) fn save_form(
    csrf: &str,
    video: &str,
    playlists: &[UserPlaylist],
    notice: Option<&Notice>,
) -> Markup {
    html! {
        form class="save-to-playlist" method="post" action="/ui/playlists/add"
            hx-post="/ui/playlists/add" hx-target="this" hx-swap="outerHTML" {
            input type="hidden" name="csrf" value=(csrf) ;
            input type="hidden" name="v" value=(video) ;
            @if playlists.is_empty() {
                label {
                    "Save to a new playlist "
                    input type="text" name="new_name" required maxlength="100"
                        autocomplete="off" placeholder="Playlist name" ;
                }
                button type="submit" { "Create and save" }
            } @else {
                label {
                    "Save to "
                    select name="playlist" {
                        @for playlist in playlists {
                            option value=(playlist.id) { (playlist.name) }
                        }
                    }
                }
                button type="submit" { "Save" }
                a class="save-to-playlist-manage" href=(LIST_PAGE) { "Manage playlists" }
            }
            @if let Some(notice) = notice_markup(notice) { (notice) }
        }
    }
}

/// The card of one video of a local playlist, linking the watch page with
/// the playlist in `list`.
fn video_card(video: &UserPlaylistVideo, playlist: Uuid) -> Markup {
    let duration = video.duration.unwrap_or(-1);
    item_card(&CardItem {
        kind: stream_kind(false, duration),
        title: video
            .title
            .clone()
            .unwrap_or_else(|| video.video_id.clone()),
        url: format!(
            "/ui/watch?v={}&list={playlist}",
            url_encode(&video.video_id)
        ),
        thumbnail: video.thumbnail_url.clone().filter(|t| !t.is_empty()),
        channel_name: video.uploader_name.clone(),
        channel_url: video
            .uploader_url
            .as_deref()
            .and_then(|url| url.rsplit('/').find(|segment| !segment.is_empty()))
            .map(|channel| format!("/ui/channel/{channel}")),
        duration_secs: u64::try_from(duration).ok(),
        views: None,
        published_text: None,
        live_viewers: None,
    })
}

/// The owner's forms of a local playlist: rename and describe, delete.
fn owner_forms(header: &PublicUserPlaylist, csrf: &str) -> Markup {
    let id = header.id;
    html! {
        details class="user-playlist-manage" {
            summary { "Edit playlist" }
            form method="post" action=(format!("/ui/playlist/{id}/edit")) hx-boost="false" {
                input type="hidden" name="csrf" value=(csrf) ;
                label {
                    "Name "
                    input type="text" name="name" required maxlength="100"
                        value=(header.name) autocomplete="off" ;
                }
                label {
                    "Description "
                    textarea name="description" maxlength="1000" rows="3" { (header.description) }
                }
                button type="submit" { "Save changes" }
            }
            form method="post" action=(format!("/ui/playlist/{id}/delete")) hx-boost="false" {
                input type="hidden" name="csrf" value=(csrf) ;
                label {
                    input type="checkbox" name="confirm" value="1" required ;
                    " Yes, delete this playlist and its list of videos"
                }
                button type="submit" class="danger" { "Delete playlist" }
            }
        }
    }
}

/// The body of a local playlist page. `owner_csrf` is set for its owner,
/// who also gets the edit forms and a remove button per video.
pub(crate) fn local_body(
    header: &PublicUserPlaylist,
    videos: &[UserPlaylistVideo],
    owner_csrf: Option<&str>,
    notice: Option<&Notice>,
) -> Markup {
    let id = header.id;
    html! {
        header class="playlist-header" {
            h1 class="playlist-title" { (header.name) }
            span class="playlist-uploader" { "by " (header.uploader) }
            " "
            span class="playlist-count" {
                (crate::format::format_count_noun(
                    u64::try_from(header.video_count).unwrap_or(0),
                    "video",
                    "videos",
                ))
            }
            @if !header.description.is_empty() {
                div class="playlist-desc" { (header.description) }
            }
            @if let Some(first) = videos.first() {
                p class="playlist-play" {
                    a class="button-primary"
                        href=(format!("/ui/watch?v={}&list={id}", url_encode(&first.video_id))) {
                        "▶ Play all"
                    }
                }
            }
            @if let Some(notice) = notice_markup(notice) { (notice) }
            @if let Some(csrf) = owner_csrf {
                div class="playlist-actions" { (owner_forms(header, csrf)) }
            }
        }
        @if videos.is_empty() {
            p class="user-playlists-empty" {
                "No videos yet. Use \"Save to playlist\" on a video to add one."
            }
        }
        div class="results" {
            @for video in videos {
                div class="user-playlist-item" {
                    (video_card(video, id))
                    @if let Some(csrf) = owner_csrf {
                        form class="user-playlist-remove" method="post"
                            action=(format!("/ui/playlist/{id}/remove")) hx-boost="false" {
                            input type="hidden" name="csrf" value=(csrf) ;
                            input type="hidden" name="position" value=(video.position) ;
                            input type="hidden" name="v" value=(video.video_id) ;
                            button type="submit" { "Remove" }
                        }
                    }
                }
            }
        }
    }
}

fn not_found(view: Option<&SessionView>) -> Response {
    (
        StatusCode::NOT_FOUND,
        Html(
            layout(
                "Playlist not found",
                view,
                "",
                html! {
                    h1 { "Playlist not found" }
                    p { "The playlist does not exist or was deleted." }
                },
            )
            .into_string(),
        ),
    )
        .into_response()
}

fn unavailable(view: Option<&SessionView>, error: PlaylistOpError) -> Response {
    (
        StatusCode::SERVICE_UNAVAILABLE,
        Html(
            layout(
                "Playlists",
                view,
                "",
                html! {
                    h1 { "Playlists" }
                    p { (error.message()) }
                },
            )
            .into_string(),
        ),
    )
        .into_response()
}

/// The local playlist page, for anyone with the link; its owner (by the
/// cookie session) also gets the management forms.
pub(crate) async fn local_playlist_page<E>(
    state: &ApiState<E>,
    session: Option<&WebSession>,
    id: Uuid,
    notice: Option<&Notice>,
) -> Response
where
    E: Extractor + Send + Sync + 'static,
{
    let view = session.map(SessionView::from_session);
    let (header, videos) = match api::public_user_playlist(state, id).await {
        Ok(Some(found)) => found,
        Ok(None) => return not_found(view.as_ref()),
        Err(error) => return unavailable(view.as_ref(), error),
    };
    let mut owner_csrf = None;
    if let Some(session) = session
        && let Some(user) = session_user_id(state, session).await
        && api::user_owns_playlist(state, user, id).await == Ok(true)
    {
        owner_csrf = Some(session.csrf.as_str());
    }
    Html(
        layout(
            &header.name,
            view.as_ref(),
            "",
            local_body(&header, &videos, owner_csrf, notice),
        )
        .into_string(),
    )
    .into_response()
}

/// The watch page's save form for the signed-in `session`, or `None`
/// without an account database or when the lookup fails.
pub(crate) async fn watch_save_form<E>(
    state: &ApiState<E>,
    session: &WebSession,
    video: &str,
) -> Option<Markup> {
    state.db.as_ref()?;
    let user = session_user_id(state, session).await?;
    let playlists = api::user_playlist_list(state, user).await.ok()?;
    Some(save_form(&session.csrf, video, &playlists, None))
}

async fn list_page<E>(
    state: &ApiState<E>,
    session: &WebSession,
    user: Uuid,
    notice: Option<&Notice>,
) -> Response {
    match api::user_playlist_list(state, user).await {
        Ok(playlists) => render(
            session,
            "Your playlists",
            list_body(&playlists, &session.csrf, notice),
        ),
        Err(error) => unavailable(Some(&SessionView::from_session(session)), error),
    }
}

/// `GET /ui/playlists`: the signed-in user's playlists and the create form.
pub async fn playlists_page<E>(
    state: State<ApiState<E>>,
    session: Result<WebSession, WebSessionRejection>,
) -> Response
where
    E: Extractor + Send + Sync + 'static,
{
    let session = match session {
        Ok(session) => session,
        Err(WebSessionRejection::Unavailable) => return crate::pages::unavailable_page(),
        Err(WebSessionRejection::NotEnabled) => return crate::pages::not_enabled_page(),
        Err(WebSessionRejection::Unauthorized) => {
            return crate::pages::redirect(&format!("/ui/login?next={LIST_PAGE}"));
        }
    };
    let Some(user) = session_user_id(&state, &session).await else {
        return crate::pages::redirect(&format!("/ui/login?next={LIST_PAGE}"));
    };
    list_page(&state, &session, user, None).await
}

/// `POST /ui/playlists`: create a playlist, then show it.
pub async fn create_post<E>(
    state: State<ApiState<E>>,
    session: Result<WebSession, WebSessionRejection>,
    peer: PeerAddr,
    headers: HeaderMap,
    body: Bytes,
) -> Response
where
    E: Extractor + Send + Sync + 'static,
{
    let fields = parse_form(&String::from_utf8_lossy(&body));
    let policy = FormPolicy {
        max_body: MAX_FORM_BODY,
        next: LIST_PAGE,
    };
    let (session, user) =
        match form_checks_with(&state, session, peer, &headers, &body, &fields, policy).await {
            Ok(verified) => verified,
            Err(response) => return *response,
        };
    let name = fields.get("name").map(String::as_str).unwrap_or_default();
    match api::user_playlist_create(&state, user, name).await {
        Ok(id) => crate::pages::redirect(&format!("/ui/playlist/{id}")),
        Err(error) => list_page(&state, &session, user, Some(&failure(error))).await,
    }
}

/// Adds the video of an add post to the chosen (or a newly created)
/// playlist; the outcome names the playlist.
async fn add_video<E>(
    state: &ApiState<E>,
    user: Uuid,
    fields: &std::collections::HashMap<String, String>,
    video: &VideoId,
) -> Notice
where
    E: Extractor + Send + Sync + 'static,
{
    let chosen = fields
        .get("playlist")
        .map(|id| id.trim())
        .filter(|id| !id.is_empty());
    let target = match chosen {
        Some(id) => local_playlist_id(id).ok_or(PlaylistOpError::NotFound),
        None => {
            let name = fields.get("new_name").map(String::as_str).unwrap_or("");
            api::user_playlist_create(state, user, name).await
        }
    };
    let result = match target {
        Ok(playlist) => api::user_playlist_add_video(state, user, playlist, video.as_str())
            .await
            .map(|()| playlist),
        Err(error) => Err(error),
    };
    match result {
        Ok(playlist) => {
            let name = api::user_playlist_list(state, user)
                .await
                .ok()
                .and_then(|all| all.into_iter().find(|p| p.id == playlist))
                .map(|p| p.name)
                .unwrap_or_else(|| "the playlist".to_owned());
            Notice {
                ok: true,
                text: format!("Saved to \u{201c}{name}\u{201d}."),
            }
        }
        Err(error) => failure(error),
    }
}

/// `POST /ui/playlists/add`: save the video `v` to `playlist`, or to a new
/// playlist named `new_name`. From htmx it answers with the save form
/// itself (outcome included); without JavaScript it returns to the video,
/// or shows the error on a small page.
pub async fn add_post<E>(
    state: State<ApiState<E>>,
    session: Result<WebSession, WebSessionRejection>,
    peer: PeerAddr,
    headers: HeaderMap,
    body: Bytes,
) -> Response
where
    E: Extractor + Send + Sync + 'static,
{
    let fields = parse_form(&String::from_utf8_lossy(&body));
    let policy = FormPolicy {
        max_body: MAX_FORM_BODY,
        next: LIST_PAGE,
    };
    let (session, user) =
        match form_checks_with(&state, session, peer, &headers, &body, &fields, policy).await {
            Ok(verified) => verified,
            Err(response) => return *response,
        };
    let raw_video = fields.get("v").map(String::as_str).unwrap_or_default();
    let Ok(video) = VideoId::try_new(raw_video) else {
        return crate::subscriptions::text(
            StatusCode::BAD_REQUEST,
            PlaylistOpError::BadVideo.message(),
        );
    };
    let notice = add_video(&state, user, &fields, &video).await;
    let watch = format!("/ui/watch?v={}", url_encode(video.as_str()));
    if headers.contains_key("hx-request") {
        let playlists = api::user_playlist_list(&state, user)
            .await
            .unwrap_or_default();
        return Html(
            save_form(&session.csrf, video.as_str(), &playlists, Some(&notice)).into_string(),
        )
        .into_response();
    }
    if notice.ok {
        return crate::pages::redirect(&watch);
    }
    render(
        &session,
        "Save to playlist",
        html! {
            h1 { "Save to playlist" }
            (notice_markup(Some(&notice)).unwrap_or_default())
            p { a href=(watch) { "Back to the video" } }
        },
    )
}

/// The checks of the owner forms on `/ui/playlist/<id>/...`: a local id
/// and the common form checks. On success, the session, its user and the
/// playlist id.
async fn owner_checks<E>(
    state: &ApiState<E>,
    session: Result<WebSession, WebSessionRejection>,
    peer: PeerAddr,
    headers: &HeaderMap,
    body: &Bytes,
    fields: &std::collections::HashMap<String, String>,
    (id, max_body): (&str, usize),
) -> Result<(WebSession, Uuid, Uuid), Box<Response>>
where
    E: Extractor + Send + Sync + 'static,
{
    let Some(playlist) = local_playlist_id(id) else {
        return Err(Box::new(not_found(None)));
    };
    let policy = FormPolicy {
        max_body,
        next: LIST_PAGE,
    };
    let (session, user) =
        form_checks_with(state, session, peer, headers, body, fields, policy).await?;
    Ok((session, user, playlist))
}

/// The answer to an owner form: back to the playlist on success, else the
/// playlist page with the error (its plain 404 when the playlist is gone).
async fn after_owner_post<E>(
    state: &ApiState<E>,
    session: &WebSession,
    playlist: Uuid,
    result: Result<(), PlaylistOpError>,
) -> Response
where
    E: Extractor + Send + Sync + 'static,
{
    match result {
        Ok(()) => crate::pages::redirect(&format!("/ui/playlist/{playlist}")),
        Err(error) => {
            local_playlist_page(state, Some(session), playlist, Some(&failure(error))).await
        }
    }
}

/// `POST /ui/playlist/<id>/edit`: rename the playlist and set its
/// description.
pub async fn edit_post<E>(
    state: State<ApiState<E>>,
    session: Result<WebSession, WebSessionRejection>,
    peer: PeerAddr,
    Path(id): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Response
where
    E: Extractor + Send + Sync + 'static,
{
    let fields = parse_form(&String::from_utf8_lossy(&body));
    let (session, user, playlist) = match owner_checks(
        &state,
        session,
        peer,
        &headers,
        &body,
        &fields,
        (&id, MAX_EDIT_BODY),
    )
    .await
    {
        Ok(verified) => verified,
        Err(response) => return *response,
    };
    let name = fields.get("name").map(String::as_str).unwrap_or_default();
    let description = fields
        .get("description")
        .map(String::as_str)
        .unwrap_or_default();
    let result = api::user_playlist_edit(&state, user, playlist, name, description).await;
    after_owner_post(&state, &session, playlist, result).await
}

/// `POST /ui/playlist/<id>/delete`: delete the playlist (only with the
/// `confirm` box ticked), then back to the list.
pub async fn delete_post<E>(
    state: State<ApiState<E>>,
    session: Result<WebSession, WebSessionRejection>,
    peer: PeerAddr,
    Path(id): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Response
where
    E: Extractor + Send + Sync + 'static,
{
    let fields = parse_form(&String::from_utf8_lossy(&body));
    let (session, user, playlist) = match owner_checks(
        &state,
        session,
        peer,
        &headers,
        &body,
        &fields,
        (&id, MAX_FORM_BODY),
    )
    .await
    {
        Ok(verified) => verified,
        Err(response) => return *response,
    };
    if fields.get("confirm").map(String::as_str) != Some("1") {
        let notice = Notice {
            ok: false,
            text: "Tick the box to confirm the deletion.".to_owned(),
        };
        return local_playlist_page(&state, Some(&session), playlist, Some(&notice)).await;
    }
    match api::user_playlist_delete(&state, user, playlist).await {
        Ok(()) => crate::pages::redirect(LIST_PAGE),
        Err(error) => after_owner_post(&state, &session, playlist, Err(error)).await,
    }
}

/// `POST /ui/playlist/<id>/remove`: remove the video at `position`, only
/// while it is still `v` there.
pub async fn remove_post<E>(
    state: State<ApiState<E>>,
    session: Result<WebSession, WebSessionRejection>,
    peer: PeerAddr,
    Path(id): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Response
where
    E: Extractor + Send + Sync + 'static,
{
    let fields = parse_form(&String::from_utf8_lossy(&body));
    let (session, user, playlist) = match owner_checks(
        &state,
        session,
        peer,
        &headers,
        &body,
        &fields,
        (&id, MAX_FORM_BODY),
    )
    .await
    {
        Ok(verified) => verified,
        Err(response) => return *response,
    };
    let position = fields
        .get("position")
        .and_then(|raw| raw.parse::<i64>().ok());
    let video = fields.get("v").map(String::as_str).unwrap_or_default();
    let result = match position {
        Some(position) => {
            api::user_playlist_remove_video(&state, user, playlist, position, video).await
        }
        None => Err(PlaylistOpError::NotFound),
    };
    after_owner_post(&state, &session, playlist, result).await
}

#[cfg(test)]
#[path = "user_playlists_tests.rs"]
mod tests;
