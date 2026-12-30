//! One SABR streaming endpoint, and how to talk to it.
//!
//! The YouTube SABR protocol is one URL that stays open for a long time.
//! The client POSTs a protobuf request body and gets back a UMP binary
//! stream (see `crate::ump`) that can run for hours. YouTube also rotates
//! that URL periodically: each response can tell the client to move to a
//! new URL. This module owns the two things that make that awkward to call
//! directly — the query parameters that belong on every request to the
//! endpoint, and the redirect rotation that keeps the session alive.
//!
//! ## This module does not log secrets
//!
//! The full streaming URL is a credential: its path embeds a signed token.
//! Anything that leaves this module as a [`TransportError`] carries only an
//! error kind and a message; the URL is never interpolated into one (a
//! reqwest error's `Display` names its URL, so it is stripped first, see
//! [`TransportError::from_reqwest`]), and [`TransportResponse`]'s `Debug`
//! shows only the status.

use futures_util::Stream;
use futures_util::stream::BoxStream;

#[cfg(test)]
#[path = "transport_tests.rs"]
mod transport_tests;

use std::time::Duration;

/// Every limit this module applies, named.
const CONNECT_TIMEOUT_SECS: u64 = 15;
const READ_IDLE_TIMEOUT_SECS: u64 = 30;
const POOL_IDLE_TIMEOUT_SECS: u64 = 30;

/// A stream of body chunks. `BoxStream` keeps the idle-timeout wrapper
/// (a generator-style stream) nameable without spelling out its type.
pub type ChunkStream<'a> = BoxStream<'a, Result<bytes::Bytes, TransportError>>;

/// The fixed query flag on every SABR request (`alr=yes`).
pub const ALR_PARAMETER: &str = "yes";

/// The transport error type. Deliberately message-only: it is what the
/// driver reports upward, and it must never carry the URL.
#[derive(Debug)]
pub struct TransportError {
    /// What kind of failure this is (a short tag like `"connect"`, `"body"`,
    /// `"http-status"`). For logs, never user-facing.
    kind: &'static str,
    /// Error display text: our own text, or a reqwest error's with its URL
    /// removed ([`TransportError::from_reqwest`]).
    message: String,
}

impl TransportError {
    /// Build an error from a reqwest error. reqwest's `Display` ends with
    /// `for url (...)`, the signed request URL: the URL is removed first,
    /// and the causes (connect, TLS, I/O errors) are appended instead, so
    /// the message says what failed without naming where.
    pub(crate) fn from_reqwest(kind: &'static str, error: reqwest::Error) -> Self {
        let error = error.without_url();
        let mut message = error.to_string();
        let mut cause = std::error::Error::source(&error);
        while let Some(inner) = cause {
            message.push_str(": ");
            message.push_str(&inner.to_string());
            cause = std::error::Error::source(inner);
        }
        Self { kind, message }
    }

    /// Build an error from a kind tag and the source error's `Display` text
    /// (scripted transports in tests).
    #[cfg(test)]
    pub(crate) fn new(kind: &'static str, source: &dyn std::fmt::Display) -> Self {
        Self {
            kind,
            message: source.to_string(),
        }
    }

    /// The kind tag.
    pub fn kind(&self) -> &'static str {
        self.kind
    }

    /// The message text. Safe to log.
    pub fn message(&self) -> &str {
        &self.message
    }
}

impl std::fmt::Display for TransportError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.kind, self.message)
    }
}

impl std::error::Error for TransportError {}

/// The query parameters that belong on every request to one endpoint.
///
/// YouTube's SABR streaming endpoints carry two query parameters on every
/// request, including the first one: a per-session nonce and a per-request
/// sequence number. `content_playback_nonce` identifies this playback
/// session; `rn` is a per-session monotonically increasing request counter.
/// They are not secret.
#[derive(Debug, Clone, serde::Serialize)]
pub struct SabrQuery {
    /// The per-session nonce (`cpn` on the wire).
    #[serde(rename = "cpn")]
    pub content_playback_nonce: String,
    /// The client version (`cver`), which the browser adds; `None` sends
    /// nothing.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cver: Option<String>,
    /// The per-session request counter (`rn` on the wire).
    pub rn: u64,
    /// The "allow SABR" flag: always `yes` on SABR endpoints. The fields
    /// are in the browser's order (cpn, cver, rn, alr; capture 12-24).
    #[serde(rename = "alr")]
    pub alr: &'static str,
}

