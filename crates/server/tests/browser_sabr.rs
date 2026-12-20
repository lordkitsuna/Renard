//! Live SABR playback in a real browser (sabr-ladder-1): spawns `rustpiped`
//! with `[proxy.sabr] prefer = true` on a free local port, then runs
//! `tests/browser/sabr_watch.cjs` (play, seek) and
//! `tests/browser/sabr_quality.cjs` (every rung of the ladder, switches up,
//! down and up again, a seek on the top rung) in headless Chromium. With
//! `RUSTPIPED_BOTGUARD_BIN` set the server uses botguard and the mweb
//! client; without it, the IOS client. The Playwright runner defaults to
//! `/work/.browser-tools/run.sh` (override: `RUSTPIPED_BROWSER_RUNNER`).

use std::io::Write;
use std::net::TcpListener;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

/// A stable public video with a 4K ladder in three codecs.
const VIDEO: &str = "dQw4w9WgXcQ";

/// Keeps the spawned child and kills it on drop.
struct Guard {
    child: Option<Child>,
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

/// Runs one browser script against `base` and asserts it passed: exit 0
/// and no JSON line with `"ok":false`. The lines go to stderr either way.
fn run_script(runner: &str, script: &str, base: &str) {
    let path = format!(
        "{}/../../tests/browser/{script}",
        env!("CARGO_MANIFEST_DIR")
    );
    assert!(
        std::path::Path::new(&path).exists(),
        "browser script missing at {path}"
    );
    let output = Command::new(runner)
        .arg(&path)
        .arg(base)
        .arg(VIDEO)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .expect("the browser runner is spawned");
    let stdout = String::from_utf8_lossy(&output.stdout);
    for line in stdout.lines() {
        eprintln!("{line}");
    }
    for line in String::from_utf8_lossy(&output.stderr).lines() {
        eprintln!("{line}");
    }
    assert!(
        !stdout.contains("\"ok\":false"),
        "{script} reported a failed check (see the JSON lines above)"
    );
    assert!(
        output.status.success(),
        "{script} exited with {:?} (see the JSON lines above)",
        output.status.code()
    );
}

#[tokio::test]
#[ignore = "requires network access to YouTube and a headless browser (Playwright)"]
async fn net_sabr_browser_ladder() {
    let deadline = Duration::from_secs(900);
    let port = free_port();
    let root = std::env::temp_dir().join(format!("rustpiped-sabr-browser-{}", std::process::id()));
    let data_dir = root.join("data");
    std::fs::create_dir_all(&data_dir).expect("the data dir is created");
    let config_path = root.join("config.toml");
    let mut file = std::fs::File::create(&config_path).expect("the config file is created");
    writeln!(file, "listen = \"127.0.0.1:{port}\"").expect("the listen line is written");
    writeln!(file, "public_url = \"http://127.0.0.1:{port}\"")
        .expect("the public_url line is written");
    writeln!(file, "data_dir = \"{}\"", data_dir.display()).expect("the data_dir line is written");
    writeln!(file, "[proxy]\nhash_secret = \"test-secret\"").expect("the proxy section is written");
    writeln!(
        file,
        "[proxy.sabr]\nprefer = true\nplayer_client = \"mweb\""
    )
    .expect("the sabr section is written");
    if let Some(bin) = std::env::var_os("RUSTPIPED_BOTGUARD_BIN") {
        let bin = bin
            .to_string_lossy()
            .replace('\\', "\\\\")
            .replace('"', "\\\"");
        writeln!(file, "[youtube.botguard]\nbin = \"{bin}\"")
            .expect("the botguard section is written");
    }
    drop(file);

    // The server log stays in the temp dir when the test fails.
    let log_path = root.join("server.log");
    let log = std::fs::File::create(&log_path).expect("the server log is created");
    let child = Command::new(env!("CARGO_BIN_EXE_rustpiped"))
        .arg("--config")
        .arg(&config_path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(log)
        .spawn()
        .expect("the rustpiped binary is spawned");
    let _guard = Guard { child: Some(child) };
    let base = format!("http://127.0.0.1:{port}");
    let runner = std::env::var("RUSTPIPED_BROWSER_RUNNER")
        .unwrap_or_else(|_| "/work/.browser-tools/run.sh".to_string());
    assert!(
        std::path::Path::new(&runner).exists(),
        "browser runner not found at {runner} (set RUSTPIPED_BROWSER_RUNNER to override)"
    );

    tokio::time::timeout(deadline, async {
        wait_for_healthcheck(&base).await;
        eprintln!("server log: {}", log_path.display());
        run_script(&runner, "sabr_watch.cjs", &base);
        run_script(&runner, "sabr_quality.cjs", &base);
    })
    .await
    .expect("the SABR browser checks finished within 15 minutes");
    let _ = std::fs::remove_dir_all(&root);
}
