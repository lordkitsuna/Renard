//! Live smoke test for the compiled binary: spawns `rustpiped` with a
//! temporary no-database config on a free local port and hits the request
//! handlers that used to overflow the worker stack in debug builds.

use std::io::Write;
use std::net::TcpListener;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use axum::http::StatusCode;

const VIDEO_ID: &str = "dQw4w9WgXcQ";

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
#[ignore = "live: runs the real binary against YouTube"]
async fn net_binary_serves_watch_streams_and_dash_without_crashing() {
    let port = free_port();
    let root = std::env::temp_dir().join(format!("rustpiped-binary-smoke-{}", std::process::id()));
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

    let child = Command::new(env!("CARGO_BIN_EXE_rustpiped"))
        .arg("--config")
        .arg(&config_path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("the rustpiped binary is spawned");
    let mut guard = Guard { child: Some(child) };
    let base = format!("http://127.0.0.1:{port}");

    wait_for_healthcheck(&base).await;

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(90))
        .build()
        .expect("the HTTP client is built");
    for path in [
        format!("/streams/{VIDEO_ID}"),
        format!("/ui/watch?v={VIDEO_ID}"),
        format!("/x/dash/{VIDEO_ID}.mpd"),
        "/ui/search?q=rick+astley".to_string(),
    ] {
        let response = client
            .get(format!("{base}{path}"))
            .send()
            .await
            .expect("the request completes");
        let status = response.status();
        assert!(
            status.is_success()
                || matches!(
                    status,
                    StatusCode::TOO_MANY_REQUESTS | StatusCode::SERVICE_UNAVAILABLE
                ),
            "{path}: expected 200 (503/429 only when upstream throttles), got {status}"
        );
        assert!(guard.alive(), "the binary is still running after {path}");
    }

    let mut child = guard.child.take().expect("the child is still running");
    child.kill().expect("the child is killed");
    child.wait().expect("the child has exited");
    let _ = std::fs::remove_dir_all(&root);
}
