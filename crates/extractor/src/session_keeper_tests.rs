//! Offline tests of the session keeper's cookie handling. Cookie values
//! are fakes.

use serde_json::json;

use super::*;

#[test]
fn a_header_becomes_secure_youtube_cookies() {
    let params = cookie_params(" SID=a ; __Secure-3PSID=b==;;=x; __Host-GAPS=c ");
    assert_eq!(params.len(), 3, "the nameless pair is dropped: {params:?}");
    assert_eq!(params[0]["name"], "SID");
    assert_eq!(params[0]["value"], "a");
    assert_eq!(params[0]["domain"], ".youtube.com");
    assert_eq!(params[0]["secure"], true);
    assert_eq!(params[1]["value"], "b==", "values keep their '='");
    assert_eq!(params[2]["name"], "__Host-GAPS");
    assert!(
        params[2].get("domain").is_none(),
        "__Host- cookies may not name a domain"
    );
    assert_eq!(params[2]["url"], KEEP_URL);
}

#[test]
fn only_youtube_cookies_are_read_back() {
    let result = json!({ "cookies": [
        { "name": "SID", "value": "a", "domain": ".youtube.com" },
        { "name": "GAPS", "value": "b", "domain": "accounts.youtube.com" },
        { "name": "NID", "value": "c", "domain": ".google.com" },
        { "name": "X", "value": "d", "domain": "notyoutube.com" },
    ]});
    let jar = youtube_cookies(&result);
    let names: Vec<&str> = jar.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(names, ["SID", "GAPS"]);
    assert!(youtube_cookies(&json!({})).is_empty());
}

#[test]
fn a_jar_with_its_sign_in_cookies_is_a_session() {
    let jar = vec![
        ("SAPISID".to_owned(), "a".to_owned()),
        ("__Secure-3PSID".to_owned(), "b".to_owned()),
        ("PREF".to_owned(), "c".to_owned()),
    ];
    assert_eq!(
        session_from_jar(&jar),
        KeptSession::Cookie("SAPISID=a; __Secure-3PSID=b; PREF=c".to_owned())
    );
}

#[test]
fn a_jar_without_its_sign_in_cookies_is_signed_out() {
    let jar = vec![("PREF".to_owned(), "c".to_owned())];
    assert_eq!(session_from_jar(&jar), KeptSession::SignedOut);
    let emptied = vec![
        ("SAPISID".to_owned(), "a".to_owned()),
        ("__Secure-3PSID".to_owned(), String::new()),
    ];
    assert_eq!(session_from_jar(&emptied), KeptSession::SignedOut);
}

#[test]
fn a_kept_session_never_prints_its_cookie() {
    let session = KeptSession::Cookie("SAPISID=fake-secret".to_owned());
    let printed = format!("{session:?}");
    assert!(
        !printed.contains("fake-secret"),
        "Debug must not show the cookie: {printed}"
    );
    assert_eq!(printed, "Cookie { cookie_len: 19 }");
    assert_eq!(format!("{:?}", KeptSession::SignedOut), "SignedOut");
}
