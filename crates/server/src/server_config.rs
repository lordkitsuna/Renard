//! The server config file (TOML).

use std::fs;
use std::path::{Path, PathBuf};

use crate::accounts_config::AccountsConfig;
use crate::cache_section::CacheSection;
use crate::db_config::DbConfig;
use crate::feed_section::FeedSection;
use crate::limits_section::LimitsSection;
use crate::listen_addr::ListenAddr;
use crate::public_url::PublicUrl;
use crate::rate_limit_section::RateLimitSection;
use crate::relay_section::RelaySection;

/// The server config.
/// The shortest secret worth its name: `[twitch] token_key` must be this
/// long, and a shorter `[proxy] hash_secret` is warned about.
const MIN_SECRET_CHARS: usize = 32;

#[derive(Debug, Clone, PartialEq, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ServerConfig {
    /// The address to listen on.
    pub listen: ListenAddr,
    /// The URL clients use to reach this server.
    #[serde(default, deserialize_with = "public_url_from_str")]
    pub public_url: PublicUrl,
    /// Permissions of the Unix socket file, octal.
    pub socket_mode: u32,
    /// The directory the server stores its data in (relative to the
    /// working directory).
    #[serde(default = "default_data_dir")]
    pub data_dir: String,
    /// Proxy settings.
    pub proxy: ProxySection,
    /// Cache settings for the extractor.
    #[serde(default)]
    pub cache: CacheSection,
    /// Outbound rate limit settings.
    #[serde(default)]
    pub rate_limit: RateLimitSection,
    /// SponsorBlock/DeArrow relay settings.
    #[serde(default)]
    pub relay: RelaySection,
    /// Inbound rate limit settings.
    #[serde(default)]
    pub limits: LimitsSection,
    /// The account settings.
    #[serde(default)]
    pub accounts: AccountsConfig,
    /// The optional account database.
    #[serde(default)]
    pub db: DbConfig,
    /// Twitch chat sending (token encryption key); off unless configured.
    #[serde(default)]
    pub twitch: TwitchSection,
    /// YouTube client settings (the optional `rustypipe-botguard` sidecar).
    #[serde(default)]
    pub youtube: YoutubeSection,
    /// Feed settings (the optional background playability check).
    #[serde(default)]
    pub feed: FeedSection,
    /// The log level: `error`, `warn` or `info` (the default). The
    /// `RUST_LOG` environment variable overrides it when it names a level.
    #[serde(default = "default_log_level")]
    pub log_level: String,
}

/// Twitch chat-send settings. Sending stays disabled while neither
/// `token_key` nor `[proxy] hash_secret` is set.
#[derive(Debug, Clone, Default, PartialEq, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct TwitchSection {
    /// The secret the keys that encrypt Twitch tokens at rest are derived
    /// from. At least 32 characters. Falls back to `[proxy] hash_secret`
    /// when unset; with neither, linking and sending are disabled.
    pub token_key: Option<String>,
}

/// Proxy settings.
#[derive(Debug, Clone, Default, PartialEq, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ProxySection {
    /// When set, proxy requests must carry a matching `qhash`.
    pub hash_secret: Option<String>,
    /// SABR stream serving (yt-sabr-3b): the SABR-backed DASH manifest
    /// and the `/proxy/sabr/...` segment routes.
    pub sabr: SabrSection,
    /// Megabytes of memory for the popular-image cache (owner 12-14);
    /// absent means [`DEFAULT_IMAGE_CACHE_MB`], 0 turns it off.
    pub image_cache_mb: Option<usize>,
}

/// The popular-image cache size when `[proxy] image_cache_mb` is absent.
pub const DEFAULT_IMAGE_CACHE_MB: usize = 64;

/// YouTube client settings.
#[derive(Debug, Clone, Default, PartialEq, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct YoutubeSection {
    /// The optional `rustypipe-botguard` sidecar (yt-sabr-4a). SABR and
    /// the web-family player clients only use PO tokens while this names
    /// a binary: without a `[youtube.botguard] bin`, the extractor runs
    /// with botguard explicitly disabled (no auto-detection).
    pub botguard: YoutubeBotguardSection,
    /// The optional visitor attestor (web-2): a headless Chromium that
    /// makes YouTube trust the web-client SABR requests. Needs botguard.
    pub attestor: YoutubeAttestorSection,
    /// The optional session keeper (sabr-web-1): a long-lived Chromium
    /// that holds every saved YouTube session and keeps its cookies
    /// renewed.
    pub keeper: YoutubeKeeperSection,
}

