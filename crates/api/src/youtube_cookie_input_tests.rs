//! Fake cookie values only.

use super::*;

const NOW: i64 = 1_800_000_000;
const LATER: i64 = NOW + 86_400;
const EARLIER: i64 = NOW - 86_400;

fn row(domain: &str, expiry: i64, name: &str, value: &str) -> String {
    format!("{domain}\tTRUE\t/\tTRUE\t{expiry}\t{name}\t{value}")
}

#[test]
fn a_raw_header_is_normalized() {
    let out =
        normalize_cookie_input("Cookie: SID=s1;  SAPISID=a1; PREF=x=y", NOW).expect("valid header");
    assert_eq!(out, "PREF=x=y; SAPISID=a1; SID=s1");
}

#[test]
fn a_netscape_export_keeps_only_live_youtube_rows() {
    let input = [
        "# Netscape HTTP Cookie File".to_owned(),
        row(".youtube.com", LATER, "SAPISID", "a1"),
        format!(
            "#HttpOnly_{}",
            row(".youtube.com", LATER, "__Secure-3PSID", "p3")
        ),
        row(".youtube.com", 0, "YSC", "session-only"),
        row(".youtube.com", EARLIER, "OLD", "gone"),
        row(".google.com", LATER, "NID", "other-site"),
        String::new(),
    ]
    .join("\n");
    let out = normalize_cookie_input(&input, NOW).expect("valid export");
    assert_eq!(out, "SAPISID=a1; YSC=session-only; __Secure-3PSID=p3");
}

#[test]
fn missing_sign_in_cookies_are_named_without_values() {
    let error = normalize_cookie_input("PREF=secret-pref-value", NOW).expect_err("no sign-in");
    let message = error.to_string();
    assert!(message.contains("SAPISID"), "{message}");
    assert!(
        message.contains("SID or __Secure-1PSID or __Secure-3PSID"),
        "{message}"
    );
    assert!(
        !message.contains("secret-pref-value"),
        "no values in errors: {message}"
    );
}

#[test]
fn expired_sign_in_cookies_are_reported_as_expired() {
    let input = [
        row(".youtube.com", EARLIER, "SAPISID", "a1"),
        row(".youtube.com", EARLIER, "SID", "s1"),
    ]
    .join("\n");
    assert_eq!(
        normalize_cookie_input(&input, NOW),
        Err(CookieInputError::Expired)
    );
}

#[test]
fn bad_input_is_refused() {
    assert_eq!(
        normalize_cookie_input("   ", NOW),
        Err(CookieInputError::Empty)
    );
    assert_eq!(
        normalize_cookie_input(&"x".repeat(MAX_COOKIE_INPUT_BYTES + 1), NOW),
        Err(CookieInputError::TooLarge)
    );
    assert_eq!(
        normalize_cookie_input("SAPISID=a; SID=s; not a cookie", NOW),
        Err(CookieInputError::Malformed(1))
    );
    assert_eq!(
        normalize_cookie_input(".youtube.com\tTRUE\t/\tTRUE\tsoon\tSID\ts", NOW),
        Err(CookieInputError::Malformed(1))
    );
    assert_eq!(
        normalize_cookie_input(".youtube.com\tTRUE\t/\tSID\ts", NOW),
        Err(CookieInputError::Malformed(1))
    );
}

/// A name or value that would break the stored `Cookie` header (a control
/// character, or a `;` that starts another pair) is refused, in both forms
/// (security review 12-30).
#[test]
fn values_that_break_the_header_are_refused() {
    assert_eq!(
        normalize_cookie_input("SAPISID=a\u{1}b; SID=s", NOW),
        Err(CookieInputError::Malformed(1))
    );
    assert_eq!(
        normalize_cookie_input("SAPISID=a\rX-Injected: 1; SID=s", NOW),
        Err(CookieInputError::Malformed(1))
    );
    for (name, value) in [
        ("SAPISID", "a; INJECTED=1"),
        ("SAPISID", "a\u{7f}"),
        ("SAP=ISID", "a"),
    ] {
        let input = [
            row(".youtube.com", LATER, name, value),
            row(".youtube.com", LATER, "SID", "s1"),
        ]
        .join("\n");
        assert_eq!(
            normalize_cookie_input(&input, NOW),
            Err(CookieInputError::Malformed(1)),
            "{name:?}={value:?}"
        );
    }
    // Rows of other sites are skipped before any check.
    let input = [
        row(".google.com", LATER, "NID", "odd;value"),
        row(".youtube.com", LATER, "SAPISID", "a1"),
        row(".youtube.com", LATER, "SID", "s1"),
    ]
    .join("\n");
    assert_eq!(
        normalize_cookie_input(&input, NOW).as_deref(),
        Ok("SAPISID=a1; SID=s1")
    );
}
