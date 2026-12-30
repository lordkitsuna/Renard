//! The `POST /videoplayback` passthrough: streams the client request body
//! straight to the upstream, for SABR/UMP uploads.

use std::time::{SystemTime, UNIX_EPOCH};

use axum::body::Body;
use axum::extract::{Request, State};
use axum::http::{HeaderMap, header};
use axum::response::Response;
use url::Url;

use crate::expiry::is_expired;
use crate::proxy_error::ProxyError;
use crate::query_pairs::query_pairs;
use crate::response_headers::response_headers;
use crate::upstream_url::upstream_url;
use crate::video_playback::{ProxyState, USER_AGENT, is_video_host};

/// The request headers that may be forwarded to the upstream on a POST.
pub(crate) const FORWARDED_REQUEST_HEADERS: [&str; 2] = ["content-type", "accept"];

/// Builds the upstream POST request. The client body is streamed through,
/// never buffered, and only `FORWARDED_REQUEST_HEADERS` are copied.
pub(crate) fn upstream_post(
    client: &reqwest::Client,
    url: Url,
    headers: &HeaderMap,
    body: Body,
) -> reqwest::RequestBuilder {
    let mut builder = client.post(url).header(header::USER_AGENT, USER_AGENT);
    for name in FORWARDED_REQUEST_HEADERS {
        if let Some(value) = headers.get(name) {
            builder = builder.header(name, value);
        }
    }
    builder.body(reqwest::Body::wrap_stream(body.into_data_stream()))
}

/// Streams a `POST /videoplayback` request body to the upstream and streams
/// the response back, keeping the upstream status.
pub async fn video_playback_post(
    State(state): State<ProxyState>,
    request: Request,
) -> Result<Response, ProxyError> {
    let (parts, body) = request.into_parts();
    let pairs = query_pairs(parts.uri.query().unwrap_or(""));
    let now_secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system clock is after 1970")
        .as_secs();
    let expire = pairs
        .iter()
        .find_map(|(key, value)| (key == "expire").then_some(value.as_str()));
    if is_expired(expire, now_secs) {
        return Err(ProxyError::Expired);
    }
    let url = upstream_url(parts.uri.path(), &pairs, &state.config)?;
    let host = url.host_str().unwrap_or_default();
    if !is_video_host(host) {
        return Err(ProxyError::HostNotAllowed(host.to_string()));
    }
    let upstream_response = upstream_post(&state.client, url, &parts.headers, body)
        .send()
        .await?;
    let headers = upstream_response.headers().clone();
    let status = upstream_response.status();
    crate::proxy_error::refuse_redirect(status)?;
    let mut response = Response::builder()
        .status(status)
        .body(Body::from_stream(upstream_response.bytes_stream()))
        .expect("a built response is valid");
    *response.headers_mut() = response_headers(&headers, None);
    Ok(response)
}

#[cfg(test)]
mod tests {
    use std::net::SocketAddr;

    use axum::body::{Body, Bytes};
    use axum::extract::Request;
    use axum::http::{HeaderMap, StatusCode, header};
    use axum::routing::post;
    use tower::ServiceExt;
    use url::Url;

    use super::upstream_post;
    use crate::proxy_config::ProxyConfig;
    use crate::router;
    use crate::video_playback::ProxyState;

    const MOCK_PATH: &str = "/videoplayback";

