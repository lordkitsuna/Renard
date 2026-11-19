//! The outgoing HTTP client of the proxy.
//!
//! Without timeouts a hanging upstream would hold a task forever; the
//! redirect policy follows at most five hops and only to `https` URLs
//! whose host is under one of the allowed domains, so a redirect can
//! never send the proxy to a host it is not allowed to fetch from.

use url::Url;

use crate::host_match::is_host_under;

/// The maximum number of redirects the client follows.
pub const MAX_REDIRECTS: usize = 5;

/// Timeout for establishing a connection.
const CONNECT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);

/// Timeout between consecutive reads of a response body.
const READ_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);

/// Whether a redirect to `target` may be followed: it must be `https`
/// and its host must equal or be a subdomain of one of `allowed_domains`.
pub fn redirect_allowed(target: &Url, allowed_domains: &[String]) -> bool {
    if target.scheme() != "https" {
        return false;
    }
    let Some(host) = target.host_str() else {
        return false;
    };
    allowed_domains
        .iter()
        .any(|domain| is_host_under(host, domain))
}

/// The proxy client with connect and read timeouts and the allowlist
/// redirect policy; a redirect that is not allowed is returned to the
/// caller instead of being followed.
///
/// # Panics
///
/// Only if the static builder configuration is invalid; it is always
/// valid, so this never happens in practice.
pub fn client(allowed_domains: &[String]) -> reqwest::Client {
    let domains = allowed_domains.to_vec();
    let policy = reqwest::redirect::Policy::custom(move |attempt| {
        let too_many = attempt.previous().len() > MAX_REDIRECTS;
        if too_many || !redirect_allowed(attempt.url(), &domains) {
            attempt.stop()
        } else {
            attempt.follow()
        }
    });
    reqwest::Client::builder()
        .connect_timeout(CONNECT_TIMEOUT)
        .read_timeout(READ_TIMEOUT)
        .redirect(policy)
        .build()
        .expect("the client builder is valid")
}

#[cfg(test)]
mod tests {
    use super::redirect_allowed;
    use url::Url;

    fn url(text: &str) -> Url {
        Url::parse(text).expect("test URL parses")
    }

    fn domains() -> Vec<String> {
        crate::ProxyConfig::default().allowed_domains
    }

    #[test]
    fn https_subdomain_of_allowed_domain_is_allowed() {
        assert!(
            redirect_allowed(
                &url("https://rr1---sn-x.googlevideo.com/videoplayback"),
                &domains()
            ),
            "https subdomain of an allowed domain is allowed"
        );
    }

    #[test]
    fn non_https_target_is_rejected() {
        assert!(
            !redirect_allowed(
                &url("http://rr1---sn-x.googlevideo.com/videoplayback"),
                &domains()
            ),
            "http targets are rejected"
        );
    }

    #[test]
    fn unrelated_host_is_rejected() {
        assert!(
            !redirect_allowed(&url("https://evil.example/videoplayback"), &domains()),
            "an unrelated host is rejected"
        );
    }

    #[test]
    fn lookalike_suffix_host_is_rejected() {
        assert!(
            !redirect_allowed(
                &url("https://googlevideo.com.evil.example/videoplayback"),
                &domains()
            ),
            "a host that only ends with the domain is rejected"
        );
    }
}
