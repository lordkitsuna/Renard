//! The server-rendered video watch page: the full page and the layout-free
//! comments and replies fragments, both built on the extractor's public
//! `streams`, `comments` and `comments_next` cores.

use std::collections::HashMap;

use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{Html, IntoResponse, Response};
use extractor::{ExtractError, Extractor};
use maud::{Markup, html};
use model::VideoId;
use model::comments::CommentsPage;
use model::streams::{PipedStream, Streams};

use api::{ApiState, UiPrefs, WebSession, WebSessionRejection, playlist_remember};

use crate::card::item_card;
use crate::comments::{
    comments_fragment_body, comments_section, comments_section_unavailable, fragment_error,
    replies_fragment_body,
};
use crate::format::{format_count, format_duration, format_upload_date};
use crate::layout::{SessionView, layout};
use crate::search::stream_card;

/// The maximum number of description characters shown up front: everything
/// beyond is hidden behind a `<details>` expand (no client-side truncation).
const MAX_DESCRIPTION_CHARS: usize = 1500;

/// The channel page of the video's uploader: the last non-empty path segment
/// of the uploader URL, else no link.
fn channel_link(uploader_url: Option<&str>) -> Option<String> {
    let id = uploader_url?
        .split('/')
        .rev()
        .find(|segment| !segment.is_empty())?;
    Some(format!("/ui/channel/{id}"))
}

/// Whether the player reports what it does (yt-watch-reports): only on a
/// page fetched signed in to YouTube.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Reporting {
    Off,
    Watching,
}

/// The player mount slot: the 16:9 box the player island (phase 5d) fills,
/// with the video ID and poster exposed as data attributes, an optional
/// start offset in seconds, the signed-in user's stored position
/// (`data-resume`, web-resume), the hashed player script URLs (`data-shaka-src`,
/// `data-player-src`, `data-player-sb-src`, `data-player-mini-src`,
/// `data-player-history-src`) the ui.js loader fetches on demand, and the
/// poster image shown until the player lands.
fn player_slot(
    id: &str,
    thumbnail: Option<&str>,
    start: Option<u64>,
    resume: Option<u64>,
    (history, no_history): (Option<&str>, bool),
    player_prefs: Option<(&UiPrefs, &str)>,
    reporting: Reporting,
) -> Markup {
    let poster = thumbnail
        .and_then(crate::card::image_src)
        .unwrap_or_default();
    let img: Option<Markup> = thumbnail.and_then(crate::card::image_src).map(|src| {
        html! {
            img class="player-poster" src=(src) alt="" width="640" height="360" ;
        }
    });
    let shaka = format!("/ui/static/shaka.js?v={}", crate::assets::shaka_hash());
    let player = format!("/ui/static/player.js?v={}", crate::assets::player_hash());
    let player_sb = format!(
        "/ui/static/player-sb.js?v={}",
        crate::assets::player_sb_hash()
    );
    let player_mini = format!(
        "/ui/static/player-mini.js?v={}",
        crate::assets::player_mini_hash()
    );
    let player_history = format!(
        "/ui/static/player-history.js?v={}",
        crate::assets::player_history_hash()
    );
    // The signed-in user's player preferences and the CSRF token the player
    // saves changes with (prefs-3); guests keep theirs in the browser.
    let prefs_json = player_prefs.map(|(prefs, _)| player_prefs_json(prefs));
    let prefs_csrf = player_prefs.map(|(_, csrf)| csrf.to_string());
    html! {
        div id="player-slot" class="player-slot"
            data-video-id=(id) data-poster=(poster) data-start=[start]
            data-resume=[resume.filter(|_| history.is_some() && !no_history)]
            data-shaka-src=(shaka) data-player-src=(player) data-player-sb-src=(player_sb)
            data-player-mini-src=(player_mini)
            data-player-history-src=(player_history)
            data-no-history=[no_history.then(|| "1".to_string())]
            data-history-csrf=[history.filter(|_| !no_history).map(|h| h.to_string())]
            data-history-url=[history.filter(|_| !no_history).map(|_| "/ui/history".to_string())]
            data-prefs=[prefs_json]
            data-prefs-csrf=[prefs_csrf]
            data-watch-reports=[(reporting == Reporting::Watching).then_some("1")] {
            @if let Some(img) = img {
                (img)
            }
        }
    }
}

