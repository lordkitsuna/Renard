//! Twitch OAuth (device-code flow) and Helix chat sending for our own
//! registered application.
//!
//! The app is a **public client**: the device-code grant needs no client
//! secret (none exists), and the client id is a public identifier (see
//! [`TWITCH_APP_CLIENT_ID`]). The flow: [`TwitchOAuthClient::start_device`]
//! returns the user code to show; the caller polls [`poll_device`] until it
//! yields [`DevicePoll::Authorized`]; the stored access token is refreshed
//! with [`refresh`] and can be checked with [`validate`]. Sending uses the
//! Helix chat-messages endpoint with the *user's* token.
//!
//! Tokens and device codes are secrets: nothing here logs them, and error
//! values never carry an upstream body that could contain one.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::Deserialize;
use url::Url;

use crate::twitch::gql::TWITCH_APP_CLIENT_ID;

#[cfg(test)]
#[path = "oauth_tests.rs"]
mod tests;

/// The OAuth token endpoint base (`id.twitch.tv` for the public app).
const IDENTITY_BASE: &str = "https://id.twitch.tv";

/// The Helix API base (`api.twitch.tv`).
const HELIX_BASE: &str = "https://api.twitch.tv";

/// The device-flow codes the token endpoint answers while polling.
const DEVICE_POLL_CODES: [&str; 4] = [
    "authorization_pending",
    "slow_down",
    "expired_token",
    "access_denied",
];

/// The only scope sending chat needs (no `chat:read`: our chat reads stay
/// anonymous through the web GQL path).
pub const CHAT_SEND_SCOPE: &str = "user:write:chat";

/// The device flow the user must confirm at `verification_uri`. Its
/// `Debug` hides the device code.
#[derive(Clone)]
pub struct DeviceFlow {
    /// The code the user types at the verification URI. Not a secret.
    pub user_code: String,
    /// The URL the user opens to confirm.
    pub verification_uri: String,
    /// How long the flow stays valid.
    pub expires_in: Duration,
    /// How often the server should poll.
    pub interval: Duration,
    /// The device code: server-side only, never sent to a browser.
    pub device_code: String,
}

/// The tokens of a linked account. Its `Debug` hides both tokens.
#[derive(Clone)]
pub struct TokenSet {
    /// The access token (short-lived; refresh before use).
    pub access_token: String,
    /// The refresh token (may be absent for some app types; sending then
    /// requires a relink once the access token expires).
    pub refresh_token: Option<String>,
    /// When the access token expires.
    pub expires_at: SystemTime,
    /// The granted scopes, space-split.
    pub scopes: Vec<String>,
}

/// What `Debug` prints in place of a secret.
const REDACTED: &str = "<redacted>";

impl std::fmt::Debug for DeviceFlow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DeviceFlow")
            .field("user_code", &self.user_code)
            .field("verification_uri", &self.verification_uri)
            .field("expires_in", &self.expires_in)
            .field("interval", &self.interval)
            .field("device_code", &REDACTED)
            .finish()
    }
}

impl std::fmt::Debug for TokenSet {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TokenSet")
            .field("access_token", &REDACTED)
            .field(
                "refresh_token",
                &self.refresh_token.as_ref().map(|_| REDACTED),
            )
            .field("expires_at", &self.expires_at)
            .field("scopes", &self.scopes)
            .finish()
    }
}

/// The answer of [`TwitchOAuthClient::poll_device`].
#[derive(Debug, Clone)]
pub enum DevicePoll {
    /// The user has not confirmed yet; keep polling at `interval`.
    Pending {
        /// The interval to poll at (grows on `slow_down`).
        interval: Duration,
    },
    /// The user is slow; back off to this longer interval.
    SlowDown {
        /// The new, longer interval to poll at.
        interval: Duration,
    },
    /// The user confirmed: these are the account tokens.
    Authorized(TokenSet),
    /// The flow expired; the user must start again.
    Expired,
    /// The user (or Twitch) denied the authorization.
    Denied,
}

