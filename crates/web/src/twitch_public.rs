//! A Twitch channel's live state for anyone (ux-2). The signed-in user's
//! followed channels come from the live-status table the background loop
//! fills; every other channel (and every visitor without an account) is
//! asked from Twitch directly, one GQL user lookup per page view.

use api::{ApiState, ChannelRef, LiveStatus, Service, Source};
use extractor::Extractor;

use crate::twitch::TwitchLiveView;

/// What Twitch says about one login.
#[derive(Debug)]
pub(crate) enum PublicChannel {
    /// The channel is live now.
    Live(TwitchLiveView),
    /// Not live (or no such login: the page stays the offline one).
    Offline,
    /// Twitch could not be asked; treated like "not live".
    Unanswered,
}

/// The page state of `status`, the answer for `login`.
pub(crate) fn from_status(login: &str, status: Option<LiveStatus>) -> PublicChannel {
    let Some(status) = status else {
        return PublicChannel::Unanswered;
    };
    if status.live {
        return PublicChannel::Live(TwitchLiveView {
            login: login.to_owned(),
            name: status.name.unwrap_or_else(|| login.to_owned()),
            title: status.title.unwrap_or_default(),
            viewers: status.viewers.unwrap_or(0),
            started_ms: status.started_ms.unwrap_or(0),
        });
    }
    PublicChannel::Offline
}

/// Asks Twitch whether `login` is live.
pub(crate) async fn public_channel<E>(state: &ApiState<E>, login: &str) -> PublicChannel
where
    E: Extractor + Send + Sync + 'static,
{
    let channel = ChannelRef {
        service: Service::Twitch,
        id: login.to_owned(),
        login_or_handle: Some(login.to_owned()),
        name: None,
    };
    match state.twitch.live_status(&[channel]).await {
        Ok(statuses) => from_status(login, statuses.into_iter().next()),
        Err(_) => PublicChannel::Unanswered,
    }
}