/// The player's part of the preferences as the JSON of `data-prefs`.
fn player_prefs_json(prefs: &UiPrefs) -> String {
    let all = prefs.to_value();
    let mut player = serde_json::Map::new();
    for key in [
        "quality",
        "codec",
        "bufferSeconds",
        "subtitles",
        "autoplayNext",
    ] {
        if let Some(value) = all.get(key) {
            player.insert(key.to_owned(), value.clone());
        }
    }
    serde_json::Value::Object(player).to_string()
}

/// The uploader row: the avatar (only when [`safe_href`] accepts it), the
/// name linking the channel page, the verified mark, and the subscriber
/// count when known.
fn uploader_row(streams: &Streams) -> Markup {
    let avatar: Option<Markup> = streams
        .uploader_avatar
        .as_deref()
        .and_then(crate::card::image_src)
        .map(|src| {
            html! {
                img class="watch-avatar" src=(src) alt="" width="48" height="48" ;
            }
        });
    let name: Option<Markup> = streams.uploader.as_deref().map(|name| {
        let name = name.to_string();
        match channel_link(streams.uploader_url.as_deref()) {
            Some(href) => html! {
                a class="watch-uploader" href=(href) { (name) }
            },
            None => html! {
                span class="watch-uploader" { (name) }
            },
        }
    });
    let verified: Option<Markup> = streams.uploader_verified.then(|| {
        html! {
            span class="card-verified" title="Verified" { "✔" }
        }
    });
    let subscribers: Option<Markup> = (streams.uploader_subscriber_count > 0).then(|| {
        html! {
            span class="watch-subscribers" {
                (format_count(streams.uploader_subscriber_count as u64)) " subscribers"
            }
        }
    });
    html! {
        div class="watch-uploader-row" {
            @if let Some(avatar) = avatar {
                (avatar)
            }
            @if let Some(name) = name {
                (name)
            }
            @if let Some(verified) = verified {
                (verified)
            }
            @if let Some(subscribers) = subscribers {
                (subscribers)
            }
        }
    }
}

/// The player extras under the player (player-extras-1): the sleep timer
/// and the audio-only switch, wired by `player-extras.js`; hidden until
/// the script mounts (they do nothing without it).
fn player_extras(loudness_db: Option<f32>, next_url: Option<&str>) -> Markup {
    // YouTube only turns loud tracks down; quieter ones get no toggle.
    let loudness = loudness_db
        .filter(|db| db.is_finite() && *db > 0.1)
        .map(|db| format!("{db:.2}"));
    let src = format!(
        "/ui/static/player-extras.js?v={}",
        crate::assets::player_extras_hash()
    );
    html! {
        div class="player-extras" data-player-extras hidden data-loudness-db=[loudness.clone()]
            data-next-url=[next_url] {
            label {
                "Sleep timer "
                select data-sleep aria-label="Sleep timer" {
                    option value="0" { "Off" }
                    option value="15" { "15 min" }
                    option value="30" { "30 min" }
                    option value="45" { "45 min" }
                    option value="60" { "1 hour" }
                    option value="90" { "1.5 hours" }
                }
            }
            button type="button" data-audio-only aria-pressed="false" { "Audio only" }
            button type="button" class="player-wide-toggle" data-wide aria-pressed="false"
                title="A wider player, with \"Up next\" under it" { "Wide player" }
            @if next_url.is_some() {
                button type="button" data-autoplay aria-pressed="false" { "Autoplay" }
            }
            @if loudness.is_some() {
                button type="button" data-normalize aria-pressed="false" { "Normalize volume" }
            }
            span class="player-extras-status" data-sleep-status role="status" {}
            // htmx strips <script> from boosted swaps (allowScriptTags is
            // off): ui.js loads the island from this marker instead.
            span hidden data-island-src=(src) {}
        }
    }
}

/// The stats row: the live badge when the model marks the video live (and no
/// duration then), the view and like counts when known, and the publish text.
fn stats_row(streams: &Streams) -> Markup {
    let badge: Option<Markup> = streams.livestream.then(|| {
        html! {
            span class="badge badge-live" { "LIVE" }
        }
    });
    let views: Option<Markup> = (streams.views >= 0).then(|| {
        html! {
            span { (format_count(streams.views as u64)) " views" }
        }
    });
    let likes: Option<Markup> = (streams.likes >= 0).then(|| {
        html! {
            span { (format_count(streams.likes as u64)) " likes" }
        }
    });
    let published: Option<Markup> = streams.upload_date.as_deref().map(|text| {
        html! {
            span { (format_upload_date(text)) }
        }
    });
    html! {
        div class="watch-stats" {
            @if let Some(badge) = badge {
                (badge)
            }
            @if let Some(views) = views {
                (views)
            }
            @if let Some(likes) = likes {
                (likes)
            }
            @if let Some(published) = published {
                (published)
            }
        }
    }
}