/// What [`TwitchOAuthClient::validate`] learned about an access token.
#[derive(Debug, Clone)]
pub struct TokenValidation {
    /// The Twitch user id the token belongs to.
    pub user_id: String,
    /// The Twitch login of that user.
    pub login: String,
    /// The granted scopes.
    pub scopes: Vec<String>,
    /// When the token expires (absent on some responses).
    pub expires_in: Option<Duration>,
}

/// Who a message is sent as and to which channel.
#[derive(Debug, Clone)]
pub struct SendTarget {
    /// The broadcaster's Twitch user id.
    pub broadcaster_id: String,
    /// The sender's Twitch user id (the linked account).
    pub sender_id: String,
}

/// The receipt of a send that Twitch accepted.
#[derive(Debug, Clone)]
pub struct SendReceipt {
    /// The message id Twitch assigned.
    pub message_id: String,
    /// The categories of the dropped message, when `is_sent` was false.
    pub categories: Vec<String>,
}

/// A failure of the OAuth or Helix call. The payloads are short fixed
/// texts or Twitch's own machine-readable codes; token values from request
/// bodies can never appear here.
#[derive(Debug, thiserror::Error)]
pub enum TwitchOAuthError {
    /// The input is invalid for this endpoint (empty message, bad id).
    #[error("invalid input")]
    InvalidInput,
    /// The user has not confirmed the device flow yet.
    #[error("authorization pending")]
    Pending,
    /// The flow expired before the user confirmed.
    #[error("device flow expired")]
    Expired,
    /// The user (or Twitch) denied the authorization.
    #[error("authorization denied")]
    Denied,
    /// The user must link again: the tokens were revoked or rejected and
    /// no usable refresh remains.
    #[error("tokens no longer usable; relink required")]
    RelinkRequired,
    /// The Helix call answered 401: refresh the token and retry.
    #[error("access token rejected; refresh required")]
    TokenExpired,
    /// Twitch answered it is rate limiting this request (Helix 429).
    #[error("Twitch is rate limiting this request")]
    Throttled,
    /// Helix refused the message (400/403): the caller is missing a scope
    /// or the broadcaster forbids it.
    #[error("Twitch refused the request: {reason}")]
    Forbidden {
        /// Twitch's status or `error` field, truncated.
        reason: String,
    },
    /// The message was accepted but dropped by Twitch's AutoMod.
    #[error("message held by Twitch")]
    Dropped {
        /// The `drop_reason.categories` of the answer.
        categories: Vec<String>,
    },
    /// The transport or the response shape failed.
    #[error("Twitch OAuth/Helix request failed")]
    Transport,
    /// Twitch answered with an unexpected status.
    #[error("Twitch answered {status}")]
    Upstream {
        /// The HTTP status.
        status: u16,
    },
}

/// The OAuth/Helix client for our registered application.
#[derive(Clone)]
pub struct TwitchOAuthClient {
    http: reqwest::Client,
    client_id: String,
    identity_base: Url,
    helix_base: Url,
}

impl TwitchOAuthClient {
    /// Builds a client for the public Twitch endpoints with the built-in
    /// application client id.
    ///
    /// # Panics
    /// Panics if the hardcoded endpoint URLs are not valid `Url`s or the
    /// HTTP client cannot be built (no TLS backend).
    #[must_use]
    pub fn web() -> Self {
        let http = reqwest::Client::builder()
            .redirect(crate::twitch::redirect::twitch_redirect_policy())
            .build()
            .expect("the client builder is valid");
        Self::new(
            http,
            TWITCH_APP_CLIENT_ID,
            Url::parse(IDENTITY_BASE).expect("a valid url"),
            Url::parse(HELIX_BASE).expect("a valid url"),
        )
    }

    /// Builds a client with an explicit http client, client id and
    /// endpoint bases (tests point these at a local stub).
    #[must_use]
    pub fn new(
        http: reqwest::Client,
        client_id: &str,
        identity_base: Url,
        helix_base: Url,
    ) -> Self {
        Self {
            http,
            client_id: client_id.to_string(),
            identity_base,
            helix_base,
        }
    }

