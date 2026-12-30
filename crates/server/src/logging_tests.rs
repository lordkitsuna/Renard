use super::*;

/// A value that must never appear in a log line.
const SECRET_QUERY_TOKEN: &str = "supersecretquerytoken";
/// A value that must never appear in a log line.
const SECRET_AUTH_HEADER: &str = "Bearer supersecretauthorizationvalue";

#[test]
fn request_path_strips_query_and_fragment() {
    assert_eq!(request_path("/streams/abc"), "/streams/abc");
    assert_eq!(
        request_path("/streams/abc?token=xyz&b=2"),
        "/streams/abc",
        "the query string is cut off"
    );
    assert_eq!(request_path("/search#frag"), "/search", "the fragment too");
    assert_eq!(
        request_path("?token=xyz"),
        "",
        "a target without a path yields the empty string"
    );
}

#[test]
fn access_line_never_carries_a_query_string_or_a_credential() {
    let uri = format!("/streams/dQw4w9WgXcQ?token={SECRET_QUERY_TOKEN}&qhash=deadbeef#player");
    let line = request_line("GET", &uri, 200, 7);
    assert_eq!(line, "GET /streams/dQw4w9WgXcQ 200 7ms", "the whole line");
    assert!(!line.contains('?'), "no query string: {line}");
    assert!(!line.contains('#'), "no fragment: {line}");
    assert!(!line.contains(SECRET_QUERY_TOKEN), "no query token: {line}");
    assert!(
        !line.contains(SECRET_AUTH_HEADER) && !line.contains("Bearer"),
        "no Authorization value: {line}"
    );
    // The only inputs the logger ever sees are these four values, so nothing
    // else can leak: a header, cookie or body is never passed in at all.
    let warned = request_line("POST", "/x/history", 500, 0);
    assert_eq!(warned, "POST /x/history 500 0ms", "a failing request line");
}

#[test]
fn level_names_parse_and_unknown_names_are_rejected() {
    for (name, expected) in [
        ("error", Level::Error),
        ("WARN", Level::Warn),
        (" Info ", Level::Info),
    ] {
        assert_eq!(Level::parse(name), Ok(expected), "{name} parses");
    }
    for name in ["debug", "trace", "off", ""] {
        let message = Level::parse(name).expect_err("unknown level rejected");
        assert!(message.contains("log_level"), "{name}: {message}");
    }
}

#[test]
fn rust_log_overrides_the_configured_level() {
    assert_eq!(
        resolve_level("error", Some("warn")),
        Level::Warn,
        "RUST_LOG wins over log_level"
    );
    assert_eq!(
        resolve_level("warn", None),
        Level::Warn,
        "without RUST_LOG the config decides"
    );
    assert_eq!(
        resolve_level("warn", Some("   ")),
        Level::Warn,
        "an empty RUST_LOG is not a setting"
    );
    assert_eq!(
        resolve_level("error", Some("not-a-level")),
        Level::Error,
        "an unparseable RUST_LOG falls back to the config"
    );
    assert_eq!(
        resolve_level(DEFAULT_LEVEL, None),
        Level::Info,
        "the default level is info"
    );
}

#[test]
fn init_selects_which_levels_are_emitted() {
    // The level is process-global, so every assertion about it lives here.
    init(Level::Warn);
    assert!(enabled(Level::Error), "errors are emitted at warn");
    assert!(enabled(Level::Warn), "warnings are emitted at warn");
    assert!(
        !enabled(Level::Info),
        "the access log is silent at warn level"
    );
    init(Level::Error);
    assert!(!enabled(Level::Warn), "warnings are silent at error level");
    init(Level::Info);
    assert!(enabled(Level::Info), "everything is emitted at info");
    log(Level::Info, "renard logger test line");
    assert!(
        enabled(Level::Info),
        "logging a line does not change the level"
    );
}

#[test]
fn a_sabr_segment_502_is_info_and_other_failures_warn() {
    assert_eq!(
        access_level("/proxy/sabr/SID/299_1/23?expire=1&qhash=x", 502),
        Level::Info,
        "a SABR segment's 502: the stream's own end line warns once"
    );
    assert_eq!(
        access_level("/proxy/sabr/SID/299_1/23?expire=1&qhash=x", 504),
        Level::Warn,
        "a SABR segment's timeout still warns"
    );
    assert_eq!(access_level("/x/dash/dQw4w9WgXcQ.mpd", 502), Level::Warn);
    assert_eq!(access_level("/streams/dQw4w9WgXcQ", 500), Level::Warn);
    assert_eq!(access_level("/proxy/sabr/SID/299_1/23", 200), Level::Info);
}

#[test]
fn signed_media_paths_log_only_their_prefix() {
    for (path, logged) in [
        ("/proxy/sabr/abc/137_1/3", "/proxy/sabr/*"),
        (
            "/proxy/videoplayback/id/x/itag/137/ip/1.2.3.4/sig/AB/file/seg.ts",
            "/proxy/videoplayback/*",
        ),
        (
            "/proxy/api/manifest/hls_playlist/ip/1.2.3.4/sig/AB/file/index.m3u8",
            "/proxy/api/manifest/*",
        ),
        ("/proxy/twitch/v1/segment/TOKEN.ts", "/proxy/twitch/*"),
        ("/proxy/twitchvod/abc/chunked/1.ts", "/proxy/twitchvod/*"),
    ] {
        assert_eq!(request_path(path), logged, "{logged} keeps only the prefix");
    }
    assert_eq!(
        request_path("/proxy/videoplayback?expire=1&sig=AB"),
        "/proxy/videoplayback",
        "the query form keeps its path (the query is dropped anyway)"
    );
    assert_eq!(
        request_path("/proxy/vi/dQw4w9WgXcQ/hqdefault.jpg"),
        "/proxy/vi/dQw4w9WgXcQ/hqdefault.jpg",
        "image paths carry no secret and stay readable"
    );
}