/// The description block: the extractor's description HTML rebuilt as
/// safe markup ([`crate::rich_text`]: line breaks, working links, seekable
/// timestamps), truncated to [`MAX_DESCRIPTION_CHARS`] of plain text with
/// a `<details>` expand of the full description.
fn description_block(description: Option<&str>, id: &str, duration: Option<u64>) -> Markup {
    let Some(description) = description.filter(|description| !description.is_empty()) else {
        return html! {};
    };
    let full = crate::rich_text::rich_markup(description, id, duration);
    let plain = crate::rich_text::plain_text(description);
    if plain.chars().count() <= MAX_DESCRIPTION_CHARS {
        return html! {
            div class="watch-desc" { (full) }
        };
    }
    let short: String = plain.chars().take(MAX_DESCRIPTION_CHARS).collect();
    html! {
        div class="watch-desc" {
            (short)
            details {
                summary class="desc-more" { "Show more" }
                div class="watch-desc-full" { (full) }
            }
        }
    }
}

/// The chapters block: one list row per chapter with the timestamp as a seek
/// link (`t` in seconds, consumed by the player in phase 5d) and the title.
fn chapters_block(streams: &Streams, id: &str) -> Markup {
    if streams.chapters.is_empty() {
        return html! {};
    }
    let items: Vec<Markup> = streams
        .chapters
        .iter()
        .map(|chapter| {
            let title = chapter.title.clone().unwrap_or_default();
            let time = format_duration(chapter.start.max(0) as u64);
            let href = format!("/ui/watch?v={id}&t={}", chapter.start);
            html! {
                li {
                    a class="chapter-time" href=(href)
                        data-seek=(chapter.start.max(0)) data-seek-video=(id) { (time) }
                    span class="chapter-title" { (title) }
                }
            }
        })
        .collect();
    html! {
        section class="chapters" {
            h2 { "Chapters" }
            ol class="chapter-list" {
                @for item in items {
                    (item)
                }
            }
        }
    }
}

/// The body of the full watch page: the player slot, the title, the uploader
/// and stats rows, the watch-actions slot (empty here), the description and
/// chapters, the first comments page (or its placeholder), and the related
/// cards in the sidebar.
#[cfg(test)]
pub fn watch_body(
    streams: &Streams,
    id: &str,
    start: Option<u64>,
    comments: Option<&CommentsPage>,
    history: Option<&str>,
    no_history: bool,
) -> Markup {
    watch_body_with(
        streams,
        id,
        start,
        comments,
        (history, no_history),
        &WatchExtras::default(),
    )
}

/// The optional parts of the watch body for the signed-in user and the
/// page's context.
#[derive(Default)]
pub(crate) struct WatchExtras<'a> {
    /// The content of the actions row ("Save to playlist").
    pub actions: Option<&'a Markup>,
    /// The user's preferences (defaults for guests).
    pub prefs: UiPrefs,
    /// Where "autoplay next" goes (prefs-4), if anywhere.
    pub next_url: Option<String>,
    /// The panel of the playlist the page was opened from (ux-3).
    pub queue: Option<&'a Markup>,
    /// Whether the viewer watches signed in to YouTube, so the player
    /// reports what it does (yt-watch-reports, `data-watch-reports`).
    pub watch_reports: bool,
    /// Where the player starts when the link names no time: the position
    /// the server keeps for the user, from any device (web-resume).
    pub resume: Option<u64>,
}

/// The second a stored position resumes at, by the app's and the player's
/// rules: the start for a barely begun or a finished video.
pub(crate) fn resume_at(position: i64, duration: Option<i64>) -> u64 {
    let finished = duration.is_some_and(|duration| duration > 0 && duration - position < FINISHED);
    if position <= BEGUN || finished {
        return 0;
    }
    u64::try_from(position).unwrap_or(0)
}

/// A position up to this many seconds in is the start.
const BEGUN: i64 = 5;
/// A position fewer than this many seconds from the end is finished.
const FINISHED: i64 = 10;

/// `content` as is, or inside a closed `<details>` labelled `label` when
/// the user's preferences start that section collapsed (prefs-2).
fn collapsible(collapsed: bool, label: &str, content: Markup) -> Markup {
    if !collapsed {
        return content;
    }
    html! {
        details class="watch-collapsed" {
            summary { (label) }
            (content)
        }
    }
}