    /// Starts a device-code flow for the chat-sending scope.
    ///
    /// # Errors
    /// Returns [`TwitchOAuthError`] on transport or upstream failures.
    pub async fn start_device(&self) -> Result<DeviceFlow, TwitchOAuthError> {
        let body = form(&[
            ("client_id", self.client_id.as_str()),
            ("scopes", CHAT_SEND_SCOPE),
        ]);
        let value = self
            .post_form_json(&self.join("oauth2/device"), &body, None)
            .await?;
        let parsed: DeviceJson =
            serde_json::from_value(value).map_err(|_| TwitchOAuthError::Transport)?;
        Ok(DeviceFlow {
            user_code: parsed.user_code,
            verification_uri: parsed.verification_uri,
            expires_in: Duration::from_secs(parsed.expires_in),
            interval: Duration::from_secs(parsed.interval.max(1)),
            device_code: parsed.device_code,
        })
    }

    /// Polls a started device flow once.
    ///
    /// # Errors
    /// Returns the [`TwitchOAuthError`] variants the endpoint can signal
    /// (never `Pending`/`Expired`/`Denied`/`TokenExpired`/`Dropped`/
    /// `Throttled` from this method: those arrive as [`DevicePoll`] arms or
    /// are impossible here).
    pub async fn poll_device(&self, device_code: &str) -> Result<DevicePoll, TwitchOAuthError> {
        let body = form(&[
            ("client_id", self.client_id.as_str()),
            ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
            ("device_code", device_code),
        ]);
        let (status, value) = self
            .post_form(&self.join("oauth2/token"), &body, None)
            .await?;
        let parsed: TokenJson =
            serde_json::from_value(value).map_err(|_| TwitchOAuthError::Transport)?;
        if status == reqwest::StatusCode::OK {
            return Ok(DevicePoll::Authorized(parsed.into_token_set()?));
        }
        // Twitch documents the code in `message`
        // (`{"status":400,"message":"authorization_pending"}`); the OAuth
        // standard puts it in `error`. Accept either.
        let code = [parsed.error.as_deref(), parsed.message.as_deref()]
            .into_iter()
            .flatten()
            .find(|code| DEVICE_POLL_CODES.contains(code));
        match code {
            Some("authorization_pending") => Ok(DevicePoll::Pending {
                interval: Duration::from_secs(parsed.interval.unwrap_or(5).max(1)),
            }),
            Some("slow_down") => Ok(DevicePoll::SlowDown {
                interval: Duration::from_secs(parsed.interval.unwrap_or(10).max(1)),
            }),
            Some("expired_token") => Ok(DevicePoll::Expired),
            Some("access_denied") => Ok(DevicePoll::Denied),
            _ => Err(upstream_status(status)),
        }
    }

    /// Refreshes an account's tokens (public client: no secret).
    ///
    /// # Errors
    /// [`RelinkRequired`] when Twitch rejects the
    /// refresh token; transport/upstream errors otherwise.
    pub async fn refresh(&self, refresh_token: &str) -> Result<TokenSet, TwitchOAuthError> {
        if refresh_token.is_empty() {
            return Err(TwitchOAuthError::InvalidInput);
        }
        let body = form(&[
            ("client_id", self.client_id.as_str()),
            ("grant_type", "refresh_token"),
            ("refresh_token", refresh_token),
        ]);
        self.post_token(&self.join("oauth2/token"), &body).await
    }

    /// Validates an access token and returns the account it belongs to.
    ///
    /// # Errors
    /// [`RelinkRequired`] on 401 (the token was
    /// revoked); transport/upstream errors otherwise.
    pub async fn validate(&self, access_token: &str) -> Result<TokenValidation, TwitchOAuthError> {
        let value = self
            .get_bearer_json(&self.join("oauth2/validate"), access_token)
            .await?;
        let parsed: ValidateJson =
            serde_json::from_value(value).map_err(|_| TwitchOAuthError::Transport)?;
        Ok(TokenValidation {
            user_id: parsed.user_id,
            login: parsed.login,
            scopes: parsed.scopes,
            expires_in: parsed.expires_in.map(Duration::from_secs),
        })
    }

