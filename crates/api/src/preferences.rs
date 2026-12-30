//! Per-user web UI preferences (prefs-1, owner decision 12-09: stored per
//! account, set on the settings page and sticky from the player).
//!
//! [`UiPrefs`] is the one shape: stored as a JSON object
//! (`db::user_preferences`), read leniently (an unknown key or an invalid
//! value falls back to its default, so an old or hand-edited row never
//! breaks a page) and changed only through [`UiPrefs::apply`], which
//! validates every key of a partial update and rejects the whole update on
//! the first bad one. `GET`/`PATCH /x/preferences` serve the same shape to
//! API clients.

use axum::Json;
use axum::extract::State;
use axum::http::HeaderMap;
use extractor::Extractor;
use serde::Serialize;
use serde_json::{Map, Value};
use uuid::Uuid;

use crate::api_error::ApiError;
use crate::config::ApiState;
use crate::feed::session_user;

/// The quality caps offered (video height in pixels).
pub const QUALITIES: [u16; 8] = [144, 240, 360, 480, 720, 1080, 1440, 2160];
/// The buffer-ahead range in seconds.
pub const BUFFER_SECONDS: std::ops::RangeInclusive<u16> = 10..=120;
/// The default buffer-ahead (Shaka's own default).
pub const DEFAULT_BUFFER_SECONDS: u16 = 10;
/// The largest patch body `PATCH /x/preferences` reads.
const MAX_PATCH_KEYS: usize = 32;
const NOT_ENABLED: &str = "Accounts are not enabled on this instance.";

/// The preferred video codec.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Codec {
    /// The player's own choice.
    #[default]
    Auto,
    /// Prefer AV1.
    Av1,
    /// Prefer VP9.
    Vp9,
    /// Prefer H.264 (AVC).
    H264,
}

/// The colour theme.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    /// Follow the system setting.
    #[default]
    System,
    /// Always dark.
    Dark,
    /// Always light.
    Light,
}

/// The feed's default view.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum FeedView {
    /// Newest first.
    #[default]
    Newest,
    /// Grouped by channel.
    Channel,
}

/// One user's web UI preferences. JSON keys are camelCase.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UiPrefs {
    /// The highest video height to pick by default; `None` is automatic
    /// (the player's own choice).
    pub quality: Option<u16>,
    /// The preferred codec.
    pub codec: Codec,
    /// How far ahead the player buffers, in seconds.
    pub buffer_seconds: u16,
    /// The subtitle language to show automatically (a language tag such as
    /// `en` or `pt-BR`); `None` shows none.
    pub subtitles: Option<String>,
    /// Play the next video when one ends.
    pub autoplay_next: bool,
    /// The colour theme.
    pub theme: Theme,
    /// Hide watched videos in the feed by default.
    pub feed_hide_watched: bool,
    /// The feed's default view.
    pub feed_view: FeedView,
    /// Which watch-page sections start collapsed.
    #[serde(flatten)]
    pub collapse: Collapse,
}

/// Which watch-page sections start collapsed (JSON keys `collapseComments`,
/// `collapseDescription`, `collapseRelated` in the flat preferences object).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
pub struct Collapse {
    /// Comments.
    #[serde(rename = "collapseComments")]
    pub comments: bool,
    /// The description.
    #[serde(rename = "collapseDescription")]
    pub description: bool,
    /// Related videos.
    #[serde(rename = "collapseRelated")]
    pub related: bool,
}

impl Default for UiPrefs {
    fn default() -> Self {
        Self {
            quality: None,
            codec: Codec::Auto,
            buffer_seconds: DEFAULT_BUFFER_SECONDS,
            subtitles: None,
            autoplay_next: false,
            theme: Theme::System,
            feed_hide_watched: false,
            feed_view: FeedView::Newest,
            collapse: Collapse::default(),
        }
    }
}

/// A rejected preferences update: the key and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrefsError {
    /// The offending key.
    pub key: String,
    /// What is wrong with it.
    pub reason: &'static str,
}

impl PrefsError {
    fn new(key: &str, reason: &'static str) -> Self {
        Self {
            key: key.to_owned(),
            reason,
        }
    }

    /// A short message naming the key.
    #[must_use]
    pub fn message(&self) -> String {
        format!("{}: {}", self.key, self.reason)
    }
}

impl UiPrefs {
    /// The preferences of a stored object, leniently: every key that is
    /// missing, unknown or invalid keeps its default.
    #[must_use]
    pub fn from_stored(stored: &Value) -> Self {
        let mut prefs = Self::default();
        if let Value::Object(map) = stored {
            for (key, value) in map {
                // One bad key never spoils the others.
                let _ = prefs.apply_one(key, value);
            }
        }
        prefs
    }

    /// Applies a partial update: every key must be known and valid, or
    /// nothing changes.
    pub fn apply(&mut self, patch: &Map<String, Value>) -> Result<(), PrefsError> {
        if patch.len() > MAX_PATCH_KEYS {
            return Err(PrefsError::new("(body)", "too many keys"));
        }
        let mut next = self.clone();
        for (key, value) in patch {
            next.apply_one(key, value)?;
        }
        *self = next;
        Ok(())
    }

    /// The stored (and API) JSON form.
    #[must_use]
    pub fn to_value(&self) -> Value {
        serde_json::to_value(self).unwrap_or(Value::Null)
    }

