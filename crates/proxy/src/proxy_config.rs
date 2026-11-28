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
                "cdn.betterttv.net".to_string(),
                "cdn.frankerfacez.com".to_string(),
                "cdn.7tv.app".to_string(),
            ],
            hash_secret: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chat_asset_hosts_are_allowed() {
        let config = ProxyConfig::default();
        // Emote/badge CDNs used by the Twitch chat assets route; the same
        // hosts `sources::twitch::assets` validates URLs against.
        for host in [
            "static-cdn.jtvnw.net", // covered by the jtvnw.net suffix
            "cdn.betterttv.net",
            "cdn.frankerfacez.com",
            "cdn.7tv.app",
        ] {
            assert!(
                config
                    .allowed_domains
                    .iter()
                    .any(|domain| host == *domain || host.ends_with(&format!(".{domain}"))),
                "{host} must be fetchable by the image proxy: {:?}",
                config.allowed_domains
            );
        }
    }
}
