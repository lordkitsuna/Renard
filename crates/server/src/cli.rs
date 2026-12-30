//! Command-line parsing and the one-time `create-user` bootstrap.
//!
//! The binary runs the server with no subcommand. `create-user` creates an
//! account directly in the database without starting the server; the
//! password comes from stdin only, never from an argument or an env var, and
//! no error string ever contains the password, a hash, or a URL.

use std::io::BufRead;
use std::io::IsTerminal;
use std::path::Path;
use std::path::PathBuf;

use clap::ArgAction;

use crate::server_config::ServerConfig;

/// The command to run.
#[derive(Debug)]
pub enum Command {
    /// Run the server (no subcommand).
    Serve {
        /// The `--config` path, if given.
        config: Option<PathBuf>,
    },
    /// Create an account directly in the database.
    CreateUser {
        /// The `--config` path, if given.
        config: Option<PathBuf>,
        username: String,
        admin: bool,
    },
    /// Print the version and exit.
    Version,
    /// Load and validate the config, print the result and exit. Never opens
    /// a database connection and never binds a port.
    CheckConfig {
        /// The `--config` path, if given.
        config: Option<PathBuf>,
    },
}

impl Command {
    /// The `--config` path, whichever command was given.
    pub fn config_path(&self) -> Option<&PathBuf> {
        match self {
            Command::Serve { config }
            | Command::CreateUser { config, .. }
            | Command::CheckConfig { config } => config.as_ref(),
            Command::Version => None,
        }
    }
}

/// The `--version` output: the name and the crate version. The git commit is
/// not included: reading it in would need a build script or a new crate.
pub fn version_line() -> &'static str {
    concat!("renard ", env!("CARGO_PKG_VERSION"))
}

/// Loads and validates the config file, the same code path startup uses,
/// without connecting to the database or binding a port. The error is the
/// message to print; it never contains the database URL.
pub fn check_config(
    path: Option<&Path>,
) -> Result<ServerConfig, crate::server_config::ConfigError> {
    ServerConfig::load(path)
}

/// The `check-config` report lines about the optional botguard sidecar
/// and the SABR player client. Never prints token material: the probe
/// surfaces the `--version` output only (app + API versions).
pub fn botguard_report_lines(config: &ServerConfig) -> Vec<String> {
    let mut lines = vec![format!(
        "sabr player client: {} (used while botguard is enabled)",
        config.sabr_player_client()
    )];
    match config.botguard_config() {
        None => {
            lines.push("botguard: off (SABR stays on the IOS client, no PO tokens)".to_string())
        }
        Some(botguard) => {
            let client = extractor::BotguardClient::new(botguard);
            match client.version_blocking() {
                Ok(version) => match test_token(&client) {
                    Ok(()) => lines.push(format!("botguard: enabled, {version}, test token OK")),
                    Err(error) => lines.push(format!(
                        "botguard: configured but unusable: {version} runs but a test token \
                         failed: {error} (under systemd, MemoryDenyWriteExecute=true causes \
                         this; SABR falls back to the plain path)"
                    )),
                },
                Err(error) => lines.push(format!(
                    "botguard: configured but unusable: {error} (SABR falls back to the plain path)"
                )),
            }
        }
    }
    lines
}

/// One throwaway token through a small runtime of its own (`check-config`
/// runs before the server's runtime exists).
fn test_token(client: &extractor::BotguardClient) -> Result<(), String> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| error.to_string())?;
    runtime
        .block_on(client.self_test())
        .map_err(|error| first_line(&error.to_string()))
}

/// The first line of an error, at most 200 characters: a crashed binary's
/// stderr tail is a multi-line backtrace that helps nobody in a log.
pub fn first_line(text: &str) -> String {
    text.lines()
        .next()
        .unwrap_or_default()
        .chars()
        .take(200)
        .collect()
}

/// The usage string shown for a command line that does not parse.
fn usage() -> &'static str {
    "usage: renard [--config <PATH>] | renard --version | \
     renard [--config <PATH>] check-config | \
     renard [--config <PATH>] create-user <USERNAME> [--admin]"
}

