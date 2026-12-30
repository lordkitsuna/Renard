//! The production [`TwitchChatSend`]: the OAuth client from `sources` plus
//! the encrypted token rows from `db`, behind the small trait the `/x/`
//! chat-send routes call. Everything that can fail here fails as a plain
//! enum value; the routes own the HTTP mapping.
//!
//! The pending link's device code is kept by the route layer (in memory,
//! short-lived); this adapter receives it on every poll and is the only
//! place it ever goes upstream.

use std::sync::Arc;
use std::time::SystemTime;

use time::OffsetDateTime;

use crate::x_chat_twitch::{
    ChatSendFuture, DeviceStart, LinkStartError, LinkStatus, SendOutcome, TwitchAccountView,
    TwitchChatSend,
};

/// The real sender: talks to Twitch and to the `twitch_accounts` table.
/// Built once at startup when a token key is configured; cheap to clone.
#[derive(Clone)]
pub struct TwitchChatSender {
    oauth: Arc<sources::TwitchOAuthClient>,
    twitch: Arc<sources::TwitchSource>,
    db: Arc<db::Db>,
    key: Arc<db::TokenKey>,
}

impl TwitchChatSender {
    /// Wires the sender to its collaborators.
    pub fn new(
        oauth: Arc<sources::TwitchOAuthClient>,
        twitch: Arc<sources::TwitchSource>,
        db: Arc<db::Db>,
        key: Arc<db::TokenKey>,
    ) -> Self {
        Self {
            oauth,
            twitch,
            db,
            key,
        }
    }
}

impl TwitchChatSend for TwitchChatSender {
    fn start_device(&self) -> ChatSendFuture<Result<DeviceStart, LinkStartError>> {
        let oauth = Arc::clone(&self.oauth);
        Box::pin(async move {
            let flow = oauth
                .start_device()
                .await
                .map_err(|_| LinkStartError::Upstream)?;
            Ok(DeviceStart {
                user_code: flow.user_code,
                verification_uri: flow.verification_uri,
                expires_in: flow.expires_in,
                interval: flow.interval,
                device_code: flow.device_code,
            })
        })
    }

    fn poll_link(&self, user_id: uuid::Uuid, device_code: &str) -> ChatSendFuture<LinkStatus> {
        let (oauth, db, key) = (
            Arc::clone(&self.oauth),
            Arc::clone(&self.db),
            Arc::clone(&self.key),
        );
        let device_code = device_code.to_string();
        Box::pin(async move {
            let poll = match oauth.poll_device(&device_code).await {
                Ok(poll) => poll,
                Err(sources::TwitchOAuthError::Pending) => return LinkStatus::Pending,
                Err(sources::TwitchOAuthError::Expired) => return LinkStatus::Expired,
                Err(_) => return LinkStatus::Failed,
            };
            match poll {
                sources::DevicePoll::Authorized(tokens) => {
                    store_tokens(oauth, db, key, user_id, tokens).await
                }
                sources::DevicePoll::Pending { .. } => LinkStatus::Pending,
                sources::DevicePoll::SlowDown { interval } => LinkStatus::SlowDown { interval },
                sources::DevicePoll::Expired => LinkStatus::Expired,
                sources::DevicePoll::Denied => LinkStatus::Failed,
            }
        })
    }

    fn account(&self, user_id: uuid::Uuid) -> ChatSendFuture<Option<TwitchAccountView>> {
        let db = Arc::clone(&self.db);
        Box::pin(async move {
            let account = db.twitch_account(user_id).await.ok().flatten()?;
            Some(TwitchAccountView {
                login: account.login,
                display_name: account.display_name,
                scopes: account.scopes,
                expires_at: account.expires_at,
            })
        })
    }

    fn unlink(&self, user_id: uuid::Uuid) -> ChatSendFuture<bool> {
        let (oauth, db, key) = (
            Arc::clone(&self.oauth),
            Arc::clone(&self.db),
            Arc::clone(&self.key),
        );
        Box::pin(async move {
            // A row this key cannot open (a changed key, a tampered row)
            // is still the user's link: it is deleted without a revoke.
            let credential = match db.twitch_credential(&key, user_id).await {
                Ok(Some(credential)) => Some(credential),
                Ok(None) => return false,
                Err(_) => None,
            };
            // Best-effort revoke: an already-revoked or dead token is no
            // reason to keep the row or refuse the unlink.
            if let Some(refresh) = credential
                .as_ref()
                .and_then(|credential| credential.refresh_token.as_deref())
            {
                let _ = oauth.revoke(refresh).await;
            }
            db.delete_twitch_account(user_id).await.is_ok()
        })
    }