/// The `[youtube.keeper]` section: the Chromium the session keeper runs
/// for as long as Renard runs.
#[derive(Debug, Clone, Default, PartialEq, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct YoutubeKeeperSection {
    /// Path to a Chromium (or Chrome) binary. `None` (the default) keeps
    /// the keeper off: saved cookies are then used as pasted, and go
    /// stale within minutes once the browser they came from renews them.
    pub chromium: Option<String>,
    /// Path to an Xvfb binary: Chromium then runs headful on a display of
    /// its own (as the attestor does). Unset: headless.
    pub xvfb: Option<String>,
}

/// The `[youtube.attestor]` section: the Chromium binary the attestor
/// runs every 15 minutes while guests use SABR (an external runtime
/// component, like botguard).
#[derive(Debug, Clone, Default, PartialEq, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct YoutubeAttestorSection {
    /// Path to a Chromium (or Chrome) binary. `None` (the default) keeps
    /// the attestor off.
    pub chromium: Option<String>,
    /// Path to an Xvfb binary: Chromium then runs headful on a display of
    /// its own, which YouTube trusts (headless mostly is not). Unset:
    /// headless.
    pub xvfb: Option<String>,
}

/// The `[youtube.botguard]` section: the external `rustypipe-botguard`
/// binary (an external runtime component, never a cargo dependency) that
/// mints PO tokens server-side.
#[derive(Debug, Clone, Default, PartialEq, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct YoutubeBotguardSection {
    /// Path to the `rustypipe-botguard` binary. `None` (the default)
    /// keeps botguard off even if a binary sits next to the server.
    pub bin: Option<String>,
    /// The botguard snapshot file. Default: `bg_snapshot.bin` inside the
    /// extractor's data directory (`<data_dir>/rustypipe`), never `$HOME`.
    pub snapshot_file: Option<String>,
}

/// The `[proxy.sabr]` section: the live SABR stream-table limits and
/// whether SABR is preferred for every video. Every field is optional.
#[derive(Debug, Clone, PartialEq, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SabrSection {
    /// Prefer SABR-backed DASH for every video, not only SABR-only ones.
    pub prefer: bool,
    /// Maximum number of live SABR streams the server keeps at once.
    pub max_streams_total: usize,
    /// Maximum number of live SABR streams per owner (a user, or an
    /// anonymous address bucket: the IPv4 /24 or IPv6 /64 network).
    pub max_streams_per_user: usize,
    /// Seconds without a segment request after which a stream is closed.
    pub idle_timeout_secs: u64,
    /// Which web-family Innertube client fetches the SABR player response
    /// while `[youtube.botguard]` is enabled: `"mweb"` (the default, like
    /// PipePipe) or `"desktop"`. Ignored while botguard is off, where the
    /// SABR player response keeps coming from the IOS client.
    pub player_client: String,
}

impl Default for SabrSection {
    fn default() -> Self {
        Self {
            prefer: false,
            max_streams_total: sabr::DEFAULT_MAX_STREAMS_TOTAL,
            max_streams_per_user: sabr::DEFAULT_MAX_STREAMS_PER_USER,
            idle_timeout_secs: sabr::DEFAULT_IDLE_TIMEOUT.as_secs(),
            player_client: default_sabr_player_client(),
        }
    }
}

fn default_sabr_player_client() -> String {
    "mweb".to_string()
}

impl SabrSection {
    /// The stream-table limits this section describes.
    #[must_use]
    pub fn table_limits(&self) -> sabr::TableLimits {
        sabr::TableLimits {
            max_streams_total: self.max_streams_total,
            max_streams_per_user: self.max_streams_per_user,
            max_guest_streams: sabr::DEFAULT_MAX_GUEST_STREAMS,
            idle_timeout: std::time::Duration::from_secs(self.idle_timeout_secs),
        }
    }
}

