//! Subscription groups in the web UI (2026-12-06): `/ui/subscriptions/groups`
//! lists the groups with a create form; a group's page renames or deletes
//! it and picks its channels from the user's YouTube subscriptions; the
//! feed gets a group chooser and `?sgroup=<id>` narrows it to the group.
//! The operations live in the API crate, shared storage with the LibreTube
//! `/v1` group routes.

use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{Html, IntoResponse, Response};
use extractor::Extractor;
use maud::{Markup, html};
use uuid::Uuid;

use api::{
    ApiState, GroupOpError, GroupView, PeerAddr, SubscriptionRow, WebSession, WebSessionRejection,
    parse_form, parse_form_values,
};

use crate::api_keys::{FormPolicy, form_checks_with, render, session_user_id};
use crate::feed_filter::{FeedFilters, feed_url};
use crate::layout::SessionView;
use crate::youtube_cookies::Notice;

/// The groups page, and where a signed-out visitor returns.
const GROUPS_PAGE: &str = "/ui/subscriptions/groups";
/// The largest group post: a channel checklist of a few thousand ids, or
/// a title.
const MAX_GROUP_FORM_BODY: usize = 256 * 1024;

/// The page of group `id`.
fn group_page(id: Uuid) -> String {
    format!("{GROUPS_PAGE}/{id}")
}

/// `ids` narrowed to the channels of `group` (all of them without one).
pub(crate) fn restrict_to_group(ids: Vec<String>, group: Option<&GroupView>) -> Vec<String> {
    match group {
        Some(group) => ids
            .into_iter()
            .filter(|id| group.channel_ids.contains(id))
            .collect(),
        None => ids,
    }
}

