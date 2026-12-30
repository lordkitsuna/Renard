//! In-memory cache of per-channel chat assets (badges + BTTV/FFZ/7TV
//! emotes) for `GET /x/chat/twitch/{login}/assets`.
//!
//! The cache holds **raw upstream URLs**; the route turns them into signed
//! proxy URLs when it builds the response. A provider (or a single provider
//! within it) failing just leaves its part out of the bundle — the route
//! still answers 200. Twitch badges are always empty for now: no no-auth
//! public badge endpoint exists (see `sources::twitch::assets`).

use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::{Duration, Instant};

use tokio::sync::Mutex;

use sources::{EmoteMap, TwitchSource};

/// How long one channel's assets stay fresh.
const ASSETS_CHANNEL_TTL: Duration = Duration::from_secs(600);
/// How long the global (all-channels) sets stay fresh.
const ASSETS_GLOBAL_TTL: Duration = Duration::from_secs(3600);
/// How many channels' assets are kept at once (oldest evicted).
const ASSETS_MAX_CHANNELS: usize = 50;
/// How many emotes one response may carry at most.
const ASSETS_MAX_EMOTES: usize = 5000;

/// One assets response part: badge map entries (`<set>/<version>` -> image
/// URL) and emote entries (code -> asset), with raw upstream URLs.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AssetBundle {
    /// Badge set/version key to upstream image URL.
    pub badges: BTreeMap<String, String>,
    /// Emote code to third-party emote asset.
    pub emotes: EmoteMap,
}

/// A provider fetch resolved to its (possibly partial) bundle.
pub type AssetsFetch = Pin<Box<dyn Future<Output = AssetBundle> + Send + 'static>>;

/// Where the cache gets its assets from; the production one talks to the
/// BTTV/FFZ/7TV APIs through [`TwitchSource`], tests inject fakes.
pub trait ChatAssetsProvider: Send + Sync + 'static {
    /// The global sets (global badges and global emotes).
    fn global(&self) -> AssetsFetch;
    /// One channel's part, keyed by the validated lowercase login.
    fn channel(&self, login: String) -> AssetsFetch;
}

/// Merges `src` into `dst` (src wins on key clashes); entries beyond
/// [`ASSETS_MAX_EMOTES`] are dropped.
fn merge_emotes(dst: &mut EmoteMap, src: EmoteMap) {
    for (code, asset) in src {
        if dst.len() >= ASSETS_MAX_EMOTES {
            break;
        }
        dst.insert(code, asset);
    }
}

/// The real provider: per provider the failures are swallowed, so one dead
/// provider only leaves its part out.
pub struct TwitchChatAssets {
    twitch: Arc<TwitchSource>,
}

impl TwitchChatAssets {
    /// Builds the provider on the shared Twitch source.
    pub fn new(twitch: Arc<TwitchSource>) -> Self {
        Self { twitch }
    }
}

impl ChatAssetsProvider for TwitchChatAssets {
    fn global(&self) -> AssetsFetch {
        let twitch = Arc::clone(&self.twitch);
        Box::pin(async move {
            let mut bundle = AssetBundle::default();
            // Badges stay empty: the legacy badge CDN is retired and Helix
            // needs an OAuth token (sources::twitch::assets docs).
            let fetches = tokio::join!(
                twitch.bttv_global_emotes(),
                twitch.ffz_global_emotes(),
                twitch.seven_tv_global_emotes(),
            );
            let named = [("BTTV", fetches.0), ("FFZ", fetches.1), ("7TV", fetches.2)];
            for emotes in kept_emotes("global", named) {
                merge_emotes(&mut bundle.emotes, emotes);
            }
            bundle
        })
    }

    fn channel(&self, login: String) -> AssetsFetch {
        let twitch = Arc::clone(&self.twitch);
        Box::pin(async move {
            let mut bundle = AssetBundle::default();
            // The numeric user id for the BTTV/7TV channel endpoints comes
            // from the existing GQL lookups; unknown channels just have no
            // channel part.
            let user_id = twitch
                .resolve_logins(std::slice::from_ref(&login))
                .await
                .ok()
                .and_then(|rows| {
                    rows.into_iter()
                        .next()
                        .and_then(|(_login, channel)| channel)
                })
                .map(|channel| channel.id);
            let fetches = tokio::join!(
                twitch.ffz_room_emotes(&login),
                async {
                    match user_id.as_deref() {
                        Some(id) => twitch.bttv_channel_emotes(id).await,
                        None => Err(sources::SourceError::NotFound),
                    }
                },
                async {
                    match user_id.as_deref() {
                        Some(id) => twitch.seven_tv_channel_emotes(id).await,
                        None => Err(sources::SourceError::NotFound),
                    }
                },
            );
            let named = [("FFZ", fetches.0), ("BTTV", fetches.1), ("7TV", fetches.2)];
            for emotes in kept_emotes(&login, named) {
                merge_emotes(&mut bundle.emotes, emotes);
            }
            bundle
        })
    }
}

