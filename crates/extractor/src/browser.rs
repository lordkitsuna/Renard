//! One Chromium (and its Xvfb display, when configured) driven over
//! DevTools: the attestor's throwaway browser and the session keeper's
//! long-lived one.
//!
//! Both are closed to other local users (decisions-f): Chromium speaks
//! DevTools over a pipe only its parent holds (`--remote-debugging-pipe`,
//! see [`crate::cdp`]), not a local port anyone could connect to, and
//! Xvfb only admits clients that show the random cookie in the
//! Xauthority file this module writes into the private profile directory,
//! so nobody else can read the screen or type into it.

use std::ffi::c_int;
use std::os::fd::{AsRawFd, OwnedFd};
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::json;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};
use tokio::process::{Child, Command};

use crate::attestor::AttestError;
use crate::cdp::{CALL_TIMEOUT, Cdp};

/// How long Chromium gets to exit on its own after `Browser.close`.
const SHUTDOWN_GRACE: Duration = Duration::from_secs(5);

/// The file in the profile directory that holds the display's cookie.
const XAUTHORITY_FILE: &str = "Xauthority";

/// The X11 authorization protocol the cookie is for.
const MIT_MAGIC_COOKIE: &[u8] = b"MIT-MAGIC-COOKIE-1";

/// The Xauthority family that matches every address and display number:
/// the display number is only known once Xvfb has chosen it.
const FAMILY_WILD: u16 = 0xffff;

/// The descriptor Chromium reads its commands from under
/// `--remote-debugging-pipe`.
const CHROMIUM_COMMAND_FD: c_int = 3;
/// The descriptor Chromium writes its answers and events to.
const CHROMIUM_ANSWER_FD: c_int = 4;

/// The lowest descriptor the child's pipe ends are moved to before they
/// are put on 3 and 4, so neither move can overwrite the other.
const SPARE_FD_FLOOR: c_int = 5;

// POSIX calls for the child between fork and exec (std has no way to
// place a descriptor on a given number); libc is linked by std anyway.
unsafe extern "C" {
    fn fcntl(fd: c_int, cmd: c_int, ...) -> c_int;
    fn dup2(old_fd: c_int, new_fd: c_int) -> c_int;
    fn close(fd: c_int) -> c_int;
}

/// `fcntl`'s duplicate-to-the-lowest-free-descriptor-from command
/// (`F_DUPFD`, 0 on every POSIX system).
const F_DUPFD: c_int = 0;

/// A started browser and how to reach it.
pub(crate) struct Browser {
    child: Child,
    display: Option<(Child, String)>,
    /// The DevTools connection to the browser target.
    pub(crate) cdp: Cdp,
}

impl Browser {
    /// Starts Chromium with `profile` as its user data directory (on its
    /// own Xvfb display, or headless) plus `extra` flags, and checks that
    /// it answers on its DevTools pipe within [`CALL_TIMEOUT`].
    pub(crate) async fn launch(
        chromium: &Path,
        xvfb: Option<&Path>,
        profile: &Path,
        extra: &[&str],
    ) -> Result<Self, AttestError> {
        // The profile holds Chromium's crash dumps (which may hold a
        // session's cookies) and the display's Xauthority file: only the
        // service user may read it.
        create_private_dir(profile)
            .await
            .map_err(AttestError::Spawn)?;
        let display = match xvfb {
            Some(xvfb) => {
                let xauthority = profile.join(XAUTHORITY_FILE);
                write_xauthority(&xauthority)
                    .await
                    .map_err(AttestError::Xvfb)?;
                let (child, name) = start_xvfb(xvfb, &xauthority).await?;
                Some((child, name, xauthority))
            }
            None => None,
        };
        let (child, cdp) = spawn_chromium(chromium, display.as_ref(), profile, extra)?;
        let mut browser = Self {
            child,
            display: display.map(|(child, name, _)| (child, name)),
            cdp,
        };
        if browser
            .cdp
            .call(None, "Browser.getVersion", json!({}))
            .await
            .is_err()
        {
            browser.kill().await;
            return Err(AttestError::NoDevtools);
        }
        Ok(browser)
    }

