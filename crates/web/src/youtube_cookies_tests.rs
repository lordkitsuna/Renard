use time::OffsetDateTime;
use uuid::Uuid;

use super::*;

fn account(result: Option<YouTubeCookieTest>) -> YouTubeAccount {
    YouTubeAccount {
        user_id: Uuid::nil(),
        updated_at: OffsetDateTime::UNIX_EPOCH,
        last_test_at: result.map(|_| OffsetDateTime::UNIX_EPOCH),
        last_test_result: result,
    }
}

#[test]
fn without_cookies_only_the_paste_form_shows() {
    let page = section_body(None, false, "csrf-token", None).into_string();
    assert!(page.contains(RISK_WARNING), "the approved warning is shown");
    assert!(page.contains("No cookies stored."));
    assert!(page.contains(r#"action="/ui/settings/youtube-cookies""#));
    assert!(page.contains("Save cookies"));
    assert!(!page.contains("Test my cookies"), "nothing to test yet");
    assert!(page.contains(r#"value="csrf-token""#));
}

#[test]
fn stored_cookies_show_status_and_buttons() {
    let page = section_body(
        Some(&account(Some(YouTubeCookieTest::Expired))),
        false,
        "c",
        None,
    )
    .into_string();
    assert!(
        page.contains("Cookies stored 1970-01-01 00:00 UTC."),
        "{page}"
    );
    assert!(page.contains("Expired: YouTube no longer accepts these cookies"));
    assert!(page.contains("Test my cookies"));
    assert!(page.contains("Remove cookies"));
    assert!(page.contains("Replace cookies"));

    let untested = section_body(Some(&account(None)), false, "c", None).into_string();
    assert!(untested.contains("Not tested yet."));
}

#[test]
fn notices_and_outages_are_shown() {
    let page = section_body(
        None,
        true,
        "c",
        Some(Notice {
            ok: false,
            text: "These sign-in cookies are missing: SAPISID.".to_owned(),
        }),
    )
    .into_string();
    assert!(page.contains(r#"class="form-error""#));
    assert!(page.contains("SAPISID"));
    assert!(page.contains("temporarily unavailable"));
}