/// [`watch_body`] with the [`WatchExtras`].
pub(crate) fn watch_body_with(
    streams: &Streams,
    id: &str,
    start: Option<u64>,
    comments: Option<&CommentsPage>,
    (history, no_history): (Option<&str>, bool),
    extras: &WatchExtras<'_>,
) -> Markup {
    let prefs = &extras.prefs;
    let actions = extras.actions;
    let title = streams.title.clone().unwrap_or_else(|| "Video".to_string());
    let related: Vec<Markup> = streams
        .related_streams
        .iter()
        .map(|item| item_card(&stream_card(item)))
        .collect();
    let related_section: Markup = if related.is_empty() {
        html! {}
    } else {
        html! {
            section class="watch-related" {
                h2 { "Up next" }
                div class="related-list" {
                    @for card in related {
                        (card)
                    }
                }
            }
        }
    };
    let comments_markup: Markup = match comments {
        Some(page) => comments_section(id, page),
        None => comments_section_unavailable(),
    };
    let comments_markup = collapsible(prefs.collapse.comments, "Comments", comments_markup);
    let related_section = collapsible(
        prefs.collapse.related && !streams.related_streams.is_empty(),
        "Up next",
        related_section,
    );
    let has_description = streams
        .description
        .as_deref()
        .is_some_and(|description| !description.is_empty());
    let description = description_block(
        streams.description.as_deref(),
        id,
        u64::try_from(streams.duration)
            .ok()
            .filter(|seconds| *seconds > 0),
    );
    let description = collapsible(
        prefs.collapse.description && has_description,
        "Description",
        description,
    );
    html! {
        div class="watch-grid" {
            div class="watch-main" {
                (player_slot(
                    id,
                    streams.thumbnail_url.as_deref(),
                    start,
                    extras.resume,
                    (history, no_history),
                    history.map(|csrf| (prefs, csrf)),
                    if extras.watch_reports {
                        Reporting::Watching
                    } else {
                        Reporting::Off
                    },
                ))
                // The player's pickers and settings go in this row under the
                // video (player.js, player-sb.js), not inside its frame.
                div id="player-controls" class="player-controls" {}
                (player_extras(streams.loudness_db, extras.next_url.as_deref()))
                h1 class="watch-title" { (title) }
                (uploader_row(streams))
                (stats_row(streams))
                div class="watch-actions" {
                    @if let Some(actions) = actions { (actions) }
                    @if !streams.livestream && streams.audio_streams.iter().any(PipedStream::has_url) {
                        a class="download-audio" hx-boost="false" download
                            href=(format!("/x/download/{}/audio", crate::urlenc::url_encode(id))) {
                            "Download audio"
                        }
                    }
                }
                @if streams.was_live && !streams.livestream {
                    (crate::twitch::chat_replay_panel(
                        "youtube-chat-replay",
                        &format!("/x/chat/youtube/replay/{}", crate::urlenc::url_encode(id)),
                        None,
                    ))
                }
                @if streams.livestream {
                    (crate::twitch::chat_panel(
                        "youtube-chat",
                        &format!("/x/chat/youtube/{}", crate::urlenc::url_encode(id)),
                        (None, None),
                        None,
                    ))
                }
                (description)
                (chapters_block(streams, id))
                @if !streams.subtitles.is_empty() && !streams.livestream {
                    (crate::transcript::transcript_slot(id))
                }
                (comments_markup)
            }
            div class="watch-side" {
                @if let Some(queue) = extras.queue { (queue) }
                (related_section)
            }
        }
    }
}

/// A friendly watch error inside the layout shell, without internals.
fn error_page(
    status: StatusCode,
    title: &str,
    message: &str,
    session: Option<&SessionView>,
) -> Response {
    let body = html! {
        h1 { (title) }
        p { (message) }
    };
    (
        status,
        Html(layout("Watch", session, "", body).into_string()),
    )
        .into_response()
}