    /// A browser over an existing connection (tests: a fake browser
    /// behind `cdp`, any harmless process as `child`).
    #[cfg(test)]
    pub(crate) fn from_parts(child: Child, cdp: Cdp) -> Self {
        Self {
            child,
            display: None,
            cdp,
        }
    }

    /// Closes the browser and its display. A browser whose connection
    /// broke (it stopped answering) is killed at once.
    pub(crate) async fn close(mut self) {
        if self.cdp.is_broken() {
            self.kill().await;
            return;
        }
        let _ = self.cdp.call(None, "Browser.close", json!({})).await;
        // Let Chromium shut down its helper processes itself: killed at once,
        // they are orphaned to process 1 (measured: 6 per run, 4 after a
        // clean exit; the crash handler and zygote detach on purpose). When
        // process 1 is Renard itself it never reaps them: see the startup
        // warning in the server.
        if tokio::time::timeout(SHUTDOWN_GRACE, self.child.wait())
            .await
            .is_err()
        {
            let _ = self.child.kill().await;
        }
        if let Some((mut xvfb, _)) = self.display {
            let _ = xvfb.kill().await;
        }
    }

    /// Kills the browser and its display without asking (a hung browser).
    pub(crate) async fn kill(mut self) {
        let _ = self.child.kill().await;
        if let Some((mut xvfb, _)) = self.display {
            let _ = xvfb.kill().await;
        }
    }
}

/// Spawns Chromium with its DevTools pipe on descriptors 3 and 4 and
/// returns the client for the other ends.
fn spawn_chromium(
    chromium: &Path,
    display: Option<&(Child, String, PathBuf)>,
    profile: &Path,
    extra: &[&str],
) -> Result<(Child, Cdp), AttestError> {
    let (command_read, command_write) = std::io::pipe().map_err(AttestError::Spawn)?;
    let (answer_read, answer_write) = std::io::pipe().map_err(AttestError::Spawn)?;
    let child_ends = [OwnedFd::from(command_read), OwnedFd::from(answer_write)];
    let mut command = Command::new(chromium);
    match display {
        Some((_, name, xauthority)) => {
            command
                .env("DISPLAY", name)
                .env("XAUTHORITY", xauthority)
                .env_remove("WAYLAND_DISPLAY")
                .arg("--ozone-platform=x11");
        }
        None => {
            command.arg("--headless");
        }
    }
    command
        .args([
            "--remote-debugging-pipe",
            "--no-first-run",
            "--no-default-browser-check",
            "--mute-audio",
            "--autoplay-policy=no-user-gesture-required",
            // Without this, Chromium under DevTools control sets
            // navigator.webdriver, and YouTube does not trust the visitor.
            "--disable-blink-features=AutomationControlled",
            "--window-size=1366,900",
            "--lang=en-US",
        ])
        .args(extra)
        .arg(format!("--user-data-dir={}", profile.display()))
        // Everything Chromium writes (crash reports, caches) goes into the
        // profile, never the service user's home (systemd's
        // ProtectHome=true makes that unwritable and Chromium fail).
        .env("HOME", profile)
        .env("XDG_CONFIG_HOME", profile.join(".config"))
        .env("XDG_CACHE_HOME", profile.join(".cache"))
        .arg("about:blank")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true);
    let fds = [child_ends[0].as_raw_fd(), child_ends[1].as_raw_fd()];
    // SAFETY: the closure runs in the child between fork and exec and
    // only makes async-signal-safe calls (fcntl, dup2, close) on
    // descriptors that stay open in the parent until `spawn` returns
    // (`child_ends` lives past it); it allocates nothing.
    unsafe {
        command.pre_exec(move || place_pipe_fds(fds));
    }
    let child = command.spawn().map_err(AttestError::Spawn)?;
    // The child holds its own copies now; ours must go, or the answer
    // pipe never reports that Chromium exited.
    drop(child_ends);
    let writer = tokio::net::unix::pipe::Sender::from_owned_fd(OwnedFd::from(command_write))
        .map_err(AttestError::Spawn)?;
    let reader = tokio::net::unix::pipe::Receiver::from_owned_fd(OwnedFd::from(answer_read))
        .map_err(AttestError::Spawn)?;
    Ok((child, Cdp::new(Box::new(reader), Box::new(writer))))
}