impl SabrQuery {
    /// Build the query for request number `rn` in this session.
    pub fn new(content_playback_nonce: String, rn: u64) -> Self {
        Self {
            content_playback_nonce,
            cver: None,
            rn,
            alr: ALR_PARAMETER,
        }
    }

    /// Adds the client version (`cver`) the browser sends.
    #[must_use]
    pub fn with_client_version(mut self, version: String) -> Self {
        self.cver = Some(version);
        self
    }
}

/// The response headers from a successful SABR request.
pub struct TransportResponse {
    /// HTTP status code.
    pub status: u16,
    /// The `Content-Type` header, if any.
    pub content_type: Option<String>,
    /// The response body stream. Each `Ok` is one chunk. Chunks may be
    /// any size; the UMP layer assembles frames across chunk boundaries.
    /// The stream errors when the connection drops or an idle timeout
    /// fires; the driver then ends the session or restarts.
    pub body: ChunkStream<'static>,
}

impl std::fmt::Debug for TransportResponse {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // The body stream and its chunk contents are never printed; the
        // response content type can leak endpoint parameters, so it is
        // omitted too.
        f.debug_struct("TransportResponse")
            .field("status", &self.status)
            .finish_non_exhaustive()
    }
}

/// The SABR transport: one endpoint URL, reused across requests.
///
/// A transport is built once, then used to issue requests to rotating URLs.
/// The client is built lazily on first use (so a constructor cannot fail);
/// the connection pool is reused across all requests on this transport.
#[derive(Clone)]
pub struct HttpSabrTransport {
    client: std::sync::OnceLock<reqwest::Client>,
    user_agent: Option<String>,
    /// The browser's own headers (client hints, `Accept-Language`), set for
    /// a session that presents a browser.
    browser_headers: Option<Vec<(String, String)>>,
}

impl HttpSabrTransport {
    /// Create a transport. No connections are made here.
    pub fn new() -> Self {
        Self {
            client: std::sync::OnceLock::new(),
            user_agent: None,
            browser_headers: None,
        }
    }

    /// Send what the browser's `fetch` of a SABR request sends besides its
    /// user agent (capture 2026-12-24): `Accept: */*`, no content type,
    /// the fetch metadata of a cross-site request from the watch page and
    /// `headers` (the browser's client hints and `Accept-Language`).
    #[must_use]
    pub fn with_browser_headers(mut self, headers: Vec<(String, String)>) -> Self {
        self.browser_headers = Some(headers);
        self
    }

    /// Send `user_agent` on every request. A SABR session must present
    /// the user agent of its client identity
    /// ([`crate::SabrClientIdentity::user_agent`]).
    #[must_use]
    pub fn with_user_agent(mut self, user_agent: impl Into<String>) -> Self {
        self.user_agent = Some(user_agent.into());
        self
    }

    /// The lazily-built shared client. If the builder ever rejects these
    /// fixed options, every request fails as a `"client"` transport error;
    /// nothing panics.
    fn client(&self) -> Result<&reqwest::Client, TransportError> {
        if let Some(client) = self.client.get() {
            return Ok(client);
        }
        let built = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::custom(|attempt| {
                if attempt.previous().len() < MAX_HTTP_REDIRECTS
                    && is_googlevideo_url(attempt.url().as_str())
                {
                    attempt.follow()
                } else {
                    attempt.stop()
                }
            }))
            .connect_timeout(Duration::from_secs(CONNECT_TIMEOUT_SECS))
            .pool_idle_timeout(Duration::from_secs(POOL_IDLE_TIMEOUT_SECS))
            .build()
            .map_err(|e| TransportError::from_reqwest("client", e))?;
        // A racing initializer wins; both clients are equivalent.
        Ok(self.client.get_or_init(|| built))
    }
}