/// The page of a watch that failed upstream (network, rate limit, or a
/// YouTube answer the extractor could not read): it says it may pass, and
/// offers a retry and the video on YouTube.
fn retry_page(video_id: &str, session: Option<&SessionView>) -> Response {
    let body = html! {
        h1 { "Video is temporarily unavailable" }
        p {
            "YouTube's answer for this video could not be loaded or read. "
            "This usually passes within a minute; if it keeps happening, the "
            "video may use a page layout Renard cannot read yet."
        }
        p class="error-actions" {
            a href=(format!("/ui/watch?v={video_id}")) { "Try again" }
            " · "
            a href=(format!("https://www.youtube.com/watch?v={video_id}"))
                rel="noreferrer noopener" { "Open on YouTube" }
        }
    };
    (
        StatusCode::BAD_GATEWAY,
        Html(layout("Video unavailable", session, "", body).into_string()),
    )
        .into_response()
}

/// The page for an age-restricted video: Renard cannot play these (YouTube
/// refuses the stream even with the viewer's account cookies), so it says
/// so and links to the video on YouTube.
fn age_restricted_page(video_id: &str, session: Option<&SessionView>) -> Response {
    let body = html! {
        h1 { "Age-restricted video" }
        p { (api::AGE_RESTRICTED_MESSAGE) }
        p {
            a href=(format!("https://www.youtube.com/watch?v={video_id}")) rel="noreferrer" {
                "Watch on YouTube"
            }
        }
    };
    (
        StatusCode::FORBIDDEN,
        Html(layout("Watch", session, "", body).into_string()),
    )
        .into_response()
}

/// The watch page's metadata fetch. A guest wall that signing in can pass
/// (the bot check; not an age wall, which YouTube refuses to stream here
/// anyway) is retried once as the viewer with their stored YouTube cookies,
/// so the page renders and the player reaches `/x/dash`, which takes the
/// same signed-in path for the media (yt-auth-4). Any failure of the retry
/// answers the original refusal. A signed-in answer is handed to the same
/// viewer's `/x/dash` request, which then needs no fetch of its own
/// (decisions-f2).
async fn watch_streams<E>(
    state: &ApiState<E>,
    headers: &HeaderMap,
    video_id: &VideoId,
) -> Result<api::ViewerStreams, ExtractError>
where
    E: Extractor + Send + Sync + 'static,
{
    api::watch_page_streams(state, headers, video_id).await
}

/// Where the user stopped watching the video on any device (web-resume);
/// none when nothing is stored or the lookup fails, so the player falls
/// back to this browser's own position.
async fn stored_resume<E>(
    state: &ApiState<E>,
    session: &WebSession,
    video_id: &VideoId,
) -> Option<u64> {
    let db = state.db.as_ref()?;
    let row = db
        .get_watch(session.user_id, video_id.as_str())
        .await
        .ok()??;
    Some(resume_at(row.position_seconds, row.duration))
}