/// In the child: puts `[command_read, answer_write]` on descriptors 3 and
/// 4, open across exec. Both are first copied above 4, so placing one
/// never closes the other.
fn place_pipe_fds([command_read, answer_write]: [c_int; 2]) -> std::io::Result<()> {
    let mut spare = [0; 2];
    for (slot, fd) in spare.iter_mut().zip([command_read, answer_write]) {
        // SAFETY: fcntl(F_DUPFD) on an open descriptor; async-signal-safe.
        let copy = unsafe { fcntl(fd, F_DUPFD, SPARE_FD_FLOOR) };
        if copy < 0 {
            return Err(std::io::Error::last_os_error());
        }
        *slot = copy;
    }
    for (copy, target) in spare
        .into_iter()
        .zip([CHROMIUM_COMMAND_FD, CHROMIUM_ANSWER_FD])
    {
        // SAFETY: dup2 and close on descriptors this child owns;
        // async-signal-safe. dup2 leaves the target open across exec.
        let placed = unsafe { dup2(copy, target) };
        if placed < 0 {
            return Err(std::io::Error::last_os_error());
        }
        // SAFETY: as above; `copy` is no longer needed.
        unsafe { close(copy) };
    }
    Ok(())
}

/// Starts Xvfb (when configured) admitting only the clients that hold the
/// cookie in `xauthority`, and returns the display's number from
/// `-displayfd`; the server is killed when the child is dropped.
async fn start_xvfb(xvfb: &Path, xauthority: &Path) -> Result<(Child, String), AttestError> {
    let mut child = Command::new(xvfb)
        .args(["-displayfd", "1", "-screen", "0", "1920x1080x24"])
        .args(["-nolisten", "tcp", "-auth"])
        .arg(xauthority)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .map_err(AttestError::Xvfb)?;
    let stdout = child.stdout.take().ok_or(AttestError::NoDisplay)?;
    let mut line = String::new();
    let mut stdout = BufReader::new(stdout);
    match tokio::time::timeout(CALL_TIMEOUT, stdout.read_line(&mut line)).await {
        Ok(Ok(_)) => {}
        _ => return Err(AttestError::NoDisplay),
    }
    let display = display_name(&line).ok_or(AttestError::NoDisplay)?;
    Ok((child, display))
}

/// The X display (":99") for the number Xvfb wrote with `-displayfd`.
#[must_use]
pub fn display_name(displayfd_line: &str) -> Option<String> {
    let number = displayfd_line.trim();
    (!number.is_empty() && number.bytes().all(|b| b.is_ascii_digit())).then(|| format!(":{number}"))
}

/// Writes an Xauthority file at `path` (mode 0600) holding a new random
/// cookie for any display.
async fn write_xauthority(path: &Path) -> std::io::Result<()> {
    use tokio::io::AsyncWriteExt as _;
    let mut cookie = [0u8; 16];
    tokio::fs::File::open("/dev/urandom")
        .await?
        .read_exact(&mut cookie)
        .await?;
    let mut file = tokio::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(path)
        .await?;
    file.write_all(&xauthority_entry(&cookie)).await?;
    file.flush().await
}

/// One Xauthority entry granting `cookie` (MIT-MAGIC-COOKIE-1) for every
/// address and display: the family, then the address, display number,
/// protocol name and cookie, each as a big-endian 16-bit length and its
/// bytes (the format libXau reads).
#[must_use]
pub(crate) fn xauthority_entry(cookie: &[u8; 16]) -> Vec<u8> {
    let mut entry = FAMILY_WILD.to_be_bytes().to_vec();
    for field in [&b""[..], b"", MIT_MAGIC_COOKIE, cookie] {
        // Every field here is at most 18 bytes long.
        let len = field.len() as u16;
        entry.extend_from_slice(&len.to_be_bytes());
        entry.extend_from_slice(field);
    }
    entry
}

/// Creates `path` (and missing parents) readable by the service user
/// only (mode 0700); an existing directory is left as it is.
pub(crate) async fn create_private_dir(path: &Path) -> std::io::Result<()> {
    let mut builder = tokio::fs::DirBuilder::new();
    builder.recursive(true).mode(0o700);
    builder.create(path).await
}

#[cfg(test)]
#[path = "browser_tests.rs"]
mod browser_tests;
