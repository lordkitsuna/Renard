//! Building the upstream URL from the `host` query parameter.

use url::Url;

use crate::host_match::is_host_under;
use crate::proxy_config::ProxyConfig;
use crate::proxy_error::ProxyError;

/// Builds the upstream URL for `path` from the query `pairs`.
///
/// The `host` pair is required, must consist of ASCII letters, digits, `.`
/// and `-`, and must equal an allowed domain or be a subdomain of one.
/// Every other pair is forwarded in original order, except `host`, `qhash`
/// and `rewrite`.
pub fn upstream_url(
    path: &str,
    query: &[(String, String)],
    config: &ProxyConfig,
) -> Result<Url, ProxyError> {
    let host = query
        .iter()
        .find_map(|(key, value)| (key == "host").then_some(value))
        .ok_or(ProxyError::MissingHost)?
        .to_ascii_lowercase();
    if host.is_empty()
        || !host
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-'))
    {
        return Err(ProxyError::HostNotAllowed(host));
    }
    let allowed = config
        .allowed_domains
        .iter()
        .any(|domain| is_host_under(&host, domain));
    if !allowed {
        return Err(ProxyError::HostNotAllowed(host));
    }
    // The values are already percent-encoded from the client's query, so they
    // are joined verbatim to avoid double-encoding (which would break `sig`).
    let query_string = query
        .iter()
        .filter(|(key, _)| !matches!(key.as_str(), "host" | "qhash" | "rewrite"))
        .map(|(key, value)| format!("{key}={value}"))
        .collect::<Vec<_>>()
        .join("&");
    let full = if query_string.is_empty() {
        format!("https://{host}{path}")
    } else {
        format!("https://{host}{path}?{query_string}")
    };
    let url = Url::parse(&full)?;
    if url.host_str() != Some(host.as_str()) {
        return Err(ProxyError::HostNotAllowed(host));
    }
    Ok(url)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url(query: &[(&str, &str)]) -> Result<Url, ProxyError> {
        let pairs: Vec<(String, String)> = query
            .iter()
            .map(|(key, value)| (key.to_string(), value.to_string()))
            .collect();
        upstream_url("/videoplayback", &pairs, &ProxyConfig::default())
    }

    #[test]
    fn keeps_order_and_drops_host_qhash_rewrite() {
        let url = url(&[
            ("host", "googlevideo.com"),
            ("expire", "1234"),
            ("range", "0-9"),
            ("qhash", "abcdef"),
            ("rewrite", "yes"),
            ("pl", "12"),
        ])
        .expect("allowed host");
        assert_eq!(
            url.query(),
            Some("expire=1234&range=0-9&pl=12"),
            "order kept, host/qhash/rewrite dropped"
        );
    }

    #[test]
    fn rejects_missing_host() {
        let error = url(&[("expire", "1234")]).expect_err("no host");
        assert!(matches!(error, ProxyError::MissingHost), "got {error:?}");
    }

    #[test]
    fn rejects_disallowed_host() {
        let error = url(&[("host", "evil.com")]).expect_err("host not allowed");
        assert!(
            matches!(error, ProxyError::HostNotAllowed(_)),
            "got {error:?}"
        );
    }

    #[test]
    fn rejects_spoofed_subdomain() {
        let error = url(&[("host", "googlevideo.com.evil.com")]).expect_err("host not allowed");
        assert!(
            matches!(error, ProxyError::HostNotAllowed(_)),
            "got {error:?}"
        );
    }

    #[test]
    fn accepts_subdomain() {
        let url = url(&[("host", "rr1---sn-abc.googlevideo.com")]).expect("subdomain allowed");
        assert_eq!(url.host_str(), Some("rr1---sn-abc.googlevideo.com"));
    }

    #[test]
    fn rejects_hosts_with_special_characters() {
        for host in [
            "evil.com#.googlevideo.com",
            "evil.com/.googlevideo.com",
            "evil.com?.googlevideo.com",
            "user@evil.com",
            "evil.com:443",
            "evil.com%2F.googlevideo.com",
            "",
        ] {
            let error = url(&[("host", host)]).expect_err("host not allowed");
            assert!(
                matches!(error, ProxyError::HostNotAllowed(_)),
                "{host} -> {error:?}"
            );
        }
    }

    #[test]
    fn accepts_uppercase_host() {
        let url = url(&[("host", "RR1---SN-ABC.GOOGLEVIDEO.COM")]).expect("host allowed");
        assert_eq!(url.host_str(), Some("rr1---sn-abc.googlevideo.com"));
    }
}