/// The emote maps that arrived; every failure but "not found" (a channel
/// without that provider) is logged once per fetch, naming the provider
/// and the scope (`global` or the channel login), so a provider that
/// moved or broke shows up in the journal instead of as missing emotes.
fn kept_emotes<const N: usize>(
    scope: &str,
    fetches: [(&str, Result<EmoteMap, sources::SourceError>); N],
) -> Vec<EmoteMap> {
    let mut kept = Vec::with_capacity(N);
    for (provider, fetch) in fetches {
        match fetch {
            Ok(emotes) => kept.push(emotes),
            Err(sources::SourceError::NotFound) => {}
            Err(error) => {
                let timestamp = time::OffsetDateTime::now_utc()
                    .format(&time::format_description::well_known::Rfc3339)
                    .unwrap_or_default();
                eprintln!("{timestamp} WARN chat assets: {provider} {scope} failed: {error}");
            }
        }
    }
    kept
}

/// The cache: global sets once per [`ASSETS_GLOBAL_TTL`], each channel for
/// [`ASSETS_CHANNEL_TTL`], at most [`ASSETS_MAX_CHANNELS`] channels.
#[derive(Clone)]
pub struct ChatAssetsCache {
    provider: Arc<dyn ChatAssetsProvider>,
    global: Arc<Mutex<Option<(Instant, AssetBundle)>>>,
    channels: Arc<Mutex<BTreeMap<String, (Instant, AssetBundle)>>>,
}

impl ChatAssetsCache {
    /// Builds a cache over the given provider.
    pub fn new(provider: Arc<dyn ChatAssetsProvider>) -> Self {
        Self {
            provider,
            global: Arc::new(Mutex::new(None)),
            channels: Arc::new(Mutex::new(BTreeMap::new())),
        }
    }

    /// A cache with no provider: every bundle is empty. For tests and for
    /// routers that never serve the assets route.
    pub fn empty() -> Self {
        struct NoAssets;
        impl ChatAssetsProvider for NoAssets {
            fn global(&self) -> AssetsFetch {
                Box::pin(async { AssetBundle::default() })
            }
            fn channel(&self, _login: String) -> AssetsFetch {
                Box::pin(async { AssetBundle::default() })
            }
        }
        Self::new(Arc::new(NoAssets))
    }

    /// The merged assets for one (already validated, lowercase) channel.
    pub async fn twitch_assets(&self, login: &str) -> AssetBundle {
        // Independent caches: on a cold start both fetch at once instead
        // of one upstream round trip after the other.
        let (globals, channel) = tokio::join!(self.global_assets(), self.channel_assets(login));
        // The channel part is inserted first and a global never replaces
        // one of its codes, so channel-specific codes win and always fit
        // under the cap.
        let mut merged = channel;
        for (code, asset) in globals.emotes {
            if merged.emotes.len() >= ASSETS_MAX_EMOTES {
                break;
            }
            merged.emotes.entry(code).or_insert(asset);
        }
        for (key, url) in globals.badges {
            merged.badges.entry(key).or_insert(url);
        }
        merged
    }

    async fn global_assets(&self) -> AssetBundle {
        {
            let held = self.global.lock().await;
            if let Some((fetched, bundle)) = held.as_ref()
                && fetched.elapsed() < ASSETS_GLOBAL_TTL
            {
                return bundle.clone();
            }
        }
        let bundle = self.provider.global().await;
        *self.global.lock().await = Some((Instant::now(), bundle.clone()));
        bundle
    }