    /// Revokes the refresh token of an account, best effort: an error is
    /// only worth logging, the local row is deleted either way.
    ///
    /// # Errors
    /// Transport or upstream failures (the caller ignores them).
    pub async fn revoke(&self, refresh_token: &str) -> Result<(), TwitchOAuthError> {
        if refresh_token.is_empty() {
            return Ok(());
        }
        let body = form(&[
            ("client_id", self.client_id.as_str()),
            ("token", refresh_token),
        ]);
        // A successful revoke answers 200 with an empty body.
        let (status, _) = self
            .post_form(&self.join("oauth2/revoke"), &body, None)
            .await?;
        if status.is_success() {
            Ok(())
        } else {
            Err(upstream_status(status))
        }
    }

    /// Sends one message to a channel as the linked user (Helix chat
    /// messages). `sender_id` must match the token's user; the broadcaster
    /// id comes from channel resolution.
    ///
    /// # Errors
    /// Maps Helix answers onto [`TwitchOAuthError`]: 401 →
    /// [`TokenExpired`], 429 → Throttled, 400/403 →
    /// Forbidden, `is_sent: false` → Dropped.
    pub async fn send(
        &self,
        access_token: &str,
        target: &SendTarget,
        text: &str,
    ) -> Result<SendReceipt, TwitchOAuthError> {
        if text.is_empty() || target.broadcaster_id.is_empty() || target.sender_id.is_empty() {
            return Err(TwitchOAuthError::InvalidInput);
        }
        let url = self
            .helix_base
            .join("helix/chat/messages")
            .map_err(|_| TwitchOAuthError::Transport)?;
        let url = {
            let mut url = url;
            url.query_pairs_mut()
                .append_pair("broadcaster_id", &target.broadcaster_id)
                .append_pair("sender_id", &target.sender_id);
            url
        };
        let body = serde_json::json!({ "message": text }).to_string();
        let (status, value) = self
            .post_json(&url, &body, access_token)
            .await
            .map_err(|error| match error {
                TwitchOAuthError::Upstream { status: 401 } => TwitchOAuthError::TokenExpired,
                other => other,
            })?;
        // Helix answers a successful send with 201 or 202 (202 when the
        // message was created but AutoMod is holding it).
        if status == reqwest::StatusCode::CREATED || status == reqwest::StatusCode::ACCEPTED {
            let parsed: HelixSendJson =
                serde_json::from_value(value).map_err(|_| TwitchOAuthError::Transport)?;
            let entry = parsed
                .data
                .into_iter()
                .next()
                .ok_or(TwitchOAuthError::Transport)?;
            if entry.is_sent {
                return Ok(SendReceipt {
                    message_id: entry.id,
                    categories: Vec::new(),
                });
            }
            return Err(TwitchOAuthError::Dropped {
                categories: entry.drop_reason.map_or_else(Vec::new, |r| r.categories),
            });
        }
        Err(helix_error(status, &parsed_error(&value)))
    }

    /// The application client id (public).
    #[must_use]
    pub fn client_id(&self) -> &str {
        &self.client_id
    }

    async fn post_form_json(
        &self,
        url: &Url,
        body: &str,
        bearer: Option<&str>,
    ) -> Result<serde_json::Value, TwitchOAuthError> {
        self.post_form(url, body, bearer)
            .await
            .map(|(_, value)| value)
    }

    async fn post_token(&self, url: &Url, body: &str) -> Result<TokenSet, TwitchOAuthError> {
        let (status, value) = self.post_form(url, body, None).await?;
        if status != reqwest::StatusCode::OK {
            let error = parsed_error(&value);
            // Twitch answers a dead refresh token with
            // `{"error":"Bad Request","message":"Invalid refresh token"}`.
            let message = value
                .get("message")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("");
            let rejected = matches!(error.as_str(), "invalid_grant" | "invalid_refresh_token")
                || message.eq_ignore_ascii_case("invalid refresh token");
            return Err(if rejected {
                TwitchOAuthError::RelinkRequired
            } else {
                upstream_status(status)
            });
        }
        let parsed: TokenJson =
            serde_json::from_value(value).map_err(|_| TwitchOAuthError::Transport)?;
        parsed.into_token_set()
    }

