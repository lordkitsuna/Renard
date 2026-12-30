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

/// A fake browser on the far end of a DevTools pipe: it answers the
/// commands in `answered` (an empty result) and never answers any other,
/// like a Chromium that hung.
fn hanging_browser(answered: &'static [&'static str]) -> crate::cdp::Cdp {
    use crate::cdp::{read_frame, write_frame};
    let (writer, mut commands) = tokio::io::duplex(1 << 16);
    let (mut answers, reader) = tokio::io::duplex(1 << 16);
    tokio::spawn(async move {
        let mut commands = tokio::io::BufReader::new(&mut commands);
        while let Ok(Some(frame)) = read_frame(&mut commands).await {
            let Ok(command) = serde_json::from_slice::<Value>(&frame) else {
                return;
            };
            if command["method"]
                .as_str()
                .is_some_and(|method| answered.contains(&method))
            {
                let answer = json!({ "id": command["id"], "result": {} });
                if write_frame(&mut answers, &answer.to_string())
                    .await
                    .is_err()
                {
                    return;
                }
            }
        }
    });
    crate::cdp::Cdp::new(Box::new(reader), Box::new(writer))
        .with_call_timeout(std::time::Duration::from_millis(100))
}

/// A keeper whose Chromium cannot start, holding `owner` in a running
/// fake browser behind `cdp`; also the fake browser's process id.
async fn keeper_with(cdp: crate::cdp::Cdp, owner: &str) -> (SessionKeeper, u32) {
    let work =
        std::env::temp_dir().join(format!("renard-keeper-hung-{}-{owner}", std::process::id()));
    let keeper = SessionKeeper::new(PathBuf::from("/nonexistent/chromium"), None, work);
    // Any harmless process stands in for Chromium's.
    let process = tokio::process::Command::new("sleep")
        .arg("30")
        .kill_on_drop(true)
        .spawn()
        .expect("sleep starts");
    let pid = process.id().expect("a running process");
    let mut state = keeper.inner.running.lock().await;
    state.browser = Some(Browser::from_parts(process, cdp));
    state.held.insert(
        owner.to_owned(),
        Held {
            context_id: "context-1".to_owned(),
            last_cookie: "SAPISID=fake; __Secure-3PSID=fake".to_owned(),
        },
    );
    drop(state);
    (keeper, pid)
}

/// Whether process `pid` still exists (a killed and reaped one does not).
fn running(pid: u32) -> bool {
    std::path::Path::new(&format!("/proc/{pid}")).exists()
}

#[tokio::test]
async fn a_hung_cookie_read_fails_and_the_browser_is_replaced() {
    let (keeper, pid) = keeper_with(hanging_browser(&["Browser.getVersion"]), "hung-read").await;
    let read = keeper.cookie("hung-read").await;
    assert!(
        matches!(&read, Err(AttestError::DevtoolsTimeout(method)) if method == "Storage.getCookies"),
        "the hung call is reported failed: {read:?}"
    );
    assert!(
        keeper.inner.running.lock().await.browser.is_none(),
        "the hung browser is dropped"
    );
    assert!(!running(pid), "the hung browser's process was killed");
    let again = keeper.cookie("hung-read").await;
    assert!(
        matches!(again, Err(AttestError::Spawn(_))),
        "the next call starts a fresh browser: {again:?}"
    );
    assert_eq!(keeper.owners().await, vec!["hung-read".to_owned()]);
    let _ = std::fs::remove_dir_all(&keeper.inner.work_dir);
}

#[tokio::test]
async fn a_browser_that_stops_answering_is_replaced_before_use() {
    let (keeper, pid) = keeper_with(hanging_browser(&[]), "hung-check").await;
    let read = keeper.cookie("hung-check").await;
    assert!(
        matches!(read, Err(AttestError::Spawn(_))),
        "the liveness check gave up and a fresh start was tried: {read:?}"
    );
    assert!(!running(pid), "the hung browser's process was killed");
    let _ = std::fs::remove_dir_all(&keeper.inner.work_dir);
}
