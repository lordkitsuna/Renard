//! `GET /x/app/v1/me` (api-app-1, A1): who is signed in, the state of
//! their YouTube and Twitch connections, and what this server offers. The
//! Android app shows or hides features from this answer.

use std::time::Duration;

use axum::extract::State;
use axum::http::HeaderMap;
use axum::response::Json;
use extractor::Extractor;
use serde::Serialize;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::accounts::authenticate_session;
use crate::api_error::ApiError;
use crate::config::ApiState;
use crate::extensions::extensions;

/// How long to wait for the session keeper. It is busy for seconds while
/// its browser starts; the answer then says "not known" instead of hanging.
const KEEPER_WAIT: Duration = Duration::from_secs(1);

/// The answer of `GET /x/app/v1/me`.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Me {
    account: Account,
    youtube: YouTube,
    twitch: Twitch,
    server: Server,
}

/// The signed-in Renard account.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct Account {
    id: Uuid,
    name: String,
    is_admin: bool,
    history_enabled: bool,
}

/// The state of the user's own YouTube session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum YouTubeState {
    /// This server cannot store YouTube cookies.
    Unavailable,
    /// Nothing is saved: playback is as a guest.
    None,
    /// Cookies are saved, but no session keeper holds them (or it is too
    /// busy to say).
    Saved,
    /// The session keeper holds the session and renews its cookies.
    Kept,
    /// YouTube refused the saved cookies: they must be saved again.
    Expired,
}

/// The user's YouTube connection.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct YouTube {
    state: YouTubeState,
    /// When the user saved the cookies (Unix milliseconds).
    saved_at: Option<i64>,
    /// When the keeper last stored renewed cookies (Unix milliseconds);
    /// null until its first renewal after a server start.
    renewed_at: Option<i64>,
}

/// The user's Twitch connections.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct Twitch {
    /// The linked account's login (for sending chat), if linked.
    linked_login: Option<String>,
    /// The login whose session token is stored for ad-free viewing.
    ad_free_login: Option<String>,
}

/// What this server offers.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct Server {
    version: &'static str,
    features: Features,
    /// The names `/config` lists under `extensions`.
    extensions: Vec<&'static str>,
}

/// The features an app shows or hides.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
#[expect(
    clippy::struct_excessive_bools,
    reason = "mirrors the JSON answer: one flag per feature"
)]
struct Features {
    /// Guests' videos are played over SABR when possible.
    sabr: bool,
    session_keeper: bool,
    youtube_cookies: bool,
    twitch_chat_send: bool,
    twitch_ad_free: bool,
    sponsor_block: bool,
    de_arrow: bool,
    dislikes: bool,
    audio_download: bool,
    video_download: bool,
}

/// The state shown for a stored account, its last test and whether the
/// keeper holds the session (`None`: not known right now).
pub(crate) fn youtube_state(
    stored: Option<&db::YouTubeAccount>,
    kept: Option<bool>,
) -> YouTubeState {
    let Some(account) = stored else {
        return YouTubeState::None;
    };
    if kept == Some(true) {
        return YouTubeState::Kept;
    }
    match account.last_test_result {
        Some(db::YouTubeCookieTest::Expired | db::YouTubeCookieTest::Invalid) => {
            YouTubeState::Expired
        }
        _ => YouTubeState::Saved,
    }
}

/// Whether the session keeper holds `user`'s session.
async fn is_kept<E>(state: &ApiState<E>, user: Uuid) -> Option<bool> {
    let Some(keeper) = state.youtube_cookies.keeper() else {
        return Some(false);
    };
    let owners = tokio::time::timeout(KEEPER_WAIT, keeper.owners())
        .await
        .ok()?;
    let user = user.to_string();
    Some(owners.contains(&user))
}

/// Unix milliseconds of `at`; out-of-range instants saturate.
fn unix_ms(at: OffsetDateTime) -> i64 {
    i64::try_from(at.unix_timestamp_nanos() / 1_000_000).unwrap_or(i64::MAX)
}

/// The user's YouTube part.
async fn youtube<E>(state: &ApiState<E>, user: Uuid) -> Result<YouTube, ApiError> {
    if !state.youtube_cookies.enabled() {
        return Ok(YouTube {
            state: YouTubeState::Unavailable,
            saved_at: None,
            renewed_at: None,
        });
    }
    let stored = crate::x_youtube_cookies::youtube_cookie_status(state, user)
        .await
        .map_err(|error| ApiError::service_unavailable(error.message()))?;
    let kept = is_kept(state, user).await;
    Ok(YouTube {
        state: youtube_state(stored.as_ref(), kept),
        saved_at: stored.as_ref().map(|account| unix_ms(account.updated_at)),
        renewed_at: stored
            .as_ref()
            .and_then(|_| state.youtube_cookies.renewed_at(user))
            .map(unix_ms),
    })
}

/// The user's Twitch part.
async fn twitch<E>(state: &ApiState<E>, user: Uuid) -> Result<Twitch, ApiError> {
    let linked_login = match &state.twitch_send {
        Some(send) => send.account(user).await.map(|account| account.login),
        None => None,
    };
    let ad_free_login = if state.twitch_sessions.enabled() {
        crate::twitch_sessions::twitch_session_status(state, user)
            .await
            .map_err(|error| ApiError::service_unavailable(error.message()))?
            .map(|session| session.login)
    } else {
        None
    };
    Ok(Twitch {
        linked_login,
        ad_free_login,
    })
}

/// `GET /x/app/v1/me`: a login session only; an API key is refused, as on
/// the cookie and Twitch routes whose state this shows.
pub(crate) async fn app_me<E>(
    State(state): State<ApiState<E>>,
    headers: HeaderMap,
) -> Result<Json<Me>, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    let (user, _session) = authenticate_session(&state, &headers).await?;
    let youtube = youtube(&state, user.id).await?;
    let twitch = twitch(&state, user.id).await?;
    Ok(Json(Me {
        account: Account {
            id: user.id,
            name: user.username,
            is_admin: user.is_admin,
            history_enabled: user.history_enabled,
        },
        youtube,
        twitch,
        server: Server {
            version: env!("CARGO_PKG_VERSION"),
            features: Features {
                sabr: state.sabr.prefer_sabr(),
                session_keeper: state.youtube_cookies.keeper().is_some(),
                youtube_cookies: state.youtube_cookies.enabled(),
                twitch_chat_send: state.twitch_send.is_some(),
                twitch_ad_free: state.twitch_sessions.enabled(),
                sponsor_block: true,
                de_arrow: true,
                dislikes: state.ryd.enabled(),
                audio_download: true,
                video_download: false,
            },
            extensions: extensions(&state),
        },
    }))
}

#[cfg(test)]
#[path = "app_me_tests.rs"]
mod app_me_tests;