/// `GET /ui/watch?v=<id>`: the full watch page. A missing or invalid ID is a
/// friendly 400, a missing video a friendly 404, an age-restricted one a 403
/// that says Renard cannot play it, another lasting refusal a 404 with
/// YouTube's reason, and any other extractor failure a friendly 502, none
/// with internals; a failed comments fetch only
/// swaps the comments section for a placeholder.
pub async fn watch_page<E>(
    state: State<ApiState<E>>,
    headers: HeaderMap,
    session: Result<WebSession, WebSessionRejection>,
    query: Query<HashMap<String, String>>,
) -> Response
where
    E: Extractor + Send + Sync + 'static,
{
    let view = session.as_ref().ok().map(SessionView::from_session);
    let id = query.get("v").map(String::as_str).unwrap_or("");
    // The `t` seek offset in seconds: a non-negative integer of at most one
    // day, anything else omitted so the player starts at its saved position.
    let start: Option<u64> = query
        .get("t")
        .and_then(|raw| raw.parse::<u64>().ok())
        .filter(|seconds| *seconds <= 86_400);
    let Ok(video_id) = VideoId::try_new(id) else {
        return error_page(
            StatusCode::BAD_REQUEST,
            "Invalid video ID",
            "The video ID is missing or malformed.",
            view.as_ref(),
        );
    };
    let history = view
        .as_ref()
        .filter(|_| state.db.is_some())
        .map(|v| v.csrf.as_str());
    // The playlist in the `list` query parameter: when the session user
    // opted out of remembering positions for it, the player slot drops its
    // history attributes and carries `data-no-history` instead.
    let list_id = query.get("list").map(String::as_str).unwrap_or("");
    let no_history = match (state.db.as_ref(), session.as_ref().ok()) {
        (Some(db), Some(session)) if crate::playlist::valid_playlist_id(list_id) => {
            match db.session_user(&session.token_hash).await {
                Ok(Some((user, _))) => match playlist_remember(db, &user, list_id).await {
                    Ok(remember) => !remember,
                    Err(_) => false,
                },
                _ => false,
            }
        }
        _ => false,
    };
    let resume = match session.as_ref().ok() {
        Some(session) if !no_history => stored_resume(&state.0, session, &video_id).await,
        _ => None,
    };
    match Box::pin(watch_streams(&state.0, &headers, &video_id)).await {
        Ok(api::ViewerStreams { streams, signed_in }) => {
            let page = Box::pin(state.0.extractor.comments(&video_id)).await.ok();
            let actions = match session.as_ref() {
                Ok(session) => {
                    crate::user_playlists::watch_save_form(&state, session, video_id.as_str()).await
                }
                Err(_) => None,
            };
            let queue = match Some(list_id).filter(|list| !list.is_empty()) {
                Some(list) => Box::pin(crate::playlist_queue::load_queue(&state.0, list)).await,
                None => None,
            };
            let next_url =
                crate::watch_next::next_watch_url(video_id.as_str(), queue.as_ref(), &streams);
            let queue_panel = queue
                .as_ref()
                .map(|queue| crate::playlist_queue::queue_panel(queue, video_id.as_str()));
            let extras = WatchExtras {
                actions: actions.as_ref(),
                prefs: session
                    .as_ref()
                    .map(|session| session.prefs.clone())
                    .unwrap_or_default(),
                next_url,
                queue: queue_panel.as_ref(),
                watch_reports: signed_in,
                resume,
            };
            let body = watch_body_with(
                &streams,
                video_id.as_str(),
                start,
                page.as_ref(),
                (history, no_history),
                &extras,
            );
            let title = streams.title.clone().unwrap_or_else(|| "Video".to_string());
            Html(layout(&title, view.as_ref(), "", body).into_string()).into_response()
        }
        Err(ExtractError::NotFound) => error_page(
            StatusCode::NOT_FOUND,
            "Video not found",
            "The video does not exist or is unavailable.",
            view.as_ref(),
        ),
        Err(error) if error.is_age_restricted() => {
            age_restricted_page(video_id.as_str(), view.as_ref())
        }
        Err(error) => match &error {
            // YouTube's own reason for a lasting refusal (private, removed,
            // region-locked); guest walls like the bot check stay "temporary".
            ExtractError::Unavailable { reason, .. } if !error.is_login_wall() => error_page(
                StatusCode::NOT_FOUND,
                "Video unavailable",
                reason,
                view.as_ref(),
            ),
            _ => retry_page(video_id.as_str(), view.as_ref()),
        },
    }
}

/// `GET /ui/watch/comments?v=<id>&page=<token>`: the "Load more" fragment of
/// one comments page. The `page` parameter carries the extractor's opaque
/// next-page token, and errors render as a swappable fragment (200 with an
/// error box) instead of a full page.
pub async fn watch_comments<E>(
    state: State<ApiState<E>>,
    query: Query<HashMap<String, String>>,
) -> Response
where
    E: Extractor + Send + Sync + 'static,
{
    let id = query.get("v").map(String::as_str).unwrap_or("");
    let page = query
        .get("page")
        .map(String::as_str)
        .unwrap_or("")
        .to_string();
    let Ok(video_id) = VideoId::try_new(id) else {
        return fragment_error();
    };
    if page.is_empty() {
        return fragment_error();
    }
    match Box::pin(state.0.extractor.comments_next(&video_id, &page)).await {
        Ok(page) => {
            Html(comments_fragment_body(video_id.as_str(), &page).into_string()).into_response()
        }
        Err(_) => fragment_error(),
    }
}

/// `GET /ui/watch/replies?v=<id>&page=<token>`: the "Show replies" fragment
/// of one comment, swapped into the parent comment's replies container.
pub async fn watch_replies<E>(
    state: State<ApiState<E>>,
    query: Query<HashMap<String, String>>,
) -> Response
where
    E: Extractor + Send + Sync + 'static,
{
    let id = query.get("v").map(String::as_str).unwrap_or("");
    let page = query
        .get("page")
        .map(String::as_str)
        .unwrap_or("")
        .to_string();
    let Ok(video_id) = VideoId::try_new(id) else {
        return fragment_error();
    };
    if page.is_empty() {
        return fragment_error();
    }
    match Box::pin(state.0.extractor.comments_next(&video_id, &page)).await {
        Ok(page) => {
            Html(replies_fragment_body(video_id.as_str(), &page).into_string()).into_response()
        }
        Err(_) => fragment_error(),
    }
}