    fn send<'a>(
        &'a self,
        user_id: uuid::Uuid,
        login: &'a str,
        text: &'a str,
    ) -> ChatSendFuture<SendOutcome> {
        let (oauth, twitch, db, key) = (
            Arc::clone(&self.oauth),
            Arc::clone(&self.twitch),
            Arc::clone(&self.db),
            Arc::clone(&self.key),
        );
        let login = login.to_string();
        let text = text.to_string();
        Box::pin(async move {
            // No link, or one this key cannot open, needs a new link; a
            // database failure is no reason to tell the viewer to relink.
            let credential = match db.twitch_credential(&key, user_id).await {
                Ok(Some(credential)) => credential,
                Ok(None) | Err(db::DbError::SecretSeal) => return SendOutcome::RelinkRequired,
                Err(_) => return SendOutcome::Upstream,
            };
            // Resolve the channel id first: the lookup is anonymous and
            // cheap, and an unknown channel must not be answered with a
            // token problem.
            let broadcaster_id = match twitch.resolve_logins(&[login]).await {
                Ok(found) => match found.into_iter().find_map(|(_, channel)| channel) {
                    Some(channel) => channel.id,
                    None => return SendOutcome::UnknownChannel,
                },
                Err(_) => return SendOutcome::Upstream,
            };
            let target = sources::SendTarget {
                broadcaster_id,
                sender_id: credential.account.twitch_user_id.clone(),
            };
            let first = oauth.send(&credential.access_token, &target, &text).await;
            let error = match first {
                Ok(_) => return SendOutcome::Sent,
                Err(error) => error,
            };
            // One expired access token is expected, not a failure: refresh,
            // persist the rotated pair, and retry the send once.
            if !matches!(error, sources::TwitchOAuthError::TokenExpired) {
                return map_send_error(error);
            }
            let Some(refresh_token) = credential.refresh_token.clone() else {
                return SendOutcome::RelinkRequired;
            };
            let refreshed = match oauth.refresh(&refresh_token).await {
                Ok(tokens) => tokens,
                Err(sources::TwitchOAuthError::RelinkRequired) => {
                    return SendOutcome::RelinkRequired;
                }
                Err(_) => return SendOutcome::Upstream,
            };
            if db
                .update_twitch_tokens(
                    &key,
                    user_id,
                    &refreshed.access_token,
                    refreshed.refresh_token.as_deref(),
                    offset_of(&refreshed.expires_at),
                )
                .await
                .is_err()
            {
                return SendOutcome::Upstream;
            }
            match oauth.send(&refreshed.access_token, &target, &text).await {
                Ok(_) => SendOutcome::Sent,
                Err(other) => map_send_error(other),
            }
        })
    }
}

/// Turns an authorised device poll into the stored row: validate the token
/// (it names the viewer), then persist. Any failure is a failed link, never
/// a half-stored one.
async fn store_tokens(
    oauth: Arc<sources::TwitchOAuthClient>,
    db: Arc<db::Db>,
    key: Arc<db::TokenKey>,
    user_id: uuid::Uuid,
    tokens: sources::TokenSet,
) -> LinkStatus {
    let Ok(who) = oauth.validate(&tokens.access_token).await else {
        return LinkStatus::Failed;
    };
    let input = db::TwitchAccountInput {
        twitch_user_id: &who.user_id,
        login: &who.login,
        display_name: &who.login,
        scopes: &who.scopes.join(" "),
        access_token: &tokens.access_token,
        refresh_token: tokens.refresh_token.as_deref(),
        expires_at: offset_of(&tokens.expires_at),
    };
    match db.upsert_twitch_account(&key, user_id, &input).await {
        Ok(_) => LinkStatus::Linked { login: who.login },
        Err(_) => LinkStatus::Failed,
    }
}

/// Maps a Helix send failure onto the outcome the route understands.
fn map_send_error(error: sources::TwitchOAuthError) -> SendOutcome {
    match error {
        sources::TwitchOAuthError::TokenExpired
        | sources::TwitchOAuthError::RelinkRequired
        | sources::TwitchOAuthError::Denied => SendOutcome::RelinkRequired,
        sources::TwitchOAuthError::Throttled => SendOutcome::RateLimited,
        sources::TwitchOAuthError::Forbidden { .. } => SendOutcome::TwitchRefused,
        sources::TwitchOAuthError::Dropped { categories } => SendOutcome::Dropped { categories },
        sources::TwitchOAuthError::Upstream { .. }
        | sources::TwitchOAuthError::Transport
        | sources::TwitchOAuthError::InvalidInput
        | sources::TwitchOAuthError::Pending
        | sources::TwitchOAuthError::Expired => SendOutcome::Upstream,
    }
}

/// `SystemTime` to `OffsetDateTime`; a time before the epoch is floored at
/// the epoch, which simply makes the token count as already expired.
fn offset_of(at: &SystemTime) -> OffsetDateTime {
    let unix = at
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    OffsetDateTime::from_unix_timestamp(unix).unwrap_or_else(|_| OffsetDateTime::now_utc())
}

#[cfg(test)]
#[path = "twitch_chat_send_tests.rs"]
mod tests;