/// The feed's group chooser: "All channels" plus one link per group, each
/// keeping the other feed options; nothing when the user has no groups.
pub(crate) fn feed_group_bar(groups: &[GroupView], grouped: bool, filters: &FeedFilters) -> Markup {
    if groups.is_empty() {
        return html! {};
    }
    let link = |group: Option<Uuid>| {
        feed_url(
            grouped,
            &FeedFilters {
                subscription_group: group,
                ..*filters
            },
        )
    };
    html! {
        nav class="feed-groups" aria-label="Subscription groups" {
            @if filters.subscription_group.is_none() {
                a class="active" href=(link(None)) { "All channels" }
            } @else {
                a href=(link(None)) { "All channels" }
            }
            @for group in groups {
                @if filters.subscription_group == Some(group.id) {
                    a class="active" href=(link(Some(group.id))) { (group.title) }
                } @else {
                    a href=(link(Some(group.id))) { (group.title) }
                }
            }
            a class="feed-groups-manage" href=(GROUPS_PAGE) { "Manage groups" }
        }
    }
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

fn failure(error: GroupOpError) -> Notice {
    Notice {
        ok: false,
        text: error.message().to_owned(),
    }
}

/// The body of the groups page.
pub(crate) fn groups_body(groups: &[GroupView], csrf: &str, notice: Option<&Notice>) -> Markup {
    html! {
        h1 { "Subscription groups" }
        p class="sub-groups-hint" {
            "Groups narrow the feed to some of your channels. "
            a href="/ui/subscriptions" { "Back to subscriptions" }
        }
        @if let Some(notice) = notice_markup(notice) { (notice) }
        @if groups.is_empty() {
            p class="sub-groups-empty" { "No groups yet." }
        } @else {
            ul class="sub-groups" {
                @for group in groups {
                    li {
                        a href=(group_page(group.id)) { (group.title) }
                        " "
                        span class="sub-groups-count" {
                            (group.channel_ids.len())
                            @if group.channel_ids.len() == 1 { " channel" } @else { " channels" }
                        }
                    }
                }
            }
        }
        form class="sub-groups-create" method="post" action=(GROUPS_PAGE) hx-boost="false" {
            input type="hidden" name="csrf" value=(csrf) ;
            label {
                "New group "
                input type="text" name="title" required maxlength="100" autocomplete="off" ;
            }
            button type="submit" { "Create" }
        }
    }
}

/// The body of one group's page: rename, the channel checklist, delete.
pub(crate) fn group_body(
    group: &GroupView,
    subscriptions: &[SubscriptionRow],
    csrf: &str,
    notice: Option<&Notice>,
) -> Markup {
    let page = group_page(group.id);
    let feed = feed_url(
        false,
        &FeedFilters {
            subscription_group: Some(group.id),
            ..FeedFilters::default()
        },
    );
    let mut channels: Vec<&SubscriptionRow> = subscriptions
        .iter()
        .filter(|row| row.service == "youtube")
        .collect();
    channels.sort_by_key(|row| row.name.to_lowercase());
    html! {
        h1 { (group.title) }
        p class="sub-groups-hint" {
            a href=(feed) { "Show this group's feed" }
            " · "
            a href=(GROUPS_PAGE) { "All groups" }
        }
        @if let Some(notice) = notice_markup(notice) { (notice) }
        form class="sub-group-rename" method="post" action=(format!("{page}/rename"))
            hx-boost="false" {
            input type="hidden" name="csrf" value=(csrf) ;
            label {
                "Name "
                input type="text" name="title" required maxlength="100"
                    value=(group.title) autocomplete="off" ;
            }
            button type="submit" { "Rename" }
        }
        h2 { "Channels" }
        @if channels.is_empty() {
            p class="sub-groups-empty" {
                "You are not subscribed to any YouTube channel yet."
            }
        } @else {
            form class="sub-group-channels" method="post" action=(format!("{page}/channels"))
                hx-boost="false" {
                input type="hidden" name="csrf" value=(csrf) ;
                ul {
                    @for row in channels {
                        li {
                            label {
                                input type="checkbox" name="c" value=(row.channel_id)
                                    checked[group.channel_ids.contains(&row.channel_id)] ;
                                " " (row.name)
                            }
                        }
                    }
                }
                button type="submit" { "Save channels" }
            }
        }
        form class="sub-group-delete" method="post" action=(format!("{page}/delete"))
            hx-boost="false" {
            input type="hidden" name="csrf" value=(csrf) ;
            label {
                input type="checkbox" name="confirm" value="1" required ;
                " Yes, delete this group (the subscriptions stay)"
            }
            button type="submit" class="danger" { "Delete group" }
        }
    }
}

fn unavailable(session: &WebSession, error: GroupOpError) -> Response {
    let view = SessionView::from_session(session);
    (
        StatusCode::SERVICE_UNAVAILABLE,
        Html(
            crate::layout::layout(
                "Subscription groups",
                Some(&view),
                "",
                html! { h1 { "Subscription groups" } p { (error.message()) } },
            )
            .into_string(),
        ),
    )
        .into_response()
}

fn not_found(session: &WebSession) -> Response {
    let view = SessionView::from_session(session);
    (
        StatusCode::NOT_FOUND,
        Html(
            crate::layout::layout(
                "Group not found",
                Some(&view),
                "",
                html! {
                    h1 { "Group not found" }
                    p { a href=(GROUPS_PAGE) { "All groups" } }
                },
            )
            .into_string(),
        ),
    )
        .into_response()
}

async fn groups_response<E>(
    state: &ApiState<E>,
    session: &WebSession,
    user: Uuid,
    notice: Option<&Notice>,
) -> Response {
    match api::user_groups(state, user).await {
        Ok(groups) => render(
            session,
            "Subscription groups",
            groups_body(&groups, &session.csrf, notice),
        ),
        Err(error) => unavailable(session, error),
    }
}

async fn group_response<E>(
    state: &ApiState<E>,
    session: &WebSession,
    user: Uuid,
    group: Uuid,
    notice: Option<&Notice>,
) -> Response {
    let group = match api::user_group(state, user, group).await {
        Ok(group) => group,
        Err(GroupOpError::NotFound) => return not_found(session),
        Err(error) => return unavailable(session, error),
    };
    let Some(db) = &state.db else {
        return unavailable(session, GroupOpError::Disabled);
    };
    match api::list_user_subscriptions(db, user).await {
        Ok(rows) => render(
            session,
            &group.title,
            group_body(&group, &rows, &session.csrf, notice),
        ),
        Err(_) => unavailable(session, GroupOpError::Storage),
    }
}

/// The signed-in user of a GET page, or the response that replaces it
/// (boxed: a `Response` is too large for an `Err` variant).
async fn page_user<E>(
    state: &ApiState<E>,
    session: Result<WebSession, WebSessionRejection>,
    next: &str,
) -> Result<(WebSession, Uuid), Box<Response>> {
    let session = match session {
        Ok(session) => session,
        Err(WebSessionRejection::Unavailable) => {
            return Err(Box::new(crate::pages::unavailable_page()));
        }
        Err(WebSessionRejection::NotEnabled) => {
            return Err(Box::new(crate::pages::not_enabled_page()));
        }
        Err(WebSessionRejection::Unauthorized) => {
            return Err(Box::new(crate::pages::redirect(&format!(
                "/ui/login?next={next}"
            ))));
        }
    };
    match session_user_id(state, &session).await {
        Some(user) => Ok((session, user)),
        None => Err(Box::new(crate::pages::redirect(&format!(
            "/ui/login?next={next}"
        )))),
    }
}

/// `GET /ui/subscriptions/groups`: the groups and the create form.
pub async fn groups_page<E>(
    state: State<ApiState<E>>,
    session: Result<WebSession, WebSessionRejection>,
) -> Response
where
    E: Extractor + Send + Sync + 'static,
{
    match page_user(&state, session, GROUPS_PAGE).await {
        Ok((session, user)) => groups_response(&state, &session, user, None).await,
        Err(response) => *response,
    }
}

/// `GET /ui/subscriptions/groups/<id>`: one group's page.
pub async fn group_page_get<E>(
    state: State<ApiState<E>>,
    session: Result<WebSession, WebSessionRejection>,
    Path(id): Path<String>,
) -> Response
where
    E: Extractor + Send + Sync + 'static,
{
    let (session, user) = match page_user(&state, session, GROUPS_PAGE).await {
        Ok(verified) => verified,
        Err(response) => return *response,
    };
    match Uuid::parse_str(&id) {
        Ok(group) => group_response(&state, &session, user, group, None).await,
        Err(_) => not_found(&session),
    }
}

/// The checks of every group post: body size, origin, session, CSRF.
async fn post_checks<E>(
    state: &ApiState<E>,
    session: Result<WebSession, WebSessionRejection>,
    peer: PeerAddr,
    headers: &HeaderMap,
    body: &Bytes,
) -> Result<(WebSession, Uuid, std::collections::HashMap<String, String>), Box<Response>>
where
    E: Extractor + Send + Sync + 'static,
{
    let fields = parse_form(&String::from_utf8_lossy(body));
    let policy = FormPolicy {
        max_body: MAX_GROUP_FORM_BODY,
        next: GROUPS_PAGE,
    };
    let (session, user) =
        form_checks_with(state, session, peer, headers, body, &fields, policy).await?;
    Ok((session, user, fields))
}

/// `POST /ui/subscriptions/groups`: create a group, then open it.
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
    let (session, user, fields) = match post_checks(&state, session, peer, &headers, &body).await {
        Ok(verified) => verified,
        Err(response) => return *response,
    };
    let title = fields.get("title").map(String::as_str).unwrap_or_default();
    match api::create_user_group(&state, user, title).await {
        Ok(id) => crate::pages::redirect(&group_page(id)),
        Err(error) => groups_response(&state, &session, user, Some(&failure(error))).await,
    }
}