impl Default for HttpSabrTransport {
    fn default() -> Self {
        Self::new()
    }
}

/// What the session driver needs from the network: one POST, one body
/// stream. Making this a trait lets tests replay canned UMP byte streams
/// without touching the network.
pub trait SabrTransport {
    /// POST `body` to `url` with the SABR query parameters attached and
    /// return the response headers and body stream.
    ///
    /// The future is `Send` so the driver task can move it across threads.
    fn post(
        &self,
        url: String,
        query: &SabrQuery,
        body: Vec<u8>,
    ) -> impl std::future::Future<Output = Result<TransportResponse, TransportError>> + Send;
}

/// HTTP redirects a SABR request may follow (googlevideo hosts only).
const MAX_HTTP_REDIRECTS: usize = 5;

/// Whether `url` is an https URL on googlevideo.com or one of its
/// subdomains, without user info or a port: the only place SABR requests
/// go. A forged player response or redirect part cannot point the server
/// elsewhere.
pub fn is_googlevideo_url(url: &str) -> bool {
    let Ok(parsed) = reqwest::Url::parse(url) else {
        return false;
    };
    let host_ok = parsed
        .host_str()
        .is_some_and(|host| host == "googlevideo.com" || host.ends_with(".googlevideo.com"));
    parsed.scheme() == "https"
        && host_ok
        && parsed.username().is_empty()
        && parsed.password().is_none()
        && parsed.port().is_none()
}

impl SabrTransport for HttpSabrTransport {
    async fn post(
        &self,
        url: String,
        query: &SabrQuery,
        body: Vec<u8>,
    ) -> Result<TransportResponse, TransportError> {
        if !is_googlevideo_url(&url) {
            // The URL comes from YouTube's answers (the player response, a
            // redirect part): only googlevideo serves SABR.
            return Err(TransportError {
                kind: "host",
                message: "the SABR URL is not an https googlevideo.com URL".to_owned(),
            });
        }
        let client = self.client()?;
        let mut request = client.post(url);
        match &self.browser_headers {
            Some(headers) => {
                request = request
                    .header(reqwest::header::ACCEPT, "*/*")
                    .header(reqwest::header::CACHE_CONTROL, "no-cache")
                    .header(reqwest::header::ORIGIN, BROWSER_ORIGIN)
                    .header(reqwest::header::PRAGMA, "no-cache")
                    .header(reqwest::header::REFERER, BROWSER_REFERER)
                    .header("sec-fetch-dest", "empty")
                    .header("sec-fetch-mode", "cors")
                    .header("sec-fetch-site", "cross-site")
                    .header("sec-fetch-storage-access", "active");
                for (name, value) in headers {
                    request = request.header(name.as_str(), value.as_str());
                }
            }
            None => {
                request = request
                    .header(reqwest::header::ACCEPT, ACCEPT_CONTENT_TYPE)
                    .header(reqwest::header::CONTENT_TYPE, REQUEST_CONTENT_TYPE);
            }
        }
        if let Some(user_agent) = &self.user_agent {
            request = request.header(reqwest::header::USER_AGENT, user_agent);
        }
        let response = request
            .query(query)
            .body(body)
            .send()
            .await
            .map_err(|e| TransportError::from_reqwest("request", e))?;

        let status = response.status().as_u16();
        if !response.status().is_success() {
            // Only the code goes into the message; the URL and the response
            // body never do.
            let message = format!("server returned HTTP {status}");
            return Err(TransportError {
                kind: "http-status",
                message,
            });
        }

        let content_type = response
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .map(|s| s.to_string());

        // Wrap the body stream in an idle timeout: if no chunk arrives
        // within READ_IDLE_TIMEOUT, the stream yields an error and the
        // driver ends the session (the consumer restarts it).
        let raw = response.bytes_stream();
        let guarded = stream_with_idle_timeout(raw);
        Ok(TransportResponse {
            status,
            content_type,
            body: Box::pin(guarded),
        })
    }
}

