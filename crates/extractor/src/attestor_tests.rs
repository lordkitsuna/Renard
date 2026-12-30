use super::*;

#[test]
fn the_user_agent_loses_the_headless_marker_and_keeps_the_version() {
    let headless = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) \
                    HeadlessChrome/159.0.0.0 Safari/537.36";
    let normal = normal_user_agent(headless);
    assert!(normal.contains(" Chrome/159.0.0.0 "), "{normal}");
    assert!(!normal.contains("Headless"));
    let already = "Mozilla/5.0 (X11; Linux x86_64) Chrome/143.0.0.0 Safari/537.36";
    assert_eq!(normal_user_agent(already), already);
}

#[test]
fn the_override_sends_matching_client_hints() {
    let headless = "Mozilla/5.0 (X11; Linux x86_64) HeadlessChrome/159.0.0.0 Safari/537.36";
    let params = user_agent_override(headless);
    assert!(!params.to_string().contains("Headless"));
    assert_eq!(params["userAgentMetadata"]["brands"][0]["version"], "159");
    assert_eq!(params["userAgentMetadata"]["mobile"], false);
    assert_eq!(chrome_major("no version here"), None);
}

#[test]
fn devtools_endpoint_is_read_from_stderr_and_must_be_loopback() {
    assert_eq!(
        devtools_endpoint("DevTools listening on ws://127.0.0.1:41823/devtools/browser/ab-cd\n"),
        Some("ws://127.0.0.1:41823/devtools/browser/ab-cd".to_owned())
    );
    assert_eq!(
        devtools_endpoint("[1221/120000.1:ERROR:gpu] something else"),
        None
    );
    assert_eq!(
        devtools_endpoint("DevTools listening on ws://192.168.1.9:41823/devtools/browser/x"),
        None
    );
}

#[test]
fn only_the_atr_response_counts_as_the_report() {
    let report = json!({
        "method": "Network.responseReceived",
        "params": { "response": { "url": "https://www.youtube.com/api/stats/atr?ns=yt", "status": 204 } }
    });
    assert!(is_report_response(&report));
    let other = json!({
        "method": "Network.responseReceived",
        "params": { "response": { "url": "https://www.youtube.com/api/stats/qoe?x=1" } }
    });
    assert!(!is_report_response(&other));
    let request = json!({
        "method": "Network.requestWillBeSent",
        "params": { "request": { "url": "https://www.youtube.com/api/stats/atr" } }
    });
    assert!(!is_report_response(&request));
}

#[test]
fn no_visitor_data_before_the_first_attestation() {
    let attestor = Attestor::new(
        PathBuf::from("/nonexistent/chromium"),
        None,
        PathBuf::from("."),
    );
    assert_eq!(attestor.visitor_data(), None);
}

#[tokio::test]
async fn a_missing_binary_fails_typed_and_keeps_no_visitor() {
    let work = std::env::temp_dir().join(format!("renard-attestor-test-{}", std::process::id()));
    let attestor = Attestor::new(PathBuf::from("/nonexistent/chromium"), None, work);
    assert!(matches!(
        attestor.attest().await,
        Err(AttestError::Spawn(_))
    ));
    assert_eq!(attestor.visitor_data(), None);
}

#[test]
fn a_page_that_will_not_play_is_a_block() {
    assert_eq!(
        blocked_status(&json!("LOGIN_REQUIRED")),
        Some("LOGIN_REQUIRED".to_owned())
    );
    assert_eq!(blocked_status(&json!("OK")), None);
    assert_eq!(blocked_status(&Value::Null), None);
}

#[test]
fn protection_statuses_are_read_from_ump_part_58() {
    // Part 58 {1: 3}, an unrelated part 20 {1: 7}, part 58 {2: 9, 1: 1}.
    let body = [58, 2, 0x08, 3, 20, 2, 0x08, 7, 58, 4, 0x10, 9, 0x08, 1];
    assert_eq!(protection_statuses(&body), vec![3, 1]);
    // A truncated part ends the scan without a panic.
    assert_eq!(protection_statuses(&[58, 9, 0x08]), Vec::<i64>::new());
}

#[test]
fn the_display_comes_from_xvfbs_displayfd_line() {
    assert_eq!(display_name("99\n"), Some(":99".to_owned()));
    assert_eq!(display_name("1"), Some(":1".to_owned()));
    assert_eq!(display_name(""), None);
    assert_eq!(display_name("(EE) no screens\n"), None);
}

#[tokio::test]
async fn a_missing_xvfb_fails_typed_before_chromium_starts() {
    let work = std::env::temp_dir().join(format!("renard-attestor-xvfb-{}", std::process::id()));
    let attestor = Attestor::new(
        PathBuf::from("/nonexistent/chromium"),
        Some(PathBuf::from("/nonexistent/Xvfb")),
        work,
    );
    assert!(matches!(attestor.attest().await, Err(AttestError::Xvfb(_))));
}

#[test]
fn refusals_in_a_row_back_off_up_to_an_hour() {
    let minutes = |failures| retry_wait(failures).as_secs() / 60;
    assert_eq!(
        [1, 2, 3, 4, 5, 9, u32::MAX].map(minutes),
        [5, 10, 20, 40, 60, 60, 60]
    );
}

#[test]
fn a_bot_check_pauses_the_refresh_once() {
    let attestor = Attestor::new(
        PathBuf::from("/nonexistent/chromium"),
        None,
        std::env::temp_dir().join("renard-attestor-pause-test"),
    );
    assert!(attestor.paused_for().is_none());
    assert!(!attestor.paused(), "not flagged before a bot check");
    assert!(
        attestor.note_bot_check(),
        "the first bot check starts a pause"
    );
    assert!(
        !attestor.note_bot_check(),
        "a second one while paused does not"
    );
    assert!(attestor.paused(), "flagged during the pause (skip-seed-1)");
    let wait = attestor.paused_for().expect("paused");
    assert!(wait > BLOCKED_INTERVAL - Duration::from_secs(5) && wait <= BLOCKED_INTERVAL);
}

#[tokio::test]
async fn browser_profiles_are_private_to_the_service_user() {
    use std::os::unix::fs::PermissionsExt as _;
    let work = std::env::temp_dir().join(format!("renard-attestor-mode-{}", std::process::id()));
    let profile = work.join("profile");
    create_private_dir(&profile).await.expect("creates");
    let mode = std::fs::metadata(&profile)
        .expect("exists")
        .permissions()
        .mode();
    let _ = std::fs::remove_dir_all(&work);
    assert_eq!(
        mode & 0o777,
        0o700,
        "the profile must be closed to other users: {mode:o}"
    );
}
