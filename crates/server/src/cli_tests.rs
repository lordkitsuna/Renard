use std::io::Cursor;

use crate::cli;

fn argv(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| name.to_string()).collect()
}

fn assert_create_user(command: cli::Command, username: &str, admin: bool) {
    match command {
        cli::Command::CreateUser {
            username: got,
            admin: got_admin,
            ..
        } => {
            assert_eq!(got, username, "username matches");
            assert_eq!(got_admin, admin, "admin flag matches");
        }
        other => panic!("expected create-user, got {other:?}"),
    }
}

#[test]
fn no_arguments_serves() {
    let command = cli::parse_args(&argv(&["renard"])).expect("no arguments is valid");
    assert!(
        matches!(command, cli::Command::Serve { .. }),
        "no arguments means serve"
    );
}

#[test]
fn create_user_positional_only() {
    let command = cli::parse_args(&argv(&["renard", "create-user", "alice"]))
        .expect("create-user alice is valid");
    assert_create_user(command, "alice", false);
}

#[test]
fn create_user_admin_flag() {
    let command = cli::parse_args(&argv(&["renard", "create-user", "alice", "--admin"]))
        .expect("create-user alice --admin is valid");
    assert_create_user(command, "alice", true);
}

#[test]
fn create_user_without_username_fails() {
    let err = cli::parse_args(&argv(&["renard", "create-user"])).expect_err("username is required");
    assert!(err.contains("create-user"), "usage names the subcommand");
}

#[test]
fn unknown_flag_fails() {
    cli::parse_args(&argv(&["renard", "--bogus"])).expect_err("unknown flags are rejected");
}

#[test]
fn unknown_command_fails() {
    cli::parse_args(&argv(&["renard", "frobnicate"]))
        .expect_err("unknown subcommands are rejected");
}

#[test]
fn config_flag_before_subcommand() {
    let command = cli::parse_args(&argv(&[
        "renard",
        "--config",
        "site.toml",
        "create-user",
        "alice",
    ]))
    .expect("config before the subcommand is valid");
    match command {
        cli::Command::CreateUser { config, .. } => {
            assert_eq!(config.as_deref(), Some(std::path::Path::new("site.toml")));
        }
        other => panic!("expected create-user, got {other:?}"),
    }
}

#[test]
fn config_flag_after_subcommand() {
    let command = cli::parse_args(&argv(&[
        "renard",
        "create-user",
        "alice",
        "--config",
        "site.toml",
    ]))
    .expect("config after the subcommand is valid");
    match command {
        cli::Command::CreateUser { config, .. } => {
            assert_eq!(config.as_deref(), Some(std::path::Path::new("site.toml")));
        }
        other => panic!("expected create-user, got {other:?}"),
    }
}

#[test]
fn config_flag_alone_serves() {
    let command = cli::parse_args(&argv(&["renard", "--config", "site.toml"]))
        .expect("config alone is valid");
    match command {
        cli::Command::Serve { config } => {
            assert_eq!(config.as_deref(), Some(std::path::Path::new("site.toml")));
        }
        other => panic!("expected serve, got {other:?}"),
    }
}

#[test]
fn password_line_strips_newline() {
    let password = cli::read_password_line(Cursor::new(b"secret\n"))
        .expect("one line with a newline is valid");
    assert_eq!(password, "secret");
}

#[test]
fn password_line_strips_crlf() {
    let password =
        cli::read_password_line(Cursor::new(b"secret\r\n")).expect("one line with a CRLF is valid");
    assert_eq!(password, "secret");
}

#[test]
fn password_line_eof_fails() {
    cli::read_password_line(Cursor::new(b"")).expect_err("empty input is rejected");
}

#[test]
fn password_line_empty_line_fails() {
    cli::read_password_line(Cursor::new(b"\n")).expect_err("an empty line is rejected");
}

#[test]
fn password_line_preserves_inner_spaces() {
    let password = cli::read_password_line(Cursor::new(b"pass word\n"))
        .expect("spaces inside the password are fine");
    assert_eq!(password, "pass word");
}

