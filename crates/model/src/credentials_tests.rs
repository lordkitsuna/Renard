use super::Credentials;

// Fake cookie values only.
const COOKIE: &str = "SAPISID=fake-sapisid; SID=fake-sid";

#[test]
fn blank_cookies_are_rejected() {
    assert!(Credentials::from_cookie_header("").is_none(), "empty");
    assert!(
        Credentials::from_cookie_header("  \t").is_none(),
        "whitespace"
    );
}

#[test]
fn the_cookie_is_kept_verbatim() {
    let credentials = Credentials::from_cookie_header(COOKIE).expect("a non-blank cookie");
    assert_eq!(credentials.expose_cookie(), COOKIE);
}

#[test]
fn debug_never_shows_the_cookie() {
    let credentials = Credentials::from_cookie_header(COOKIE).expect("a non-blank cookie");
    let debug = format!("{credentials:?}");
    assert!(
        !debug.contains("fake-sapisid") && !debug.contains("SID="),
        "Debug leaked the cookie: {debug}"
    );
    assert!(debug.contains(&COOKIE.len().to_string()), "{debug}");
}
