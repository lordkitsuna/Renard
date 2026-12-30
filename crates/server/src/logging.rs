//! A tiny stderr logger (journald reads stderr): three levels and one
//! redacted access line per request. No `tracing` subscriber is in the
//! dependency tree, so this module does the job itself with no new crates.
//!
//! Nothing here ever logs a header, a cookie, a token, an API key, a query
//! string, a request body or a database URL: the access line carries only the
//! method, the path (query string stripped), the status and the latency.

use std::sync::atomic::{AtomicU8, Ordering};

use time::format_description::well_known::Rfc3339;

/// The default log level name, used when the config omits `log_level`.
pub const DEFAULT_LEVEL: &str = "info";

/// A log level, ordered from least to most verbose.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
#[repr(u8)]
pub enum Level {
    /// Errors only.
    Error = 0,
    /// Errors and warnings.
    Warn = 1,
    /// Errors, warnings and the access log. The default.
    #[default]
    Info = 2,
}

/// The most verbose level currently emitted.
static MAX_LEVEL: AtomicU8 = AtomicU8::new(Level::Info as u8);

impl Level {
    /// Parses a level name (`error`, `warn` or `info`, any case). The error
    /// text is written for the config file.
    pub fn parse(value: &str) -> Result<Self, String> {
        match value.trim().to_ascii_lowercase().as_str() {
            "error" => Ok(Level::Error),
            "warn" => Ok(Level::Warn),
            "info" => Ok(Level::Info),
            other => Err(format!(
                "log_level must be one of error, warn or info, got {other:?}"
            )),
        }
    }

    /// The name printed in front of each line.
    fn as_str(self) -> &'static str {
        match self {
            Level::Error => "ERROR",
            Level::Warn => "WARN",
            Level::Info => "INFO",
        }
    }
}

/// Sets the maximum level emitted; `main` calls it once after loading the
/// config.
pub fn init(level: Level) {
    MAX_LEVEL.store(level as u8, Ordering::Relaxed);
}

/// The level to emit: `RUST_LOG` when it names a level, otherwise the
/// configured `log_level`. An unparseable `RUST_LOG` is ignored rather than
/// stopping the service.
pub fn resolve_level(config_value: &str, rust_log: Option<&str>) -> Level {
    let configured = Level::parse(config_value).unwrap_or_default();
    match rust_log {
        Some(value) if !value.trim().is_empty() => Level::parse(value).unwrap_or(configured),
        _ => configured,
    }
}

/// Whether a line at `level` is emitted.
pub fn enabled(level: Level) -> bool {
    level as u8 <= MAX_LEVEL.load(Ordering::Relaxed)
}

/// The path part of a request target: everything before `?` or `#`, so a
/// query string (which carries tokens and API keys) can never reach a log.
pub fn request_path(uri: &str) -> &str {
    let path = uri.split(['?', '#']).next().unwrap_or_default();
    // These paths carry a bearer or a signature after their prefix: the
    // SABR sid (yt-sabr-3b), YouTube's `ip/.../sig/...` path form of media
    // and manifests, Twitch segment tokens. Only the prefix is written.
    for (prefix, redacted) in REDACTED_PREFIXES {
        if path.starts_with(prefix) {
            return redacted;
        }
    }
    path
}

/// The path prefixes whose rest never reaches the access log, each with
/// the text written instead.
const REDACTED_PREFIXES: [(&str, &str); 5] = [
    ("/proxy/sabr/", "/proxy/sabr/*"),
    ("/proxy/videoplayback/", "/proxy/videoplayback/*"),
    ("/proxy/api/manifest/", "/proxy/api/manifest/*"),
    ("/proxy/twitch/", "/proxy/twitch/*"),
    ("/proxy/twitchvod/", "/proxy/twitchvod/*"),
];

/// One access line: method, redacted path, status, latency in milliseconds.
pub fn request_line(method: &str, uri: &str, status: u16, latency_ms: u128) -> String {
    format!("{method} {} {status} {latency_ms}ms", request_path(uri))
}

/// Writes one line to stderr with a timestamp and the level name, if the
/// level is enabled.
pub fn log(level: Level, message: &str) {
    if !enabled(level) {
        return;
    }
    let timestamp = time::OffsetDateTime::now_utc()
        .format(&Rfc3339)
        .unwrap_or_default();
    eprintln!("{timestamp} {} {message}", level.as_str());
}

/// Logs the access line of one request at [`access_level`]; the line is
/// only built when that level is emitted.
pub fn access(method: &str, uri: &str, status: u16, latency_ms: u128) {
    let level = access_level(uri, status);
    if enabled(level) {
        log(level, &request_line(method, uri, status, latency_ms));
    }
}

/// The level of an access line: info normally, warning on a server-side
/// failure, so extractor and proxy failures stand out in the journal. A
/// SABR segment's 502 stays info: it means the stream ended, which one
/// warning per stream already says (sabr-end-log), and a client retrying
/// it wrote 8678 warnings in one minute (live 12-29).
pub fn access_level(uri: &str, status: u16) -> Level {
    if status == 502 && request_path(uri) == "/proxy/sabr/*" {
        Level::Info
    } else if status >= 500 {
        Level::Warn
    } else {
        Level::Info
    }
}

/// An error line: something the service could not do.
pub fn error(message: &str) {
    log(Level::Error, message);
}

/// A warning line: a failure that degraded one operation.
pub fn warn(message: &str) {
    log(Level::Warn, message);
}

/// An info line: startup, shutdown and the access log.
pub fn info(message: &str) {
    log(Level::Info, message);
}

#[cfg(test)]
#[path = "logging_tests.rs"]
mod tests;
