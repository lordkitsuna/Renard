//! Stream and image proxy replacing piped-proxy.
//!
//! Fetches videoplayback and images from allowlisted hosts, honours the
//! range/host query params and rewrites DASH/HLS manifests to local URLs.

mod byte_range;
mod captions_proxy;
mod cors;
mod expiry;
mod host_match;
mod http_client;
pub mod image_cache;
mod image_proxy;
mod localize_url;
mod manifest_proxy;
mod proxied_url;
mod proxy_config;
mod proxy_error;
mod query_hash;
mod query_pairs;
mod response_headers;
mod twitch_media;
mod twitch_vod_media;
mod upstream_url;
mod video_playback;
mod video_playback_post;

pub use crate::expiry::is_expired;
pub use crate::host_match::is_host_under;
pub use crate::http_client::{client, redirect_allowed};
pub use crate::proxied_url::{proxied_url, proxied_url_with_prefix};
pub use crate::proxy_config::ProxyConfig;
pub use crate::proxy_error::ProxyError;
pub use crate::query_hash::{PrefixedQueryHash, qhash_matches, query_hash};
pub use crate::video_playback::{ProxyState, router};
