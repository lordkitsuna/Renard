//! The public URL clients use to reach this server.

use std::str::FromStr;

use url::Url;

/// A base URL clients use to reach this server: http or https, with a host,
/// and no query, fragment or trailing slash.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublicUrl(Url);

impl PublicUrl {
    /// The base of the proxy URLs handed out in API responses.
    pub fn proxy_base(&self) -> String {
        // A special-scheme URL serializes its empty path as "/", which would
        // double the slash before "proxy"; strip any trailing slashes.
        let base = self.base();
        format!("{base}/proxy")
    }

    /// The public base URL (scheme, host, port, optional path prefix),
    /// without a trailing slash.
    #[must_use]
    pub fn base(&self) -> String {
        self.0.as_str().trim_end_matches('/').to_owned()
    }
}

impl Default for PublicUrl {
    fn default() -> Self {
        // The default `listen` address, 127.0.0.1:8080.
        Self::try_from("http://127.0.0.1:8080".to_string()).expect("the default parses")
    }
}

impl TryFrom<String> for PublicUrl {
    type Error = String;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        value.parse()
    }
}

impl FromStr for PublicUrl {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let value = value.trim_end_matches('/');
        let url = Url::parse(value).map_err(|err| format!("not a URL: {err}"))?;
        if !matches!(url.scheme(), "http" | "https") {
            return Err(format!(
                "the scheme must be http or https, got '{}'",
                url.scheme()
            ));
        }
        if url.host_str().is_none() {
            return Err("the URL must have a host".to_string());
        }
        if url.query().is_some() {
            return Err("the URL must not have a query".to_string());
        }
        if url.fragment().is_some() {
            return Err("the URL must not have a fragment".to_string());
        }
        Ok(Self(url))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_is_loopback_8080() {
        let url = PublicUrl::default();
        assert_eq!(url.proxy_base(), "http://127.0.0.1:8080/proxy");
    }

    #[test]
    fn http_and_https_parse() {
        let http = PublicUrl::try_from("http://127.0.0.1:8080".to_string()).expect("http parses");
        let https =
            PublicUrl::try_from("https://piped.example.com".to_string()).expect("https parses");
        assert_eq!(http.proxy_base(), "http://127.0.0.1:8080/proxy");
        assert_eq!(https.proxy_base(), "https://piped.example.com/proxy");
    }

    #[test]
    fn trailing_slash_is_removed() {
        let url = PublicUrl::try_from("https://piped.example.com/".to_string())
            .expect("trailing slash is allowed");
        assert_eq!(url.proxy_base(), "https://piped.example.com/proxy");
    }

    #[test]
    fn a_path_prefix_is_kept() {
        let url = PublicUrl::try_from("https://example.com/piped".to_string())
            .expect("path prefix parses");
        assert_eq!(url.proxy_base(), "https://example.com/piped/proxy");
    }

    #[test]
    fn base_is_the_url_without_trailing_slash() {
        let url = PublicUrl::try_from("https://piped.example.com/".to_string())
            .expect("trailing slash is allowed");
        assert_eq!(url.base(), "https://piped.example.com");
        let url = PublicUrl::try_from("https://example.com/piped".to_string())
            .expect("path prefix parses");
        assert_eq!(url.base(), "https://example.com/piped");
    }

    #[test]
    fn ftp_scheme_is_rejected() {
        assert!(
            PublicUrl::try_from("ftp://example.com".to_string()).is_err(),
            "ftp is not a public URL scheme"
        );
    }

    #[test]
    fn query_and_fragment_are_rejected() {
        assert!(
            PublicUrl::try_from("https://example.com/?q=1".to_string()).is_err(),
            "a query is not part of the public URL"
        );
        assert!(
            PublicUrl::try_from("https://example.com/#top".to_string()).is_err(),
            "a fragment is not part of the public URL"
        );
    }

    #[test]
    fn garbage_is_rejected() {
        assert!(
            PublicUrl::try_from("not a url".to_string()).is_err(),
            "garbage does not parse"
        );
    }
}
