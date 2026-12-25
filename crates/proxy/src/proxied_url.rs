//! Building proxied URLs for API responses.

use url::Url;

use crate::query_hash::query_hash;
use crate::query_pairs::query_pairs;

/// Rewrites the upstream URL `original` to route through `proxy_base`,
/// appending a `host` pair and, when `hash_secret` is set, a matching
/// `qhash` pair. Returns `None` when `original` is not an https URL with a
/// host; one without a scheme (`//host/path`, as YouTube sends some channel
/// pictures) counts as https. The existing query pairs keep their order and percent encoding.
pub fn proxied_url(proxy_base: &str, original: &str, hash_secret: Option<&str>) -> Option<String> {
    proxied_url_with_prefix(proxy_base, "", original, hash_secret)
}

/// The same as [`proxied_url`], inserting `prefix` (e.g. `/twitch`) between
/// the proxy base and the upstream path, so the request reaches a route that
/// serves that family of upstreams. The `qhash` still signs the upstream
/// path, without the prefix.
pub fn proxied_url_with_prefix(
    proxy_base: &str,
    prefix: &str,
    original: &str,
    hash_secret: Option<&str>,
) -> Option<String> {
    let original = if original.starts_with("//") {
        Url::parse(&format!("https:{original}"))
    } else {
        Url::parse(original)
    };
    let original = original.ok()?;
    if original.scheme() != "https" {
        return None;
    }
    let host = original.host_str().filter(|host| !host.is_empty())?;
    let mut pairs = query_pairs(original.query().unwrap_or(""));
    pairs.push(("host".to_string(), host.to_string()));
    if let Some(secret) = hash_secret {
        pairs.push((
            "qhash".to_string(),
            query_hash(&pairs, original.path(), secret),
        ));
    }
    let query = pairs
        .iter()
        .map(|(key, value)| format!("{key}={value}"))
        .collect::<Vec<_>>()
        .join("&");
    Some(format!("{proxy_base}{prefix}{}?{query}", original.path()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proxy_config::ProxyConfig;
    use crate::proxy_error::ProxyError;
    use crate::upstream_url::upstream_url;

    const BASE: &str = "https://ex.com/proxy";

    #[test]
    fn shape_without_query() {
        let url = proxied_url(BASE, "https://i.ytimg.com/vi/x/hq.jpg", None)
            .expect("an https URL with a host is proxied");
        assert_eq!(url, "https://ex.com/proxy/vi/x/hq.jpg?host=i.ytimg.com");
    }

    #[test]
    fn an_address_without_a_scheme_counts_as_https() {
        assert_eq!(
            proxied_url(BASE, "//yt3.ggpht.com/abc=s176", None).as_deref(),
            Some("https://ex.com/proxy/abc=s176?host=yt3.ggpht.com")
        );
        assert_eq!(
            proxied_url(BASE, "//yt3.ggpht.com/abc", Some("s")),
            proxied_url(BASE, "https://yt3.ggpht.com/abc", Some("s")),
            "signed the same way"
        );
        assert_eq!(proxied_url(BASE, "/vi/x.jpg", None), None, "a path is not");
    }

    #[test]
    fn existing_query_is_kept_in_order_and_encoding() {
        let url = proxied_url(
            BASE,
            "https://googlevideo.com/videoplayback?expire=9999999999&sig=AB%2CCD",
            None,
        )
        .expect("an https URL with a host is proxied");
        assert_eq!(
            url,
            "https://ex.com/proxy/videoplayback?expire=9999999999&sig=AB%2CCD&host=googlevideo.com"
        );
    }

    #[test]
    fn http_or_missing_host_is_rejected() {
        assert!(
            proxied_url(BASE, "http://example.com/x", None).is_none(),
            "http is not proxied"
        );
        assert!(
            proxied_url(BASE, "https://:8080/x", None).is_none(),
            "a hostless URL does not parse and is not proxied"
        );
    }

    #[test]
    fn no_secret_means_no_qhash_pair() {
        let url = proxied_url(BASE, "https://example.com/x?sig=AB%2CCD", None)
            .expect("an https URL with a host is proxied");
        assert!(
            !url.contains("qhash"),
            "without a secret there is no qhash pair: {url}"
        );
    }

    #[test]
    fn round_trips_through_upstream_url_with_secret() {
        let original =
            "https://rr3---sn.googlevideo.com/videoplayback?expire=9999999999&sig=AB%2CCD";
        let proxied = proxied_url(BASE, original, Some("s")).expect("proxied URL is built");
        let suffix = proxied
            .strip_prefix(BASE)
            .expect("the proxied URL starts with the base");
        let (path, query) = suffix.split_once('?').expect("the query is present");
        let pairs = query_pairs(query);
        let config = ProxyConfig {
            hash_secret: Some("s".to_string()),
            ..ProxyConfig::default()
        };
        let upstream =
            upstream_url(path, &pairs, &config).expect("the unmodified proxied URL is accepted");
        assert_eq!(
            upstream.host_str(),
            Some("rr3---sn.googlevideo.com"),
            "the upstream host is the original host"
        );

        let mut tampered = pairs;
        tampered[1].1 = "TAMPERED".to_string();
        let error =
            upstream_url(path, &tampered, &config).expect_err("a tampered value is rejected");
        assert!(
            matches!(error, ProxyError::BadQueryHash),
            "the rejection is a BadQueryHash, got {error:?}"
        );
    }
}