/// The group id of a `/ui/subscriptions/groups/<id>/...` post, or its 404.
fn group_id(session: &WebSession, id: &str) -> Result<Uuid, Box<Response>> {
    Uuid::parse_str(id).map_err(|_| Box::new(not_found(session)))
}

/// `POST /ui/subscriptions/groups/<id>/rename`.
pub async fn rename_post<E>(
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
    let (session, user, fields) = match post_checks(&state, session, peer, &headers, &body).await {
        Ok(verified) => verified,
        Err(response) => return *response,
    };
    let group = match group_id(&session, &id) {
        Ok(group) => group,
        Err(response) => return *response,
    };
    let title = fields.get("title").map(String::as_str).unwrap_or_default();
    let notice = match api::rename_user_group(&state, user, group, title).await {
        Ok(()) => Notice {
            ok: true,
            text: "Group renamed.".to_owned(),
        },
        Err(GroupOpError::NotFound) => return not_found(&session),
        Err(error) => failure(error),
    };
    group_response(&state, &session, user, group, Some(&notice)).await
}

/// `POST /ui/subscriptions/groups/<id>/channels`: the checked channels
/// become the group's channels.
pub async fn channels_post<E>(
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
    let (session, user, _) = match post_checks(&state, session, peer, &headers, &body).await {
        Ok(verified) => verified,
        Err(response) => return *response,
    };
    let group = match group_id(&session, &id) {
        Ok(group) => group,
        Err(response) => return *response,
    };
    let wanted = parse_form_values(&String::from_utf8_lossy(&body), "c");
    let notice = match api::set_user_group_channels(&state, user, group, &wanted).await {
        Ok(()) => Notice {
            ok: true,
            text: "Channels saved.".to_owned(),
        },
        Err(GroupOpError::NotFound) => return not_found(&session),
        Err(error) => failure(error),
    };
    group_response(&state, &session, user, group, Some(&notice)).await
}

/// `POST /ui/subscriptions/groups/<id>/delete`: delete (only with the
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
    let (session, user, fields) = match post_checks(&state, session, peer, &headers, &body).await {
        Ok(verified) => verified,
        Err(response) => return *response,
    };
    let group = match group_id(&session, &id) {
        Ok(group) => group,
        Err(response) => return *response,
    };
    if fields.get("confirm").map(String::as_str) != Some("1") {
        let notice = Notice {
            ok: false,
            text: "Tick the box to confirm the deletion.".to_owned(),
        };
        return group_response(&state, &session, user, group, Some(&notice)).await;
    }
    match api::delete_user_group(&state, user, group).await {
        Ok(()) => {
            groups_response(
                &state,
                &session,
                user,
                Some(&Notice {
                    ok: true,
                    text: "Group deleted.".to_owned(),
                }),
            )
            .await
        }
        Err(GroupOpError::NotFound) => not_found(&session),
        Err(error) => group_response(&state, &session, user, group, Some(&failure(error))).await,
    }
}

#[cfg(test)]
#[path = "sub_groups_tests.rs"]
mod tests;