    async fn channel_assets(&self, login: &str) -> AssetBundle {
        {
            let held = self.channels.lock().await;
            if let Some((fetched, bundle)) = held.get(login)
                && fetched.elapsed() < ASSETS_CHANNEL_TTL
            {
                return bundle.clone();
            }
        }
        let bundle = self.provider.channel(login.to_string()).await;
        {
            let mut held = self.channels.lock().await;
            held.insert(login.to_string(), (Instant::now(), bundle.clone()));
            while held.len() > ASSETS_MAX_CHANNELS {
                let oldest = held
                    .iter()
                    .min_by_key(|(_, (fetched, _))| *fetched)
                    .map(|(login, _)| login.clone())
                    .expect("the map is over the cap, so it is not empty");
                held.remove(&oldest);
            }
        }
        bundle
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sources::EmoteAsset;

    fn emote(code: &str) -> (String, EmoteAsset) {
        (
            code.to_string(),
            EmoteAsset {
                url: format!("https://cdn.7tv.app/emote/{code}/2x.webp"),
                provider: sources::EmoteProvider::SevenTv,
                zero_width: false,
            },
        )
    }

    struct FakeProvider {
        global_calls: std::sync::atomic::AtomicUsize,
        channel_calls: std::sync::atomic::AtomicUsize,
    }

    impl ChatAssetsProvider for FakeProvider {
        fn global(&self) -> AssetsFetch {
            self.global_calls
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let mut bundle = AssetBundle::default();
            bundle.emotes.insert("gG".to_string(), emote("gG").1);
            Box::pin(async move { bundle })
        }

        fn channel(&self, login: String) -> AssetsFetch {
            self.channel_calls
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let mut bundle = AssetBundle::default();
            bundle
                .emotes
                .insert(format!("{login}Hyper"), emote("chan").1);
            Box::pin(async move { bundle })
        }
    }

    fn cache() -> (ChatAssetsCache, Arc<FakeProvider>) {
        let provider = Arc::new(FakeProvider {
            global_calls: std::sync::atomic::AtomicUsize::new(0),
            channel_calls: std::sync::atomic::AtomicUsize::new(0),
        });
        (
            ChatAssetsCache::new(Arc::clone(&provider) as Arc<dyn ChatAssetsProvider>),
            provider,
        )
    }

    fn calls(provider: &FakeProvider) -> (usize, usize) {
        (
            provider
                .global_calls
                .load(std::sync::atomic::Ordering::SeqCst),
            provider
                .channel_calls
                .load(std::sync::atomic::Ordering::SeqCst),
        )
    }

    #[tokio::test]
    async fn merges_channel_over_global_and_caches() {
        let (cache, provider) = cache();
        let first = cache.twitch_assets("pajlada").await;
        assert!(first.emotes.contains_key("pajladaHyper"));
        assert!(first.emotes.contains_key("gG"));
        assert_eq!(calls(&provider), (1, 1));
        let second = cache.twitch_assets("pajlada").await;
        assert_eq!(second, first);
        assert_eq!(calls(&provider), (1, 1), "the cached bundle is reused");
        cache.twitch_assets("forsen").await;
        assert_eq!(calls(&provider), (1, 2), "only the new channel is fetched");
    }

    /// Global and channel sets that both carry the code `gG`.
    struct ClashProvider;

    impl ChatAssetsProvider for ClashProvider {
        fn global(&self) -> AssetsFetch {
            let mut bundle = AssetBundle::default();
            bundle.emotes.insert("gG".to_string(), emote("global").1);
            Box::pin(async move { bundle })
        }

        fn channel(&self, _login: String) -> AssetsFetch {
            let mut bundle = AssetBundle::default();
            bundle.emotes.insert("gG".to_string(), emote("channel").1);
            Box::pin(async move { bundle })
        }
    }

    #[tokio::test]
    async fn a_channel_emote_wins_over_a_global_one_of_the_same_code() {
        let cache = ChatAssetsCache::new(Arc::new(ClashProvider));
        let assets = cache.twitch_assets("pajlada").await;
        let expected = emote("channel").1.url;
        assert_eq!(
            assets.emotes.get("gG").map(|asset| asset.url.as_str()),
            Some(expected.as_str()),
            "the channel's own emote is kept: {:?}",
            assets.emotes
        );
    }

    #[tokio::test]
    async fn channel_cap_evicts_the_oldest() {
        let (cache, _provider) = cache();
        for n in 0..(ASSETS_MAX_CHANNELS + 2) {
            cache.twitch_assets(&format!("chan{n}")).await;
        }
        let held = cache.channels.lock().await;
        assert_eq!(held.len(), ASSETS_MAX_CHANNELS);
        assert!(!held.contains_key("chan0"), "the oldest was evicted");
        assert!(
            held.contains_key("forsen")
                || held.contains_key(&format!("chan{}", ASSETS_MAX_CHANNELS + 1))
        );
    }
}