    fn apply_one(&mut self, key: &str, value: &Value) -> Result<(), PrefsError> {
        let bad = |reason| PrefsError::new(key, reason);
        match key {
            "quality" => {
                self.quality = match value {
                    Value::Null => None,
                    Value::String(text) if text == "auto" => None,
                    _ => {
                        let height = value
                            .as_u64()
                            .and_then(|height| u16::try_from(height).ok())
                            .filter(|height| QUALITIES.contains(height))
                            .ok_or_else(|| bad("must be auto or one of the offered heights"))?;
                        Some(height)
                    }
                };
            }
            "codec" => {
                self.codec = match value.as_str() {
                    Some("auto") => Codec::Auto,
                    Some("av1") => Codec::Av1,
                    Some("vp9") => Codec::Vp9,
                    Some("h264") => Codec::H264,
                    _ => return Err(bad("must be auto, av1, vp9 or h264")),
                };
            }
            "bufferSeconds" => {
                self.buffer_seconds = value
                    .as_u64()
                    .and_then(|seconds| u16::try_from(seconds).ok())
                    .filter(|seconds| BUFFER_SECONDS.contains(seconds))
                    .ok_or_else(|| bad("must be a whole number from 10 to 120"))?;
            }
            "subtitles" => {
                self.subtitles = match value {
                    Value::Null => None,
                    Value::String(text) if text.is_empty() || text == "off" => None,
                    Value::String(text) if is_language_tag(text) => Some(text.clone()),
                    _ => return Err(bad("must be off or a language tag such as en")),
                };
            }
            "autoplayNext" => self.autoplay_next = boolean(value).ok_or_else(|| bad(BOOL))?,
            "theme" => {
                self.theme = match value.as_str() {
                    Some("system") => Theme::System,
                    Some("dark") => Theme::Dark,
                    Some("light") => Theme::Light,
                    _ => return Err(bad("must be system, dark or light")),
                };
            }
            "feedHideWatched" => {
                self.feed_hide_watched = boolean(value).ok_or_else(|| bad(BOOL))?
            }
            "feedView" => {
                self.feed_view = match value.as_str() {
                    Some("newest") => FeedView::Newest,
                    Some("channel") => FeedView::Channel,
                    _ => return Err(bad("must be newest or channel")),
                };
            }
            "collapseComments" => {
                self.collapse.comments = boolean(value).ok_or_else(|| bad(BOOL))?;
            }
            "collapseDescription" => {
                self.collapse.description = boolean(value).ok_or_else(|| bad(BOOL))?;
            }
            "collapseRelated" => {
                self.collapse.related = boolean(value).ok_or_else(|| bad(BOOL))?;
            }
            _ => return Err(bad("unknown preference")),
        }
        Ok(())
    }
}

const BOOL: &str = "must be true or false";

fn boolean(value: &Value) -> Option<bool> {
    value.as_bool()
}

/// A plausible BCP 47 language tag: 2–12 ASCII letters, digits and
/// hyphens, starting with a letter.
fn is_language_tag(text: &str) -> bool {
    (2..=12).contains(&text.len())
        && text.starts_with(|c: char| c.is_ascii_alphabetic())
        && text.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

/// The user's preferences: the defaults when none are stored (or without
/// an account database).
///
/// # Errors
/// A 503 when the stored preferences cannot be read (logged; decisions-d:
/// the defaults would silently replace the user's choices).
pub async fn load_prefs<E>(state: &ApiState<E>, user: Uuid) -> Result<UiPrefs, ApiError> {
    let Some(db) = &state.db else {
        return Ok(UiPrefs::default());
    };
    match db.user_preferences(user).await {
        Ok(Some(stored)) => Ok(UiPrefs::from_stored(&stored)),
        Ok(None) => Ok(UiPrefs::default()),
        Err(error) => {
            crate::accounts::storage_warning("loading preferences", &error);
            Err(ApiError::service_unavailable(PREFS_UNAVAILABLE).user_facing())
        }
    }
}

/// The 503 text when the stored preferences cannot be read.
const PREFS_UNAVAILABLE: &str =
    "Preferences are temporarily unavailable. Please try again in a minute.";

/// Applies `patch` to the user's stored preferences and saves the result.
pub async fn update_prefs<E>(
    state: &ApiState<E>,
    user: Uuid,
    patch: &Map<String, Value>,
) -> Result<UiPrefs, ApiError> {
    let Some(db) = &state.db else {
        return Err(ApiError::not_found(NOT_ENABLED).user_facing());
    };
    let mut prefs = load_prefs(state, user).await?;
    prefs
        .apply(patch)
        .map_err(|error| ApiError::invalid_request(error.message()).user_facing())?;
    db.set_user_preferences(user, &prefs.to_value())
        .await
        .map_err(|_| ApiError::unavailable("preferences storage failed").user_facing())?;
    Ok(prefs)
}

/// `GET /x/preferences`: the caller's preferences (defaults when none are
/// stored).
pub(crate) async fn x_get_preferences<E>(
    State(state): State<ApiState<E>>,
    headers: HeaderMap,
) -> Result<Json<UiPrefs>, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    if state.db.is_none() {
        return Err(ApiError::not_found(NOT_ENABLED).user_facing());
    }
    let user = session_user(&state, None, &headers).await?;
    Ok(Json(load_prefs(&state, user.id).await?))
}

/// `PATCH /x/preferences`: change some preferences (a JSON object of
/// camelCase keys); answers the whole result. An unknown key or a bad value
/// is a 400 and changes nothing.
pub(crate) async fn x_patch_preferences<E>(
    State(state): State<ApiState<E>>,
    headers: HeaderMap,
    Json(patch): Json<Map<String, Value>>,
) -> Result<Json<UiPrefs>, ApiError>
where
    E: Extractor + Send + Sync + 'static,
{
    if state.db.is_none() {
        return Err(ApiError::not_found(NOT_ENABLED).user_facing());
    }
    let user = session_user(&state, None, &headers).await?;
    Ok(Json(update_prefs(&state, user.id, &patch).await?))
}

#[cfg(test)]
#[path = "preferences_tests.rs"]
mod tests;
