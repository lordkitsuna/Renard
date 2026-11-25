//! Hosts the proxy is allowed to fetch from.

/// The hosts the proxy is allowed to fetch from.
#[derive(Debug, Clone)]
pub struct ProxyConfig {
    /// Allowed hosts, in full form (no wildcards).
    pub allowed_domains: Vec<String>,
    /// When set, every request must carry a matching `qhash`.
    pub hash_secret: Option<String>,
}

impl Default for ProxyConfig {
    fn default() -> Self {
        Self {
            allowed_domains: vec![
                "youtube.com".to_string(),
                "googlevideo.com".to_string(),
                "ytimg.com".to_string(),
                "ggpht.com".to_string(),
                "googleusercontent.com".to_string(),
                "ttvnw.net".to_string(),
                "jtvnw.net".to_string(),
            ],
            hash_secret: None,
        }
    }
}
