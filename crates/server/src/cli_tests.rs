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
    let command = cli::parse_args(&argv(&["rustpiped"])).expect("no arguments is valid");
    assert!(
        matches!(command, cli::Command::Serve { .. }),
        "no arguments means serve"
    );
}

#[test]
fn create_user_positional_only() {
    let command = cli::parse_args(&argv(&["rustpiped", "create-user", "alice"]))
        .expect("create-user alice is valid");
    assert_create_user(command, "alice", false);
}

#[test]
fn create_user_admin_flag() {
    let command = cli::parse_args(&argv(&["rustpiped", "create-user", "alice", "--admin"]))
        .expect("create-user alice --admin is valid");
    assert_create_user(command, "alice", true);
}

#[test]
fn create_user_without_username_fails() {
    let err =
        cli::parse_args(&argv(&["rustpiped", "create-user"])).expect_err("username is required");
    assert!(err.contains("create-user"), "usage names the subcommand");
}

#[test]
fn unknown_flag_fails() {
    cli::parse_args(&argv(&["rustpiped", "--bogus"])).expect_err("unknown flags are rejected");
}

#[test]
fn unknown_command_fails() {
    cli::parse_args(&argv(&["rustpiped", "frobnicate"]))
        .expect_err("unknown subcommands are rejected");
}

#[test]
fn config_flag_before_subcommand() {
    let command = cli::parse_args(&argv(&[
        "rustpiped",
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
        "rustpiped",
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
    let command = cli::parse_args(&argv(&["rustpiped", "--config", "site.toml"]))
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
