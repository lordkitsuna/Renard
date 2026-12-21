//! Web UI preferences (prefs-1): the "Preferences" section of
//! `/ui/settings` (one form for all of them) and `POST /ui/prefs`, the
//! partial update the player sends when a change made in it should stick
//! (prefs-3). Both store through [`api::update_prefs`].

use std::collections::HashMap;

use axum::body::Bytes;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use extractor::Extractor;
use maud::{Markup, html};
use serde_json::{Map, Value};
use uuid::Uuid;

use api::{
    ApiState, Codec, FeedView, PeerAddr, QUALITIES, Theme, UiPrefs, WebSession,
    WebSessionRejection, parse_form,
};

use crate::api_keys::{form_checks, render};
use crate::youtube_cookies::Notice;

/// The keys of the settings form's checkboxes (absent means off).
const CHECKBOXES: [&str; 5] = [
    "autoplayNext",
    "feedHideWatched",
    "collapseComments",
    "collapseDescription",
    "collapseRelated",
];
/// The keys the player may change on its own (`POST /ui/prefs`).
const PLAYER_KEYS: [&str; 3] = ["quality", "subtitles", "autoplayNext"];

/// A form value as the JSON the preferences expect: numbers for numeric
/// keys, booleans for switches, strings otherwise.
fn form_value(key: &str, raw: &str) -> Value {
    match key {
        "quality" | "bufferSeconds" => raw
            .parse::<u64>()
            .map_or_else(|_| Value::String(raw.to_owned()), Value::from),
        "autoplayNext"
        | "feedHideWatched"
        | "collapseComments"
        | "collapseDescription"
        | "collapseRelated" => match raw {
            "1" | "true" | "on" => Value::Bool(true),
            "0" | "false" | "off" => Value::Bool(false),
            other => Value::String(other.to_owned()),
        },
        _ => Value::String(raw.to_owned()),
    }
}

/// The full update of the settings form: every preference key present in
/// the form, and every unchecked checkbox as `false`.
pub(crate) fn settings_patch(fields: &HashMap<String, String>) -> Map<String, Value> {
    let mut patch = Map::new();
    for key in [
        "quality",
        "codec",
        "bufferSeconds",
        "subtitles",
        "theme",
        "feedView",
    ] {
        if let Some(raw) = fields.get(key) {
            patch.insert(key.to_owned(), form_value(key, raw.trim()));
        }
    }
    for key in CHECKBOXES {
        let on = fields.get(key).is_some_and(|raw| raw == "on" || raw == "1");
        patch.insert(key.to_owned(), Value::Bool(on));
    }
    patch
}

/// The player's partial update: only [`PLAYER_KEYS`]; `None` when the form
/// names any other key (besides `csrf`) or none at all.
pub(crate) fn player_patch(fields: &HashMap<String, String>) -> Option<Map<String, Value>> {
    let mut patch = Map::new();
    for (key, raw) in fields {
        if key == "csrf" {
            continue;
        }
        if !PLAYER_KEYS.contains(&key.as_str()) {
            return None;
        }
        patch.insert(key.clone(), form_value(key, raw.trim()));
    }
    (!patch.is_empty()).then_some(patch)
}

/// The subtitle languages offered in the picker (ux-5), by language tag.
const SUBTITLE_LANGUAGES: [(&str, &str); 20] = [
    ("en", "English"),
    ("es", "Spanish"),
    ("fr", "French"),
    ("de", "German"),
    ("it", "Italian"),
    ("pt", "Portuguese"),
    ("nl", "Dutch"),
    ("sv", "Swedish"),
    ("da", "Danish"),
    ("no", "Norwegian"),
    ("fi", "Finnish"),
    ("pl", "Polish"),
    ("cs", "Czech"),
    ("ru", "Russian"),
    ("uk", "Ukrainian"),
    ("tr", "Turkish"),
    ("ar", "Arabic"),
    ("hi", "Hindi"),
    ("ja", "Japanese"),
    ("ko", "Korean"),
];

/// The subtitle picker: Off and the [`SUBTITLE_LANGUAGES`]; a saved tag
/// that is not in the list stays selectable as itself.
fn subtitle_select(current: Option<&str>) -> Markup {
    let known = current.is_none_or(|tag| SUBTITLE_LANGUAGES.iter().any(|(code, _)| *code == tag));
    html! {
        select name="subtitles" {
            (option("off", "Off", current.is_none()))
            @for (code, name) in SUBTITLE_LANGUAGES {
                (option(code, name, current == Some(code)))
            }
            @if !known {
                @if let Some(tag) = current {
                    (option(tag, tag, true))
                }
            }
        }
    }
}

fn option(value: &str, label: &str, selected: bool) -> Markup {
    html! { option value=(value) selected[selected] { (label) } }
}

fn checkbox(name: &str, label: &str, checked: bool) -> Markup {
    html! {
        label class="prefs-check" {
            input type="checkbox" name=(name) checked[checked] ;
            " " (label)
        }
    }
}