    async fn post_form(
        &self,
        url: &Url,
        body: &str,
        bearer: Option<&str>,
    ) -> Result<(reqwest::StatusCode, serde_json::Value), TwitchOAuthError> {
        let mut request = self
            .http
            .post(url.clone())
            .header(
                reqwest::header::CONTENT_TYPE,
                "application/x-www-form-urlencoded",
            )
            .header("Client-Id", self.client_id.as_str())
            .body(body.to_string());
        if let Some(token) = bearer {
            request = request.bearer_auth(token);
        }
        self.exchange(request).await
    }

    async fn post_json(
        &self,
        url: &Url,
        body: &str,
        bearer: &str,
    ) -> Result<(reqwest::StatusCode, serde_json::Value), TwitchOAuthError> {
        let request = self
            .http
            .post(url.clone())
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .header("Client-Id", self.client_id.as_str())
            .bearer_auth(bearer)
            .body(body.to_string());
        self.exchange(request).await
    }

    async fn get_bearer_json(
        &self,
        url: &Url,
        bearer: &str,
    ) -> Result<serde_json::Value, TwitchOAuthError> {
        let request = self
            .http
            .get(url.clone())
            .header("Client-Id", self.client_id.as_str())
            .bearer_auth(bearer);
        let (status, value) = self.exchange(request).await?;
        if status != reqwest::StatusCode::OK {
            return Err(helix_error(status, &parsed_error(&value)));
        }
        Ok(value)
    }

    /// Sends the request and parses the JSON answer; any non-error status
    /// comes back with its body, and the caller decides what it means.
    async fn exchange(
        &self,
        request: reqwest::RequestBuilder,
    ) -> Result<(reqwest::StatusCode, serde_json::Value), TwitchOAuthError> {
        let response = request
            .send()
            .await
            .map_err(|_| TwitchOAuthError::Transport)?;
        let status = response.status();
        if status == reqwest::StatusCode::TOO_MANY_REQUESTS {
            return Err(TwitchOAuthError::Throttled);
        }
        if status.is_server_error() {
            return Err(TwitchOAuthError::Upstream {
                status: status.as_u16(),
            });
        }
        let bytes = response
            .bytes()
            .await
            .map_err(|_| TwitchOAuthError::Transport)?;
        // An empty body (the revoke endpoint's success) is `null`; the
        // callers that need fields fail on it as on any other shape.
        let value: serde_json::Value = if bytes.is_empty() {
            serde_json::Value::Null
        } else {
            serde_json::from_slice(&bytes).map_err(|_| TwitchOAuthError::Transport)?
        };
        Ok((status, value))
    }

    fn join(&self, path: &str) -> Url {
        self.identity_base
            .join(path)
            .unwrap_or_else(|_| self.identity_base.clone())
    }
}

/// A device-flow answer from `POST /oauth2/device`.
#[derive(Deserialize)]
struct DeviceJson {
    device_code: String,
    user_code: String,
    verification_uri: String,
    #[serde(default)]
    expires_in: u64,
    #[serde(default)]
    interval: u64,
}

/// A token-endpoint answer (success fields plus the error fields).
#[derive(Deserialize)]
struct TokenJson {
    #[serde(default)]
    access_token: String,
    #[serde(default)]
    refresh_token: Option<String>,
    #[serde(default)]
    expires_in: u64,
    #[serde(default, deserialize_with = "de_scopes")]
    scope: Vec<String>,
    #[serde(default)]
    error: Option<String>,
    /// Where Twitch itself puts the device-flow code (see `poll_device`).
    #[serde(default)]
    message: Option<String>,
    #[serde(default)]
    interval: Option<u64>,
}

impl TokenJson {
    fn into_token_set(self) -> Result<TokenSet, TwitchOAuthError> {
        if self.access_token.is_empty() {
            return Err(TwitchOAuthError::Transport);
        }
        Ok(TokenSet {
            expires_at: now()
                .checked_add(Duration::from_secs(self.expires_in))
                .unwrap_or_else(now),
            scopes: self.scope,
            access_token: self.access_token,
            refresh_token: self.refresh_token.filter(|token| !token.is_empty()),
        })
    }
}

