use std::os::unix::fs::PermissionsExt as _;

use super::*;

/// A scratch directory of this test process.
fn work_dir(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("renard-browser-{name}-{}", std::process::id()))
}

#[test]
fn the_display_comes_from_xvfbs_displayfd_line() {
    assert_eq!(display_name("99\n"), Some(":99".to_owned()));
    assert_eq!(display_name("1"), Some(":1".to_owned()));
    assert_eq!(display_name(""), None);
    assert_eq!(display_name("(EE) no screens\n"), None);
}

#[tokio::test]
async fn browser_profiles_are_private_to_the_service_user() {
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

#[test]
fn an_xauthority_entry_grants_the_cookie_for_every_display() {
    let cookie = [0xab; 16];
    let entry = xauthority_entry(&cookie);
    let mut expected = vec![0xff, 0xff, 0, 0, 0, 0, 0, 18];
    expected.extend_from_slice(b"MIT-MAGIC-COOKIE-1");
    expected.extend_from_slice(&[0, 16]);
    expected.extend_from_slice(&cookie);
    assert_eq!(entry, expected, "family wild, no address, any display");
}

#[tokio::test]
async fn the_xauthority_file_is_private_and_random() {
    let work = work_dir("xauth");
    create_private_dir(&work).await.expect("creates");
    let first = work.join("first");
    let second = work.join("second");
    write_xauthority(&first).await.expect("writes");
    write_xauthority(&second).await.expect("writes");
    let mode = std::fs::metadata(&first)
        .expect("exists")
        .permissions()
        .mode();
    let first = std::fs::read(&first).expect("reads");
    let second = std::fs::read(&second).expect("reads");
    let _ = std::fs::remove_dir_all(&work);
    assert_eq!(
        mode & 0o777,
        0o600,
        "only the service user reads it: {mode:o}"
    );
    assert_eq!(first.len(), 44, "one entry with a 16-byte cookie");
    assert_eq!(first[..28], second[..28], "the same header");
    assert_ne!(first[28..], second[28..], "a new cookie each time");
}

/// A stand-in for Chromium: reads the start of the first command from
/// descriptor 3 and answers it on descriptor 4, as Chromium does under
/// `--remote-debugging-pipe`.
const FAKE_CHROMIUM: &str = "#!/bin/sh\n\
head -c 1 <&3 >/dev/null || exit 1\n\
printf '{\"id\":1,\"result\":{\"product\":\"Fake/1\"}}\\000' >&4\n\
exec sleep 30\n";

/// Writes an executable stand-in for Chromium into `work`.
fn stand_in(work: &Path, script: &str) -> PathBuf {
    let fake = work.join("chromium");
    std::fs::write(&fake, script).expect("writes the stand-in");
    std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o700)).expect("chmod");
    fake
}

/// [`Browser::launch`], tried again while the just-written stand-in is
/// still open for writing in a process another test forks meanwhile.
async fn launch(fake: &Path, profile: &Path) -> Result<Browser, AttestError> {
    let mut tries = 0;
    loop {
        match Browser::launch(fake, None, profile, &[]).await {
            Err(AttestError::Spawn(error))
                if error.kind() == std::io::ErrorKind::ExecutableFileBusy && tries < 10 =>
            {
                tries += 1;
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            launched => return launched,
        }
    }
}

#[tokio::test]
async fn chromium_gets_its_devtools_pipe_on_descriptors_3_and_4() {
    let work = work_dir("pipe");
    create_private_dir(&work).await.expect("creates");
    let fake = stand_in(&work, FAKE_CHROMIUM);
    let launched = launch(&fake, &work.join("profile")).await;
    let _ = std::fs::remove_dir_all(&work);
    let browser = launched.expect("the stand-in answered on its pipe");
    browser.kill().await;
}

#[tokio::test]
async fn a_browser_that_closes_its_pipe_is_no_devtools() {
    let work = work_dir("silent");
    create_private_dir(&work).await.expect("creates");
    // Exits at once: the answer pipe closes without a word.
    let fake = stand_in(&work, "#!/bin/sh\nexit 0\n");
    let launched = launch(&fake, &work.join("profile")).await;
    let _ = std::fs::remove_dir_all(&work);
    assert!(
        matches!(launched, Err(AttestError::NoDevtools)),
        "a closed pipe is reported typed"
    );
}