impl ServerConfig {
    /// The enabled botguard sidecar (`[youtube.botguard] bin` set), with
    /// the snapshot file defaulting to `bg_snapshot.bin` inside the
    /// extractor data dir (`<data_dir>/rustypipe`) — never `$HOME`.
    #[must_use]
    pub fn botguard_config(&self) -> Option<extractor::BotguardConfig> {
        let bin = PathBuf::from(self.youtube.botguard.bin.as_ref()?);
        let snapshot_file = self.youtube.botguard.snapshot_file.as_ref().map_or_else(
            || {
                PathBuf::from(&self.data_dir)
                    .join("rustypipe")
                    .join("bg_snapshot.bin")
            },
            PathBuf::from,
        );
        Some(extractor::BotguardConfig { bin, snapshot_file })
    }

    /// The enabled session keeper (`[youtube.keeper] chromium` set): its
    /// throwaway browser profile lives in `<data_dir>/session-keeper`.
    #[must_use]
    pub fn session_keeper(&self) -> Option<extractor::SessionKeeper> {
        let chromium = PathBuf::from(self.youtube.keeper.chromium.as_ref()?);
        Some(extractor::SessionKeeper::new(
            chromium,
            self.youtube.keeper.xvfb.as_ref().map(PathBuf::from),
            PathBuf::from(&self.data_dir).join("session-keeper"),
        ))
    }

    /// The enabled attestor (`[youtube.attestor] chromium` set): its
    /// throwaway browser profiles live in `<data_dir>/attestor`.
    #[must_use]
    pub fn attestor(&self) -> Option<extractor::Attestor> {
        let chromium = PathBuf::from(self.youtube.attestor.chromium.as_ref()?);
        Some(extractor::Attestor::new(
            chromium,
            self.youtube.attestor.xvfb.as_ref().map(PathBuf::from),
            PathBuf::from(&self.data_dir).join("attestor"),
        ))
    }

    /// The configured SABR player client. `validate` has already rejected
    /// anything unparsable by the time the server runs, so an invalid
    /// value here (only reachable in a non-validated config) falls back
    /// to the documented default.
    #[must_use]
    pub fn sabr_player_client(&self) -> extractor::SabrPlayerClient {
        extractor::SabrPlayerClient::from_config(&self.proxy.sabr.player_client)
            .unwrap_or(extractor::SabrPlayerClient::Mweb)
    }
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            listen: ListenAddr::default(),
            public_url: PublicUrl::default(),
            socket_mode: default_socket_mode(),
            data_dir: default_data_dir(),
            proxy: ProxySection::default(),
            cache: CacheSection::default(),
            rate_limit: RateLimitSection::default(),
            relay: RelaySection::default(),
            limits: LimitsSection::default(),
            accounts: AccountsConfig::default(),
            db: DbConfig::default(),
            twitch: TwitchSection::default(),
            youtube: YoutubeSection::default(),
            feed: FeedSection::default(),
            log_level: default_log_level(),
        }
    }
}

fn default_socket_mode() -> u32 {
    0o660
}

fn default_log_level() -> String {
    crate::logging::DEFAULT_LEVEL.to_string()
}

fn default_data_dir() -> String {
    "data".to_string()
}

/// Deserializes `public_url` from a string, parsing it with `PublicUrl`.
fn public_url_from_str<'de, D>(deserializer: D) -> Result<PublicUrl, D::Error>
where
    D: serde::Deserializer<'de>,
{
    use serde::Deserialize;
    let value = String::deserialize(deserializer)?;
    value.parse().map_err(serde::de::Error::custom)
}

/// Error loading the config file.
#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("failed to read config file {path:?}: {source}")]
    Read {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    /// The file is not valid TOML or does not fit the config. `detail`
    /// never quotes the file (a line of it may hold a secret).
    #[error("failed to parse config file {path:?}: {detail}")]
    Parse { path: PathBuf, detail: String },
    /// A parsed value is out of range.
    #[error("invalid config: {message}")]
    Validation { message: String },
}