#[tokio::test]
#[ignore = "requires test database"]
async fn create_user_creates_admin_account() {
    let test_db = db::TestDb::new().await;
    let db = test_db.db();
    let created = cli::create_user(db, "Alice", "correct horse battery", true)
        .await
        .expect("the account is created");
    assert_eq!(created, "alice", "the username is lowercased");
    let user = db
        .user_by_username("alice")
        .await
        .expect("the query succeeds")
        .expect("the account exists");
    assert!(user.is_admin, "the admin flag is stored");
    assert!(
        auth::verify_password("correct horse battery", &user.password_hash),
        "the stored hash verifies the password"
    );
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn create_user_rejects_duplicate() {
    let test_db = db::TestDb::new().await;
    let db = test_db.db();
    cli::create_user(db, "alice", "correct horse battery", false)
        .await
        .expect("the first account is created");
    let err = cli::create_user(db, "ALICE", "correct horse battery", false)
        .await
        .expect_err("the duplicate username is rejected");
    assert_eq!(err, "username already taken");
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn create_user_rejects_short_password() {
    let test_db = db::TestDb::new().await;
    let db = test_db.db();
    let err = cli::create_user(db, "alice", "abc", false)
        .await
        .expect_err("a short password is rejected");
    assert_eq!(err, "password must be at least 8 characters");
    test_db.drop_schema().await;
}

#[tokio::test]
#[ignore = "requires test database"]
async fn create_user_trims_and_refuses_lookalike_names() {
    let test_db = db::TestDb::new().await;
    let db = test_db.db();
    let created = cli::create_user(db, " Bob ", "correct horse battery", false)
        .await
        .expect("a padded plain name is created");
    assert_eq!(created, "bob", "the name is stored trimmed");
    let err = cli::create_user(db, "b\u{00f6}b", "correct horse battery", false)
        .await
        .expect_err("an accented name is refused");
    assert_eq!(err, auth::USERNAME_CHARACTERS);
    test_db.drop_schema().await;
}

#[test]
fn version_flag_is_a_command_of_its_own() {
    let command = cli::parse_args(&argv(&["renard", "--version"])).expect("--version is valid");
    assert!(
        matches!(command, cli::Command::Version),
        "--version means the version command"
    );
    assert_eq!(
        command.config_path(),
        None,
        "--version never reads a config file"
    );
    let version = cli::version_line();
    assert!(
        version.starts_with("renard ") && version.len() > "renard ".len(),
        "the version line names the program and a version: {version}"
    );
    assert!(
        !version.contains("http") && !version.contains('@'),
        "the version line is not a URL: {version}"
    );
}

#[test]
fn check_config_command_keeps_the_config_path() {
    let command = cli::parse_args(&argv(&["renard", "check-config"])).expect("check-config");
    match command {
        cli::Command::CheckConfig { config } => assert_eq!(config, None, "no --config given"),
        other => panic!("expected check-config, got {other:?}"),
    }
    let command = cli::parse_args(&argv(&[
        "renard",
        "--config",
        "/etc/renard/config.toml",
        "check-config",
    ]))
    .expect("--config before check-config");
    assert_eq!(
        command.config_path().map(|path| path.display().to_string()),
        Some("/etc/renard/config.toml".to_string()),
        "the --config path is kept"
    );
    let command = cli::parse_args(&argv(&[
        "renard",
        "check-config",
        "--config",
        "/tmp/c.toml",
    ]))
    .expect("--config after check-config");
    assert_eq!(
        command.config_path().map(|path| path.display().to_string()),
        Some("/tmp/c.toml".to_string()),
        "the --config path is kept on either side"
    );
}

/// A config file for the checks below, removed at the end of the test.
struct TempConfig {
    path: std::path::PathBuf,
}

impl TempConfig {
    fn with_text(text: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "renard-check-config-{}-{}.toml",
            std::process::id(),
            text.len()
        ));
        std::fs::write(&path, text).expect("the temp config is writable");
        Self { path }
    }
}

impl Drop for TempConfig {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

#[test]
fn check_config_accepts_a_valid_file_and_reports_a_broken_one() {
    // A fake credential: an error message that repeats it is a bug.
    const FAKE_URL: &str = "postgres://user:fakepassword@localhost/fakedb";
    let good = TempConfig::with_text(&format!(
        "[db]\ndatabase_url = \"{FAKE_URL}\"\n[proxy]\nhash_secret = \"test-secret\"\n"
    ));
    assert!(
        cli::check_config(Some(&good.path)).is_ok(),
        "a valid config passes the check"
    );
    let bad = TempConfig::with_text(&format!(
        "log_level = \"chatty\"\n[db]\ndatabase_url = \"{FAKE_URL}\"\n"
    ));
    let error = cli::check_config(Some(&bad.path))
        .expect_err("an invalid level fails the check")
        .to_string();
    assert!(
        error.contains("log_level"),
        "the error names the key: {error}"
    );
    assert!(
        !error.contains(FAKE_URL) && !error.contains("fakepassword"),
        "the error never repeats the database URL: {error}"
    );
    let missing = cli::check_config(Some(std::path::Path::new(
        "/nonexistent/renard-check-config.toml",
    )))
    .expect_err("a missing file fails the check")
    .to_string();
    assert!(missing.contains("config file"), "the error names the file");
    // Owner 12-19: `[proxy] hash_secret` is required, and the built-in
    // defaults have none, so running without a config file is refused.
    let defaults = cli::check_config(None)
        .expect_err("no --config means the defaults, which lack the required hash_secret")
        .to_string();
    assert!(
        defaults.contains("hash_secret"),
        "the error names the missing key: {defaults}"
    );
}

#[test]
fn first_line_keeps_a_crash_message_short() {
    let crash =
        "botguard: binary failed (status signal: 5 (SIGTRAP)): frame 0\n  frame 1\n  frame 2";
    assert_eq!(
        cli::first_line(crash),
        "botguard: binary failed (status signal: 5 (SIGTRAP)): frame 0"
    );
    assert_eq!(cli::first_line(&"x".repeat(500)).len(), 200);
    assert_eq!(cli::first_line(""), "");
}