/// Parse a full argv (program name first). The error is the usage string.
///
/// # Panics
/// Never in practice: the `expect`s only read arguments that the clap
/// definition above declares as required.
pub fn parse_args(args: &[String]) -> Result<Command, String> {
    let matches = clap::Command::new("renard")
        .about("A Piped-compatible YouTube frontend")
        .arg(
            clap::Arg::new("config")
                .long("config")
                .value_name("PATH")
                .value_parser(clap::value_parser!(PathBuf))
                .global(true)
                .num_args(1),
        )
        .arg(
            clap::Arg::new("version")
                .long("version")
                .action(ArgAction::SetTrue),
        )
        .subcommand(clap::Command::new("check-config").about(
            "Load and validate the config file; prints OK or the error and \
             exits 0 or 1 without touching the database or any port",
        ))
        .subcommand(
            clap::Command::new("create-user")
                .about("Create an account; the password is read from stdin")
                .arg(
                    clap::Arg::new("username")
                        .index(1)
                        .required(true)
                        .value_name("USERNAME"),
                )
                .arg(
                    clap::Arg::new("admin")
                        .long("admin")
                        .action(ArgAction::SetTrue),
                ),
        )
        .try_get_matches_from(args)
        .map_err(|_| usage().to_string())?;
    let config = matches.get_one::<PathBuf>("config").cloned();
    if matches.get_flag("version") {
        return Ok(Command::Version);
    }
    match matches.subcommand() {
        None => Ok(Command::Serve { config }),
        Some(("check-config", sub)) => {
            let config = sub.get_one::<PathBuf>("config").cloned().or(config);
            Ok(Command::CheckConfig { config })
        }
        Some(("create-user", sub)) => {
            // A global flag may land in either the top-level or the
            // subcommand matches depending on its position.
            let config = sub.get_one::<PathBuf>("config").cloned().or(config);
            Ok(Command::CreateUser {
                config,
                username: sub
                    .get_one::<String>("username")
                    .cloned()
                    .expect("clap enforces the required username"),
                admin: sub.get_one::<bool>("admin").copied().unwrap_or(false),
            })
        }
        Some(_) => unreachable!("only the check-config and create-user subcommands exist"),
    }
}

/// Read one line of password from stdin, stripping the trailing newline
/// (and `\r`). Errors on EOF or empty input. Prompts on stderr when stdin
/// is a terminal; the prompt does not suppress echo, so piping is the
/// recommended way to supply the password.
pub fn read_password_line(mut reader: impl BufRead) -> Result<String, String> {
    if std::io::stdin().is_terminal() {
        use std::io::Write;
        eprint!("Password: ");
        let _ = std::io::stderr().flush();
    }
    let mut line = String::new();
    reader
        .read_line(&mut line)
        .map_err(|_| "failed to read the password from stdin".to_string())?;
    let password = line.trim_end_matches(['\r', '\n']);
    if password.is_empty() {
        return Err("no password on stdin".to_string());
    }
    Ok(password.to_string())
}

/// Validate, hash and store a new account. Returns the created (lowercased)
/// username. Error strings are fixed and never contain the password or a
/// URL.
pub async fn create_user(
    db: &db::Db,
    username: &str,
    password: &str,
    admin: bool,
) -> Result<String, String> {
    let username = auth::validate_username(username).map_err(|err| err.to_string())?;
    auth::validate_password(password).map_err(|err| err.to_string())?;
    let name = username.to_lowercase();
    let secret = password.to_owned();
    let hash = tokio::task::spawn_blocking(move || auth::hash_password(&secret))
        .await
        .map_err(|_| "password hashing failed".to_string())
        .and_then(|result| result.map_err(|_| "password hashing failed".to_string()))?;
    match db.create_user(&name, &hash, admin).await {
        Ok(user) => Ok(user.username),
        Err(db::DbError::UsernameTaken) => Err("username already taken".to_string()),
        Err(_) => Err("database error".to_string()),
    }
}

#[cfg(test)]
#[path = "cli_tests.rs"]
mod tests;