/// The page a browser's SABR requests come from.
const BROWSER_ORIGIN: &str = "https://www.youtube.com";
const BROWSER_REFERER: &str = "https://www.youtube.com/";

/// The request body's content type (non-browser sessions; the browser's
/// `fetch` sends none).
pub const REQUEST_CONTENT_TYPE: &str = "application/octet-stream";
/// The UMP response content type: what we send in `Accept` and what
/// YouTube returns.
pub const ACCEPT_CONTENT_TYPE: &str = "application/vnd.yt-ump";
/// Alternate response content type observed in upstream implementations;
/// accepted like [`ACCEPT_CONTENT_TYPE`].
pub const USTREAMER_CONTENT_TYPE: &str = "application/vnd.youtube.yt-ustreamer";

/// Wrap a byte stream so that a gap of longer than [`READ_IDLE_TIMEOUT_SECS`]
/// between chunks yields a timeout error instead of hanging forever.
///
/// The timeout resets after each chunk, so a slow-but-alive stream is not
/// killed; only a stalled one is. There is no overall request deadline —
/// the connection lives as long as it keeps producing bytes.
fn stream_with_idle_timeout(
    body: impl Stream<Item = Result<bytes::Bytes, reqwest::Error>> + Send + 'static,
) -> impl Stream<Item = Result<bytes::Bytes, TransportError>> + Send + 'static {
    IdleTimeoutStream {
        body: Box::pin(body),
        timer: None,
    }
}

/// The state behind [`stream_with_idle_timeout`]: the inner stream plus the
/// in-flight idle timer, armed only while the body is `Pending`.
struct IdleTimeoutStream {
    body: std::pin::Pin<Box<dyn Stream<Item = Result<bytes::Bytes, reqwest::Error>> + Send>>,
    timer: Option<std::pin::Pin<Box<tokio::time::Sleep>>>,
}

impl Stream for IdleTimeoutStream {
    type Item = Result<bytes::Bytes, TransportError>;

    fn poll_next(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Option<Self::Item>> {
        let this = self.get_mut();

        // 1. An armed timer that has fired ends the stream with an error.
        if let Some(timer) = this.timer.as_mut()
            && std::pin::Pin::new(timer).poll(cx).is_ready()
        {
            this.timer = None;
            return std::task::Poll::Ready(Some(Err(TransportError {
                kind: "read-timeout",
                message: format!("no bytes received for {READ_IDLE_TIMEOUT_SECS} seconds"),
            })));
        }

        // 2. Poll the body. Any activity (data or clean end) resets the
        //    idle window.
        let item = this.body.as_mut().poll_next(cx);
        match item {
            std::task::Poll::Ready(chunk) => {
                this.timer = None;
                std::task::Poll::Ready(
                    chunk.map(|r| r.map_err(|e| TransportError::from_reqwest("body", e))),
                )
            }
            std::task::Poll::Pending => {
                // 3. Still nothing: arm the idle timer (registering it
                //    wakes this task when it elapses).
                if this.timer.is_none() {
                    let mut timer = Box::pin(tokio::time::sleep(Duration::from_secs(
                        READ_IDLE_TIMEOUT_SECS,
                    )));
                    // Poll once so the timer registers this task's waker:
                    // an unpolled `Sleep` never wakes anyone, and a truly
                    // stalled body would then never time out.
                    if timer.as_mut().poll(cx).is_ready() {
                        return std::task::Poll::Ready(Some(Err(TransportError {
                            kind: "read-timeout",
                            message: format!(
                                "no bytes received for {READ_IDLE_TIMEOUT_SECS} seconds"
                            ),
                        })));
                    }
                    this.timer = Some(timer);
                }
                std::task::Poll::Pending
            }
        }
    }
}