    /// Starts the mock router on a random loopback port and returns its
    /// address. The mock accepts arbitrarily large bodies.
    async fn start_mock_upstream(router: axum::Router) -> SocketAddr {
        let router = router.layer(axum::extract::DefaultBodyLimit::disable());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            axum::serve(listener, router).await.unwrap();
        });
        addr
    }

    /// Returns the byte count of the POST body, with a UMP content type.
    async fn echo_body_length(body: Bytes) -> (HeaderMap, String) {
        let mut headers = HeaderMap::new();
        headers.insert(
            header::CONTENT_TYPE,
            "application/vnd.yt-ump".parse().unwrap(),
        );
        (headers, body.len().to_string())
    }

    /// Returns the names of the request headers the mock received, joined by `;`.
    async fn echo_header_names(headers: HeaderMap) -> String {
        headers
            .iter()
            .map(|(name, _)| name.as_str())
            .collect::<Vec<_>>()
            .join(";")
    }

    fn mock_url(addr: SocketAddr) -> Url {
        Url::parse(&format!("http://{addr}{MOCK_PATH}")).unwrap()
    }

    #[tokio::test]
    async fn streams_a_large_post_body() {
        let addr =
            start_mock_upstream(axum::Router::new().route(MOCK_PATH, post(echo_body_length))).await;
        const CHUNK: usize = 64 * 1024;
        const CHUNKS: usize = 5 * 1024 * 1024 / CHUNK;
        let chunks = (0..CHUNKS).map(|_| Ok::<Vec<u8>, axum::Error>(vec![0u8; CHUNK]));
        let body = Body::from_stream(futures_util::stream::iter(chunks));
        let mut headers = HeaderMap::new();
        headers.insert(
            header::CONTENT_TYPE,
            "application/x-protobuf".parse().unwrap(),
        );
        let response = upstream_post(&reqwest::Client::new(), mock_url(addr), &headers, body)
            .send()
            .await
            .unwrap();
        let status = response.status();
        let content_type = response
            .headers()
            .get(header::CONTENT_TYPE)
            .unwrap()
            .to_str()
            .unwrap()
            .to_string();
        let text = response.text().await.unwrap();
        assert_eq!(status, StatusCode::OK);
        assert_eq!(content_type, "application/vnd.yt-ump");
        assert_eq!(text, "5242880");
    }

    #[tokio::test]
    async fn only_allowed_request_headers_are_forwarded() {
        let addr =
            start_mock_upstream(axum::Router::new().route(MOCK_PATH, post(echo_header_names)))
                .await;
        let mut headers = HeaderMap::new();
        headers.insert(
            header::CONTENT_TYPE,
            "application/x-protobuf".parse().unwrap(),
        );
        headers.insert(header::ACCEPT, "application/vnd.yt-ump".parse().unwrap());
        headers.insert(header::COOKIE, "a=b".parse().unwrap());
        headers.insert(header::AUTHORIZATION, "Bearer secret".parse().unwrap());
        let response = upstream_post(
            &reqwest::Client::new(),
            mock_url(addr),
            &headers,
            Body::empty(),
        )
        .send()
        .await
        .unwrap();
        let received = response.text().await.unwrap();
        assert!(
            received.contains("content-type"),
            "content-type is forwarded"
        );
        assert!(received.contains("accept"), "accept is forwarded");
        assert!(!received.contains("cookie"), "cookie must not be forwarded");
        assert!(
            !received.contains("authorization"),
            "authorization must not be forwarded"
        );
    }

    #[tokio::test]
    async fn post_rejects_non_video_host() {
        let state = ProxyState {
            client: reqwest::Client::new(),
            config: ProxyConfig::default(),
            image_cache: None,
        };
        let app = router(state);
        let request = Request::builder()
            .method("POST")
            .uri("/videoplayback?host=i.ytimg.com&x=1")
            .body(Body::empty())
            .unwrap();
        let response = app.oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    }

    /// Proxy responses come from Renard's own origin: none may be sniffed
    /// or run as a page there.
    #[tokio::test]
    async fn every_proxy_response_is_hardened() {
        let state = ProxyState {
            client: reqwest::Client::new(),
            config: ProxyConfig::default(),
            image_cache: None,
        };
        let request = Request::builder()
            .uri("/vi/x/hq.jpg?host=evil.example")
            .body(Body::empty())
            .unwrap();
        let response = router(state).oneshot(request).await.unwrap();
        let headers = response.headers();
        assert_eq!(headers[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
        assert!(
            headers[header::CONTENT_SECURITY_POLICY]
                .to_str()
                .unwrap()
                .starts_with("sandbox"),
            "a sandboxing CSP"
        );
    }
}
