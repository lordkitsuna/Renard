//! Live browser smoke test for the web UI (step 5k): spawns `renard`
//! with a temporary no-database config on a free local port, waits for
//! the healthcheck, then drives a headless browser through the real web
//! pages via `tests/browser/ui_smoke.cjs`. The runner script (Playwright
//! launcher) is named by `RENARD_BROWSER_RUNNER`; without it the test does
//! not run unless `RENARD_REQUIRE_BROWSER=1` (docs/dev-environment.md).

use std::io::Write;
use std::net::TcpListener;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

/// Keeps the spawned child and kills it on drop, so the binary does not
/// outlive the test on a panic or an early return.
struct Guard {
    child: Option<Child>,
}

impl Guard {
    /// Polls the child without waiting: `None` from `try_wait` means alive.
    fn alive(&mut self) -> bool {
        let child = self.child.as_mut().expect("the child is still tracked");
        child
            .try_wait()
            .expect("the child's state is readable")
            .is_none()
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

/// Asks the OS for a free port: bind port 0, read the assigned port.
fn free_port() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").expect("binds an ephemeral port");
    listener
        .local_addr()
        .expect("the listener has an address")
        .port()
}

async fn wait_for_healthcheck(base: &str) {
    let client = reqwest::Client::new();
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        let healthy = client
            .get(format!("{base}/healthcheck"))
            .send()
            .await
            .is_ok_and(|response| response.status().is_success());
        if healthy {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "the binary did not become healthy within 60s"
        );
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
}

#[tokio::test]
async fn net_browser_ui_smoke() {
    let deadline = Duration::from_secs(240);

    let port = free_port();
    let root = std::env::temp_dir().join(format!("renard-browser-smoke-{}", std::process::id()));
    let data_dir = root.join("data");
    std::fs::create_dir_all(&data_dir).expect("the data dir is created");
    let config_path = root.join("config.toml");
    let mut file = std::fs::File::create(&config_path).expect("the config file is created");
    writeln!(file, "listen = \"127.0.0.1:{port}\"").expect("the listen line is written");
    writeln!(file, "public_url = \"http://127.0.0.1:{port}\"")
        .expect("the public_url line is written");
    writeln!(file, "data_dir = \"{}\"", data_dir.display()).expect("the data_dir line is written");
    writeln!(file, "[proxy]\nhash_secret = \"test-secret\"").expect("the proxy section is written");
    drop(file);

    let child = Command::new(env!("CARGO_BIN_EXE_renard"))
        .arg("--config")
        .arg(&config_path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("the renard binary is spawned");
    let mut guard = Guard { child: Some(child) };
    let base = format!("http://127.0.0.1:{port}");

    let Some(runner) = browser_runner() else {
        return;
    };
    assert!(
        std::path::Path::new(&runner).exists(),
        "browser runner not found at {runner} (set RENARD_BROWSER_RUNNER to override)"
    );
    let script = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/browser/ui_smoke.cjs"
    )
    .to_string();
    assert!(
        std::path::Path::new(&script).exists(),
        "browser smoke script missing at {script}"
    );

    tokio::time::timeout(deadline, async {
        wait_for_healthcheck(&base).await;
        let output = Command::new(&runner)
            .arg(&script)
            .arg(&base)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()
            .expect("the browser runner is spawned");
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        for line in stdout.lines() {
            eprintln!("{line}");
        }
        if !stderr.trim().is_empty() {
            for line in stderr.lines() {
                eprintln!("{line}");
            }
        }
        assert!(
            output.status.success(),
            "the browser smoke test exited with {:?}",
            output.status.code()
        );
        assert!(
            guard.alive(),
            "the binary is still running after the smoke test"
        );
    })
    .await
    .expect("the browser smoke test finished within 4 minutes");

    let mut child = guard.child.take().expect("the child is still running");
    child.kill().expect("the child is killed");
    child.wait().expect("the child has exited");
    let _ = std::fs::remove_dir_all(&root);
}

/// The runner script from `RENARD_BROWSER_RUNNER`. Without one the smoke
/// test does not run (a note says so) unless `RENARD_REQUIRE_BROWSER=1`,
/// which machines that have a runner set so a lost setting cannot hide a
/// failure (docs/dev-environment.md).
fn browser_runner() -> Option<String> {
    if let Ok(runner) = std::env::var("RENARD_BROWSER_RUNNER") {
        return Some(runner);
    }
    assert!(
        std::env::var("RENARD_REQUIRE_BROWSER").as_deref() != Ok("1"),
        "RENARD_REQUIRE_BROWSER=1 but RENARD_BROWSER_RUNNER is not set"
    );
    eprintln!("net_browser_ui_smoke: NOT RUN (set RENARD_BROWSER_RUNNER, docs/dev-environment.md)");
    None
}