/// The section markup for `prefs`.
pub(crate) fn section_body(prefs: &UiPrefs, csrf: &str, notice: Option<&Notice>) -> Markup {
    html! {
        section class="preferences" id="preferences" {
            h2 { "Preferences" }
            @if let Some(notice) = notice {
                p class=(if notice.ok { "form-notice" } else { "form-error" }) role="status" {
                    (notice.text)
                }
            }
            form class="prefs-form" method="post" action="/ui/settings/preferences"
                hx-boost="false" {
                input type="hidden" name="csrf" value=(csrf) ;
                fieldset {
                    legend { "Player" }
                    label {
                        "Default quality "
                        select name="quality" {
                            (option("auto", "Automatic", prefs.quality.is_none()))
                            @for height in QUALITIES.iter().rev() {
                                (option(&height.to_string(), &format!("{height}p"),
                                    prefs.quality == Some(*height)))
                            }
                        }
                    }
                    label {
                        "Preferred codec "
                        select name="codec" {
                            (option("auto", "Automatic", prefs.codec == Codec::Auto))
                            (option("av1", "AV1", prefs.codec == Codec::Av1))
                            (option("vp9", "VP9", prefs.codec == Codec::Vp9))
                            (option("h264", "H.264", prefs.codec == Codec::H264))
                        }
                    }
                    label {
                        "Buffer ahead (seconds) "
                        input type="number" name="bufferSeconds" min="10" max="120" step="1"
                            value=(prefs.buffer_seconds) required ;
                    }
                    label {
                        "Subtitles "
                        (subtitle_select(prefs.subtitles.as_deref()))
                    }
                    (checkbox("autoplayNext", "Play the next video automatically",
                        prefs.autoplay_next))
                }
                fieldset {
                    legend { "Pages" }
                    label {
                        "Theme "
                        select name="theme" {
                            (option("system", "Follow the system", prefs.theme == Theme::System))
                            (option("dark", "Dark", prefs.theme == Theme::Dark))
                            (option("light", "Light", prefs.theme == Theme::Light))
                        }
                    }
                    label {
                        "Feed view "
                        select name="feedView" {
                            (option("newest", "Newest first", prefs.feed_view == FeedView::Newest))
                            (option("channel", "By channel", prefs.feed_view == FeedView::Channel))
                        }
                    }
                    (checkbox("feedHideWatched", "Hide watched videos in the feed",
                        prefs.feed_hide_watched))
                    (checkbox("collapseDescription", "Collapse the description",
                        prefs.collapse.description))
                    (checkbox("collapseComments", "Collapse comments", prefs.collapse.comments))
                    (checkbox("collapseRelated", "Collapse related videos",
                        prefs.collapse.related))
                }
                button type="submit" { "Save preferences" }
            }
        }
    }
}

/// The section for `user`, or `None` without an account database.
pub(crate) async fn section<E>(
    state: &ApiState<E>,
    user: Uuid,
    csrf: &str,
    notice: Option<&Notice>,
) -> Option<Markup> {
    state.db.as_ref()?;
    let prefs = api::load_prefs(state, user).await;
    Some(section_body(&prefs, csrf, notice))
}

/// `POST /ui/settings/preferences`: save the whole form.
pub async fn save_post<E>(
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
    let (session, user) = match form_checks(&state, session, peer, &headers, &body, &fields).await {
        Ok(verified) => verified,
        Err(response) => return *response,
    };
    let notice = match api::update_prefs(&state, user, &settings_patch(&fields)).await {
        Ok(_) => Notice {
            ok: true,
            text: "Preferences saved.".to_owned(),
        },
        Err(error) => Notice {
            ok: false,
            text: error.message().to_owned(),
        },
    };
    let keys = match &state.db {
        Some(db) => db.list_api_keys(user).await.unwrap_or_default(),
        None => Vec::new(),
    };
    let notices = crate::api_keys::SectionNotices {
        prefs: Some(notice),
        ..crate::api_keys::SectionNotices::default()
    };
    let sections = crate::api_keys::settings_sections(&state, user, &session.csrf, notices).await;
    render(
        &session,
        "Settings",
        crate::api_keys::settings_page_body(&keys, &session.csrf, None, &sections),
    )
}

/// `POST /ui/prefs`: a change made in the player that should stick (only
/// quality, subtitles and autoplay). 204 on success; 400 for anything the
/// player may not change or an invalid value.
pub async fn player_post<E>(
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
    let (_session, user) = match form_checks(&state, session, peer, &headers, &body, &fields).await
    {
        Ok(verified) => verified,
        Err(response) => return *response,
    };
    let Some(patch) = player_patch(&fields) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    match api::update_prefs(&state, user, &patch).await {
        Ok(_) => StatusCode::NO_CONTENT.into_response(),
        Err(error) => error.into_response(),
    }
}

#[cfg(test)]
#[path = "preferences_tests.rs"]
mod tests;