impl ServerConfig {
    /// Validates the value ranges of the parsed config; `load` calls it.
    pub fn validate(&self) -> Result<(), ConfigError> {
        if !(1..=100).contains(&self.db.max_connections) {
            return Err(ConfigError::Validation {
                message: format!(
                    "[db] max_connections must be between 1 and 100, got {}",
                    self.db.max_connections
                ),
            });
        }
        if !(1..=3650).contains(&self.accounts.session_ttl_days) {
            return Err(ConfigError::Validation {
                message: format!(
                    "[accounts] session_ttl_days must be between 1 and 3650, got {}",
                    self.accounts.session_ttl_days
                ),
            });
        }
        if self.accounts.login_required && self.db.database_url.is_none() {
            return Err(ConfigError::Validation {
                message: "[accounts] login_required needs the account database \
                          ([db] database_url): nobody could sign in without it"
                    .to_string(),
            });
        }
        if let Err(message) =
            extractor::SabrPlayerClient::from_config(&self.proxy.sabr.player_client)
        {
            return Err(ConfigError::Validation { message });
        }
        for (name, value) in [
            (
                "requests_per_second",
                self.rate_limit.requests_per_second as u64,
            ),
            ("burst", self.rate_limit.burst as u64),
            ("max_concurrent", self.rate_limit.max_concurrent as u64),
            ("backoff_initial_secs", self.rate_limit.backoff_initial_secs),
        ] {
            if value == 0 {
                return Err(ConfigError::Validation {
                    message: format!("[rate_limit] {name} must be at least 1"),
                });
            }
        }
        // fix-limits-zero: a zero here passed and then panicked at start
        // (the inbound limiter's quota needs positive numbers).
        if self.limits.enabled {
            for (name, value) in [
                ("general_per_second", self.limits.general_per_second),
                ("general_burst", self.limits.general_burst),
                ("search_per_second", self.limits.search_per_second),
                ("search_burst", self.limits.search_burst),
            ] {
                if value == 0 {
                    return Err(ConfigError::Validation {
                        message: format!(
                            "[limits] {name} must be at least 1 (set enabled = false to turn the limits off)"
                        ),
                    });
                }
            }
        }
        if self.feed.check_new_items && self.feed.check_rate_per_hour == 0 {
            return Err(ConfigError::Validation {
                message: "[feed] check_rate_per_hour must be at least 1 \
                          (set check_new_items = false to turn the check off)"
                    .to_string(),
            });
        }
        if self.rate_limit.backoff_max_secs < self.rate_limit.backoff_initial_secs {
            return Err(ConfigError::Validation {
                message: format!(
                    "[rate_limit] backoff_max_secs must be at least backoff_initial_secs, got {} < {}",
                    self.rate_limit.backoff_max_secs, self.rate_limit.backoff_initial_secs
                ),
            });
        }
        if self
            .twitch
            .token_key
            .as_deref()
            .is_some_and(|key| key.chars().count() < MIN_SECRET_CHARS)
        {
            return Err(ConfigError::Validation {
                message: format!(
                    "[twitch] token_key must be at least {MIN_SECRET_CHARS} characters"
                ),
            });
        }
        crate::logging::Level::parse(&self.log_level)
            .map_err(|message| ConfigError::Validation { message })?;
        Ok(())
    }

    /// Refuses a config without a usable `[proxy] hash_secret`: without it
    /// the media and image proxy would serve anyone (owner decision 12-19).
    pub fn require_hash_secret(&self) -> Result<(), ConfigError> {
        let usable = self
            .proxy
            .hash_secret
            .as_deref()
            .is_some_and(|secret| !secret.trim().is_empty());
        if usable {
            return Ok(());
        }
        Err(ConfigError::Validation {
            message: "[proxy] hash_secret is required and must not be empty \
                      (for example the output of `openssl rand -hex 32`)"
                .to_string(),
        })
    }

    /// Warnings about secrets that work but are weak, for the startup log
    /// and `check-config` (owner decisions 2 and 3, 12-30): never the
    /// secrets themselves, only what is wrong with them.
    pub fn secret_warnings(&self) -> Vec<String> {
        let mut warnings = Vec::new();
        let hash_secret_chars = self
            .proxy
            .hash_secret
            .as_deref()
            .map_or(0, |secret| secret.trim().chars().count());
        if hash_secret_chars > 0 && hash_secret_chars < MIN_SECRET_CHARS {
            warnings.push(format!(
                "[proxy] hash_secret is shorter than {MIN_SECRET_CHARS} characters: a signed \
                 link lets anyone guess it offline and open the proxy (for example \
                 `openssl rand -hex 32`)"
            ));
        }
        if self.twitch.token_key.is_none() {
            warnings.push(
                "[twitch] token_key is not set: stored Twitch tokens and YouTube cookies \
                 are encrypted with a key derived from [proxy] hash_secret, the same \
                 secret that signs every proxy link"
                    .to_string(),
            );
        }
        warnings
    }

