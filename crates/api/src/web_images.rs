//! Web-UI images through the proxy (owner 12-14): a middleware on the
//! `/ui` router stores the request's proxy base and signing secret, and
//! [`proxied_image`] rewrites an image URL with them while a page renders.
//! Pages then load every image from the instance itself, and the CSP allows
//! images from `'self'` only.

use axum::extract::{Request, State};
use axum::middleware::Next;
use axum::response::Response;
use extractor::Extractor;

use crate::ApiState;
use crate::proxy_images::proxy_any_image;

tokio::task_local! {
    /// The proxy base and signing secret of the request being rendered.
    static IMAGE_PROXY: (String, Option<String>);
}

/// Runs the rest of the `/ui` request with its image-proxy settings set.
pub async fn with_image_proxy<E>(
    State(state): State<ApiState<E>>,
    request: Request,
    next: Next,
) -> Response
where
    E: Extractor + Send + Sync + 'static,
{
    let settings = (
        state.public_url_proxy_base.clone(),
        state.hash_secret.clone(),
    );
    IMAGE_PROXY.scope(settings, next.run(request)).await
}

/// `url` routed through the image proxy (Twitch CDN images through its
/// `/twitch` route). Same-site paths and URLs already under the proxy base
/// are kept, and so is everything outside a `/ui` request (unit tests).
#[must_use]
pub fn proxied_image(url: &str) -> String {
    if url.starts_with('/') {
        return url.to_owned();
    }
    IMAGE_PROXY
        .try_with(|(base, secret)| {
            if url.starts_with(base.as_str()) {
                return url.to_owned();
            }
            proxy_any_image(Some(url.to_owned()), base, secret.as_deref())
                .unwrap_or_else(|| url.to_owned())
        })
        .unwrap_or_else(|_| url.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn images_are_proxied_inside_a_request_only() {
        let url = "https://i.ytimg.com/vi/dQw4w9WgXcQ/hqdefault.jpg";
        assert_eq!(proxied_image(url), url, "outside a request");
        let settings = ("https://rp.example/proxy".to_owned(), None);
        let inside = IMAGE_PROXY
            .scope(settings, async {
                (
                    proxied_image(url),
                    proxied_image("https://static-cdn.jtvnw.net/a-300x300.png"),
                    proxied_image("/ui/static/logo.svg"),
                    proxied_image("https://rp.example/proxy/vi/x.jpg?host=i.ytimg.com"),
                )
            })
            .await;
        assert_eq!(
            inside.0,
            "https://rp.example/proxy/vi/dQw4w9WgXcQ/hqdefault.jpg?host=i.ytimg.com"
        );
        assert!(
            inside
                .1
                .starts_with("https://rp.example/proxy/twitch/a-300x300.png"),
            "{}",
            inside.1
        );
        assert_eq!(inside.2, "/ui/static/logo.svg", "same-site paths stay");
        assert_eq!(
            inside.3, "https://rp.example/proxy/vi/x.jpg?host=i.ytimg.com",
            "already proxied"
        );
    }
}
