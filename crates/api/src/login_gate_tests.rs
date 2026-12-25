use super::*;

#[test]
fn only_the_listed_routes_are_public() {
    for path in [
        "/healthcheck",
        "/config",
        "/login",
        "/register",
        "/ui/login",
        "/x/app/v1/sessions",
        "/ui/static/player.js",
        "/proxy/videoplayback",
        "/proxy/sabr/abc/137_1/init",
    ] {
        assert!(is_public(path), "{path} must be public");
    }
    for path in [
        "/",
        "/streams/dQw4w9WgXcQ",
        "/search",
        "/feed",
        "/x/dash/dQw4w9WgXcQ.mpd",
        "/ui/",
        "/ui/watch",
        "/ui/loginx",
        "/ui/static",
        "/proxyx/videoplayback",
        "/logout",
        "/x/app/v1/me",
        "/x/app/v1/sessions/some-id",
    ] {
        assert!(!is_public(path), "{path} must need a login");
    }
}

#[test]
fn the_feed_token_is_read_from_the_query() {
    assert_eq!(
        query_token(Some("authToken=abc%2Bdef&x=1")),
        Some("abc+def".to_owned())
    );
    assert_eq!(query_token(Some("authToken=")), None);
    assert_eq!(query_token(Some("other=1")), None);
    assert_eq!(query_token(None), None);
}

#[test]
fn a_refused_page_returns_to_itself_after_sign_in() {
    assert_eq!(
        sign_in_location("/ui/watch?v=jnKVe2eIlGo"),
        "/ui/login?next=%2Fui%2Fwatch%3Fv%3DjnKVe2eIlGo"
    );
}