    /// Loads the config from `path`, or returns the defaults when `path`
    /// is `None`; either way a `[proxy] hash_secret` is required.
    pub fn load(path: Option<&Path>) -> Result<Self, ConfigError> {
        let config = Self::load_unchecked(path)?;
        config.require_hash_secret()?;
        Ok(config)
    }

    fn load_unchecked(path: Option<&Path>) -> Result<Self, ConfigError> {
        match path {
            None => Ok(Self::default()),
            Some(path) => {
                let text = fs::read_to_string(path).map_err(|source| ConfigError::Read {
                    path: path.to_path_buf(),
                    source,
                })?;
                let config: ServerConfig =
                    toml::from_str(&text).map_err(|error| ConfigError::Parse {
                        path: path.to_path_buf(),
                        detail: parse_error_detail(&text, &error),
                    })?;
                config.validate()?;
                Ok(config)
            }
        }
    }
}

/// A TOML error as line number and message, without the source line the
/// error's own `Display` quotes: that line may hold a secret (the database
/// URL, the hash secret, a token key), and this text goes to the journal and
/// to `check-config`'s output.
fn parse_error_detail(text: &str, error: &toml::de::Error) -> String {
    let message = error.message().trim();
    match error.span() {
        Some(span) => {
            let end = span.start.min(text.len());
            let line = text.as_bytes()[..end]
                .iter()
                .filter(|byte| **byte == b'\n')
                .count()
                + 1;
            format!("line {line}: {message}")
        }
        None => message.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_file_parses_to_defaults() {
        let config: ServerConfig = toml::from_str("").expect("empty file parses");
        assert_eq!(config, ServerConfig::default(), "all defaults apply");
    }

    #[test]
    fn full_example_parses() {
        let config: ServerConfig = toml::from_str(
            r#"
listen = "unix:/run/renard/renard.sock"
socket_mode = 0o660
[proxy]
hash_secret = "secret"
"#,
        )
        .expect("parses");
        assert_eq!(
            config.listen,
            ListenAddr::Unix(PathBuf::from("/run/renard/renard.sock")),
            "unix listen address parses"
        );
        assert_eq!(config.socket_mode, 0o660, "socket mode parses");
        assert_eq!(
            config.proxy.hash_secret.as_deref(),
            Some("secret"),
            "hash secret parses"
        );
    }

    #[test]
    fn public_url_parses() {
        let config: ServerConfig =
            toml::from_str(r#"public_url = "https://piped.example.com/""#).expect("parses");
        assert_eq!(
            config.public_url.proxy_base(),
            "https://piped.example.com/proxy",
            "the public URL parses and strips its trailing slash"
        );
    }

    #[test]
    fn data_dir_defaults_and_parses() {
        assert_eq!(ServerConfig::default().data_dir, "data");
        let config: ServerConfig = toml::from_str(r#"data_dir = "var/renard""#).expect("parses");
        assert_eq!(config.data_dir, "var/renard");
    }

    #[test]
    fn unknown_key_is_an_error() {
        let result: Result<ServerConfig, _> =
            toml::from_str("listen = \"127.0.0.1:8080\"\nunknown = 1\n");
        assert!(result.is_err(), "deny_unknown_fields rejects unknown keys");
    }

    #[test]
    fn twitch_section_is_optional_and_checked() {
        let default = ServerConfig::default();
        assert_eq!(
            default.twitch.token_key, None,
            "no token key by default: sending is off"
        );
        assert!(default.validate().is_ok(), "the default validates");
        let short = toml::from_str::<ServerConfig>("[twitch]\ntoken_key = \"too-short\"\n")
            .expect("parses");
        assert!(
            short.validate().is_err(),
            "a token key under 32 characters is rejected"
        );
        let long = toml::from_str::<ServerConfig>(&format!(
            "[twitch]\ntoken_key = \"{}\"\n",
            "k".repeat(48)
        ))
        .expect("parses");
        assert!(
            long.twitch.token_key.is_some() && long.validate().is_ok(),
            "a long token key parses and validates"
        );
        let unknown = toml::from_str::<ServerConfig>("[twitch]\nclient_id = \"x\"\n");
        assert!(unknown.is_err(), "unknown [twitch] keys are rejected");
    }

    /// lib-2: the background playability check is off unless asked for.
    #[test]
    fn feed_section_defaults_off_and_parses() {
        let config: ServerConfig = toml::from_str("").expect("empty file parses");
        assert!(!config.feed.check_new_items);
        assert_eq!(config.feed.check_rate_per_hour, 120);
        let config: ServerConfig =
            toml::from_str("[feed]\ncheck_new_items = true\ncheck_rate_per_hour = 30")
                .expect("parses");
        assert!(config.feed.check_new_items);
        assert_eq!(config.feed.check_rate_per_hour, 30);
        assert!(toml::from_str::<ServerConfig>("[feed]\ncheck_everything = true").is_err());
    }

    #[test]
    fn unix_listen_in_config_parses() {
        let config: ServerConfig =
            toml::from_str(r#"listen = "unix:/tmp/x.sock""#).expect("parses");
        assert_eq!(
            config.listen,
            ListenAddr::Unix(PathBuf::from("/tmp/x.sock")),
            "unix listen address parses from the config"
        );
    }

    #[test]
    fn max_connections_out_of_range_is_rejected() {
        for value in [0, 101] {
            let text = format!("[db]\nmax_connections = {value}\n");
            let config: ServerConfig = toml::from_str(&text).expect("parses");
            assert!(
                config.validate().is_err(),
                "max_connections {value} is rejected"
            );
        }
    }

    /// fix-limits-zero: a zero inbound limit was accepted and then
    /// panicked at start; it is refused unless the limits are off. A zero
    /// check rate is refused while the check runs.
    #[test]
    fn zero_limits_and_check_rate_are_rejected() {
        for name in [
            "general_per_second",
            "general_burst",
            "search_per_second",
            "search_burst",
        ] {
            let config: ServerConfig =
                toml::from_str(&format!("[limits]\n{name} = 0\n")).expect("parses");
            assert!(config.validate().is_err(), "{name} = 0 is rejected");
            let off: ServerConfig =
                toml::from_str(&format!("[limits]\nenabled = false\n{name} = 0\n"))
                    .expect("parses");
            assert!(off.validate().is_ok(), "{name} = 0 with the limits off");
        }
        let on: ServerConfig =
            toml::from_str("[feed]\ncheck_new_items = true\ncheck_rate_per_hour = 0\n")
                .expect("parses");
        assert!(on.validate().is_err(), "a zero check rate is rejected");
        let off: ServerConfig =
            toml::from_str("[feed]\ncheck_rate_per_hour = 0\n").expect("parses");
        assert!(off.validate().is_ok(), "the check is off");
    }

    #[test]
    fn deploy_example_config_parses() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../deploy/config.example.toml");
        let config = ServerConfig::load(Some(&path)).expect("deploy/config.example.toml loads");
        let socket: ServerConfig = toml::from_str("listen = \"unix:/run/x.sock\"").expect("parses");
        assert!(
            matches!(config.listen, crate::listen_addr::ListenAddr::Unix(_)),
            "the example listens on a Unix socket, the recommended mode behind nginx"
        );
        assert_eq!(
            config.socket_mode, socket.socket_mode,
            "the example keeps the default socket permissions"
        );
        assert_eq!(
            config.public_url.proxy_base(),
            "http://127.0.0.1:8080/proxy",
            "example public_url parses"
        );
        assert_eq!(
            config.db.database_url.as_deref(),
            Some("postgres://renard:change-me@example.com:5432/renard"),
            "example [db] database_url is set"
        );
    }

    #[test]
    fn session_ttl_days_zero_is_rejected() {
        let config: ServerConfig =
            toml::from_str("[accounts]\nsession_ttl_days = 0\n").expect("parses");
        assert!(
            config.validate().is_err(),
            "a zero session lifetime is rejected"
        );
    }

    #[test]
    fn rate_limit_zero_values_are_rejected() {
        for text in [
            "[rate_limit]\nrequests_per_second = 0\n",
            "[rate_limit]\nburst = 0\n",
            "[rate_limit]\nmax_concurrent = 0\n",
            "[rate_limit]\nbackoff_initial_secs = 0\n",
            "[rate_limit]\nbackoff_max_secs = 0\n",
            "[rate_limit]\nbackoff_max_secs = 10\nbackoff_initial_secs = 20\n",
        ] {
            let config: ServerConfig = toml::from_str(text).expect("parses");
            assert!(
                config.validate().is_err(),
                "zero or inconsistent rate limit values are rejected: {text}"
            );
        }
    }

    #[test]
    fn weak_secrets_are_warned_about_without_quoting_them() {
        let short: ServerConfig =
            toml::from_str("[proxy]\nhash_secret = \"s3cretvalue\"\n").expect("parses");
        let warnings = short.secret_warnings();
        assert_eq!(
            warnings.len(),
            2,
            "a short secret and no token_key: {warnings:?}"
        );
        assert!(
            warnings
                .iter()
                .all(|warning| !warning.contains("s3cretvalue")),
            "a warning never quotes the secret"
        );
        let strong: ServerConfig = toml::from_str(&format!(
            "[proxy]\nhash_secret = \"{0}\"\n[twitch]\ntoken_key = \"{0}\"\n",
            "a".repeat(MIN_SECRET_CHARS)
        ))
        .expect("parses");
        assert!(
            strong.secret_warnings().is_empty(),
            "long secrets and a token_key: no warning"
        );
    }

    #[test]
    fn hash_secret_is_required() {
        for text in [
            "",
            "[proxy]\nhash_secret = \"\"\n",
            "[proxy]\nhash_secret = \"  \"\n",
        ] {
            let config: ServerConfig = toml::from_str(text).expect("parses");
            assert!(
                config.require_hash_secret().is_err(),
                "a missing or blank hash_secret is refused: {text:?}"
            );
        }
        let config: ServerConfig =
            toml::from_str("[proxy]\nhash_secret = \"s3cret\"\n").expect("parses");
        assert!(
            config.require_hash_secret().is_ok(),
            "a non-empty hash_secret is accepted"
        );
    }

    #[test]
    fn load_refuses_a_config_without_hash_secret() {
        let dir = std::env::temp_dir().join(format!("renard-config-{}", std::process::id()));
        fs::create_dir_all(&dir).expect("the temp dir is created");
        let path = dir.join("no-secret.toml");
        fs::write(&path, "data_dir = \"data\"\n").expect("the config is written");
        let result = ServerConfig::load(Some(&path));
        let _ = fs::remove_file(&path);
        assert!(
            matches!(result, Err(ConfigError::Validation { .. })),
            "load refuses a config without [proxy] hash_secret"
        );
        assert!(
            ServerConfig::load(None).is_err(),
            "the built-in defaults have no hash_secret, so load(None) is refused"
        );
    }

    #[test]
    fn parse_errors_never_quote_the_file() {
        let dir = std::env::temp_dir().join(format!("renard-config-{}", std::process::id()));
        fs::create_dir_all(&dir).expect("the temp dir is created");
        let path = dir.join("broken-secret.toml");
        // An unquoted value: toml's own message would print this line.
        fs::write(&path, "[proxy]\nhash_secret = not-a-real-secret-value\n")
            .expect("the config is written");
        let result = ServerConfig::load(Some(&path));
        let _ = fs::remove_file(&path);
        let Err(error) = result else {
            panic!("an unquoted value does not parse");
        };
        let text = error.to_string();
        assert!(
            matches!(error, ConfigError::Parse { .. }),
            "a parse error, got {text}"
        );
        assert!(
            !text.contains("not-a-real-secret-value"),
            "the offending line is not quoted: {text}"
        );
        assert!(text.contains("line 2"), "the line is named: {text}");
    }

    #[test]
    fn rate_limit_defaults_are_valid() {
        assert!(
            ServerConfig::default().validate().is_ok(),
            "the default rate limit values are accepted"
        );
        let config: ServerConfig =
            toml::from_str("[rate_limit]\nbackoff_max_secs = 30\n").expect("parses");
        assert!(
            config.validate().is_ok(),
            "an in-range rate limit override is accepted"
        );
    }

    #[test]
    fn db_and_accounts_sections_parse() {
        let text = "[db]\ndatabase_url = \"postgres://u:fakepass@host/db\"\nmax_connections = 7\n[accounts]\nregistration_enabled = true\nsession_ttl_days = 120\n";
        let config: ServerConfig = toml::from_str(text).expect("parses");
        assert!(config.validate().is_ok(), "in-range values are accepted");
        assert_eq!(
            config.db.database_url.as_deref(),
            Some("postgres://u:fakepass@host/db")
        );
        assert_eq!(config.db.max_connections, 7, "pool size parses");
        assert!(
            config.accounts.registration_enabled,
            "registration flag parses"
        );
        assert_eq!(config.accounts.session_ttl_days, 120, "session TTL parses");
    }

    #[test]
    fn log_level_defaults_to_info_and_accepts_the_three_names() {
        let config: ServerConfig = toml::from_str("").expect("empty file parses");
        assert_eq!(config.log_level, "info", "the default level is info");
        assert!(config.validate().is_ok(), "the default level validates");
        for level in ["error", "warn", "info"] {
            let text = format!("log_level = \"{level}\"\n");
            let config: ServerConfig = toml::from_str(&text).expect("level parses");
            assert_eq!(config.log_level, level, "{level} parses");
            assert!(config.validate().is_ok(), "{level} validates");
        }
    }

    #[test]
    fn an_unknown_log_level_fails_validation() {
        let config: ServerConfig = toml::from_str("log_level = \"chatty\"\n").expect("parses");
        let error = match config.validate() {
            Err(crate::server_config::ConfigError::Validation { message }) => message,
            other => panic!("expected a validation error, got {other:?}"),
        };
        assert!(
            error.contains("log_level"),
            "the error names the key: {error}"
        );
        assert!(
            error.contains("error, warn or info"),
            "the error lists the valid names: {error}"
        );
    }

    #[test]
    fn botguard_defaults_off_with_mweb_player_client() {
        let config = ServerConfig::default();
        assert_eq!(config.youtube.botguard.bin, None);
        assert_eq!(config.youtube.botguard.snapshot_file, None);
        assert_eq!(config.proxy.sabr.player_client, "mweb");
        let config: ServerConfig = toml::from_str("").expect("empty parses");
        assert_eq!(config.youtube.botguard.bin, None);
        assert_eq!(config.proxy.sabr.player_client, "mweb");
    }

    #[test]
    fn botguard_and_player_client_parse() {
        let config: ServerConfig = toml::from_str(
            r#"
            [youtube.botguard]
            bin = "/usr/local/bin/rustypipe-botguard"
            snapshot_file = "data/bg.bin"

            [proxy.sabr]
            player_client = "desktop"
            "#,
        )
        .expect("parses");
        assert_eq!(
            config.youtube.botguard.bin.as_deref(),
            Some("/usr/local/bin/rustypipe-botguard")
        );
        assert_eq!(
            config.youtube.botguard.snapshot_file.as_deref(),
            Some("data/bg.bin")
        );
        assert_eq!(config.proxy.sabr.player_client, "desktop");
    }

    #[test]
    fn attestor_defaults_off_and_parses() {
        let config = ServerConfig::default();
        assert_eq!(config.youtube.attestor, YoutubeAttestorSection::default());
        assert!(config.attestor().is_none());
        let config: ServerConfig = toml::from_str(
            r#"
            [youtube.attestor]
            chromium = "/usr/bin/chromium"
            xvfb = "/usr/bin/Xvfb"
            "#,
        )
        .expect("parses");
        assert_eq!(
            config.youtube.attestor.chromium.as_deref(),
            Some("/usr/bin/chromium")
        );
        assert_eq!(
            config.youtube.attestor.xvfb.as_deref(),
            Some("/usr/bin/Xvfb")
        );
        assert!(config.attestor().is_some());
        let unknown = toml::from_str::<ServerConfig>("[youtube.attestor]\nchrome = \"x\"\n");
        assert!(unknown.is_err(), "unknown attestor keys are rejected");
    }

    #[test]
    fn session_keeper_defaults_off_and_parses() {
        let config = ServerConfig::default();
        assert_eq!(config.youtube.keeper, YoutubeKeeperSection::default());
        assert!(config.session_keeper().is_none());
        let config: ServerConfig = toml::from_str(
            r#"
            [youtube.keeper]
            chromium = "/usr/bin/chromium"
            xvfb = "/usr/bin/Xvfb"
            "#,
        )
        .expect("parses");
        assert_eq!(
            config.youtube.keeper.chromium.as_deref(),
            Some("/usr/bin/chromium")
        );
        assert_eq!(config.youtube.keeper.xvfb.as_deref(), Some("/usr/bin/Xvfb"));
        assert!(config.session_keeper().is_some());
        let unknown = toml::from_str::<ServerConfig>(
            "[youtube.keeper]
chrome = \"x\"\n",
        );
        assert!(unknown.is_err(), "unknown keeper keys are rejected");
    }
}
