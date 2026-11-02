//! Rewriting manifest URLs to proxy-relative paths with a `host` param.

use url::Url;

/// Resolves `url` against `base` and, if the resolved host equals an allowed
/// domain or is a subdomain of one (the same rule as `upstream_url`), returns
/// the proxy-relative form: the path, the original query in order, and a
/// `host` param. Otherwise returns `None` (the URL is left unchanged).
pub(crate) fn localize_url(url: &str, base: &Url, allowed: &[String]) -> Option<String> {
    let resolved = base.join(url).ok()?;
    let host = resolved.host_str()?.to_ascii_lowercase();
    if !allowed
        .iter()
        .any(|domain| host == *domain || host.ends_with(&format!(".{domain}")))
    {
        return None;
    }
    let path = resolved.path();
    let query = resolved.query().unwrap_or("");
    if query.is_empty() {
        Some(format!("{path}?host={host}"))
    } else {
        Some(format!("{path}?{query}&host={host}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn allowed() -> Vec<String> {
        vec!["googlevideo.com".to_string()]
    }

    fn base() -> Url {
        Url::parse("https://rr1---sn.googlevideo.com/videoplayback?e=1&pl=12").expect("base parses")
    }

    #[test]
    fn absolute_googlevideo_url_becomes_proxy_relative() {
        let localized = localize_url(
            "https://rr2---sn.googlevideo.com/seg.mp4?e=1&ip=1.2.3.4",
            &base(),
            &allowed(),
        )
        .expect("host allowed");
        assert_eq!(
            localized,
            "/seg.mp4?e=1&ip=1.2.3.4&host=rr2---sn.googlevideo.com"
        );
    }

    #[test]
    fn relative_url_resolves_against_base() {
        let localized = localize_url("seg-1.mp4", &base(), &allowed()).expect("base host allowed");
        assert_eq!(localized, "/seg-1.mp4?host=rr1---sn.googlevideo.com");
    }

    #[test]
    fn disallowed_host_is_none() {
        assert_eq!(
            localize_url("https://evil.com/seg.mp4", &base(), &allowed()),
            None
        );
    }

    #[test]
    fn keeps_existing_query_order() {
        let localized = localize_url(
            "https://rr2---sn.googlevideo.com/m.m3u8?ip=1.2.3.4&e=1",
            &base(),
            &allowed(),
        )
        .expect("host allowed");
        assert_eq!(
            localized,
            "/m.m3u8?ip=1.2.3.4&e=1&host=rr2---sn.googlevideo.com"
        );
    }
}