/// A `GET /oauth2/validate` answer.
#[derive(Deserialize)]
struct ValidateJson {
    #[serde(default)]
    user_id: String,
    login: String,
    #[serde(default, deserialize_with = "de_scopes")]
    scopes: Vec<String>,
    #[serde(default)]
    expires_in: Option<u64>,
}

/// The wrapper of a Helix chat-messages answer.
#[derive(Deserialize)]
struct HelixSendJson {
    #[serde(default)]
    data: Vec<HelixMessageJson>,
}

/// One message entry of a Helix chat-messages answer.
#[derive(Deserialize)]
struct HelixMessageJson {
    #[serde(rename = "message_id", default)]
    id: String,
    #[serde(default)]
    is_sent: bool,
    #[serde(default)]
    drop_reason: Option<HelixDropReasonJson>,
}

/// The `drop_reason` of a held-back message.
#[derive(Deserialize)]
struct HelixDropReasonJson {
    #[serde(default)]
    categories: Vec<String>,
}

/// Deserializes a scopes field: Twitch sends an array of strings on
/// `validate` and (per its docs) sometimes on the token endpoint, while the
/// OAuth standard sends one space-separated string. Accept both.
fn de_scopes<'de, D>(deserializer: D) -> Result<Vec<String>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Raw {
        List(Vec<String>),
        Text(String),
    }
    Ok(match Raw::deserialize(deserializer)? {
        Raw::List(items) => items,
        Raw::Text(text) => split_scopes(&text),
    })
}

/// Splits an OAuth scope string (space-separated).
fn split_scopes(scope: &str) -> Vec<String> {
    scope
        .split_whitespace()
        .map(str::to_string)
        .collect::<Vec<String>>()
}

/// Encodes form fields the way reqwest's `form()` feature would (the
/// dependency here is feature-light, so the pair encoding is done with
/// `url` directly).
fn form(fields: &[(&str, &str)]) -> String {
    let mut body = String::new();
    for (name, value) in fields {
        if !body.is_empty() {
            body.push('&');
        }
        body.push_str(&url::form_urlencoded::byte_serialize(name.as_bytes()).collect::<String>());
        body.push('=');
        body.push_str(&url::form_urlencoded::byte_serialize(value.as_bytes()).collect::<String>());
    }
    body
}

/// Twitch's machine-readable `error` field of a JSON body (truncated),
/// or the empty string. Never includes token material: only this key.
fn parsed_error(value: &serde_json::Value) -> String {
    value
        .get("error")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("")
        .chars()
        .take(64)
        .collect::<String>()
}

/// The error for an unexpected OAuth status.
fn upstream_status(status: reqwest::StatusCode) -> TwitchOAuthError {
    if status.is_client_error() {
        TwitchOAuthError::Transport
    } else {
        TwitchOAuthError::Upstream {
            status: status.as_u16(),
        }
    }
}

/// Maps a Helix error status plus Twitch's `error` field onto the typed
/// error.
fn helix_error(status: reqwest::StatusCode, reason: &str) -> TwitchOAuthError {
    match status.as_u16() {
        401 => TwitchOAuthError::TokenExpired,
        403 => TwitchOAuthError::Forbidden {
            reason: bounded(reason, "forbidden"),
        },
        400 => TwitchOAuthError::Forbidden {
            reason: bounded(reason, "bad request"),
        },
        429 => TwitchOAuthError::Throttled,
        _ => TwitchOAuthError::Upstream {
            status: status.as_u16(),
        },
    }
}

/// Twitch's reason if non-empty, else a fixed fallback, capped.
fn bounded(reason: &str, fallback: &str) -> String {
    if reason.is_empty() {
        fallback.to_string()
    } else {
        reason.chars().take(64).collect::<String>()
    }
}

/// The current wall-clock time.
fn now() -> SystemTime {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(SystemTime::UNIX_EPOCH, |elapsed| {
            SystemTime::UNIX_EPOCH + elapsed
        })
}
