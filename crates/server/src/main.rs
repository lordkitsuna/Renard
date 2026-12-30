//! The `renard` binary: config, wiring, startup.

use std::fs;
use std::net::SocketAddr;
use std::os::unix::fs::FileTypeExt;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use axum::Extension;
use tokio::signal::unix::{SignalKind, signal};

use extractor::CachedExtractor;
use extractor::ExtractError;
use extractor::RateLimitedExtractor;
use extractor::RustyPipeExtractor;
use server::app::app_with_database;
use server::cli;
use server::db_config::DbConfig;
use server::listen_addr::ListenAddr;
use server::logging;
use server::persistent_cache::PersistentCache;
use server::server_config::ServerConfig;

/// Error starting or serving.
#[derive(Debug, thiserror::Error)]
enum ServerError {
    #[error("failed to bind {listen}: {source}")]
    Bind {
        listen: ListenAddr,
        #[source]
        source: std::io::Error,
    },
    #[error("{path:?}: path exists and is not a Unix socket")]
    NotASocket { path: PathBuf },
    #[error("failed to remove stale socket {path:?}: {source}")]
    RemoveStaleSocket {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("failed to stat socket {path:?}: {source}")]
    StatSocket {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("failed to set socket permissions: {source}")]
    SetPermissions {
        #[source]
        source: std::io::Error,
    },
    #[error("failed to create data directory {path:?}: {source}")]
    CreateDataDir {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("failed to initialize the extractor: {source}")]
    Extractor {
        #[source]
        source: ExtractError,
    },
    #[error("failed to open the database: {message}")]
    Database { message: String },
    #[error("failed to serve: {source}")]
    Serve {
        #[source]
        source: std::io::Error,
    },
}

/// Worker thread stack size: debug builds of the vendored extractor
/// produce very deep poll chains, so workers get 8 MiB instead of tokio's
/// 2 MiB default.
const WORKER_STACK_SIZE: usize = 8 * 1024 * 1024;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let command = match cli::parse_args(&args) {
        Ok(command) => command,
        Err(message) => {
            eprintln!("renard: {message}");
            std::process::exit(2);
        }
    };
    // `--version` and `check-config` answer from the command line alone: no
    // runtime, no database connection, no bound port, and no logging setup.
    match &command {
        cli::Command::Version => {
            println!("{}", cli::version_line());
            return;
        }
        cli::Command::CheckConfig { config } => {
            match cli::check_config(config.as_deref()) {
                Ok(config) => {
                    println!("renard: config OK");
                    for warning in config.secret_warnings() {
                        println!("renard: warning: {warning}");
                    }
                    for line in cli::botguard_report_lines(&config) {
                        println!("renard: {line}");
                    }
                }
                Err(err) => {
                    eprintln!("renard: {err}");
                    std::process::exit(1);
                }
            }
            return;
        }
        cli::Command::Serve { .. } | cli::Command::CreateUser { .. } => {}
    }
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .thread_stack_size(WORKER_STACK_SIZE)
        .build()
        .expect("tokio runtime build failed");
    runtime.block_on(main_inner(command));
}

async fn main_inner(command: cli::Command) {
    match command {
        cli::Command::Version | cli::Command::CheckConfig { .. } => {
            unreachable!("main() answers --version and check-config before the runtime starts")
        }
        _ => {}
    }
    let config = match ServerConfig::load(command.config_path().map(|p| p.as_path())) {
        Ok(config) => config,
        Err(err) => {
            eprintln!("renard: {err}");
            std::process::exit(2);
        }
    };
    server::logging::init(server::logging::resolve_level(
        &config.log_level,
        std::env::var("RUST_LOG").ok().as_deref(),
    ));
    for warning in config.secret_warnings() {
        server::logging::warn(&warning);
    }
    match command {
        cli::Command::Serve { .. } => {
            if let Err(err) = run(config).await {
                eprintln!("renard: {err}");
                std::process::exit(1);
            }
        }
        cli::Command::CreateUser {
            username, admin, ..
        } => {
            if let Err(err) = create_user_command(&config, &username, admin).await {
                eprintln!("renard: {err}");
                std::process::exit(1);
            }
        }
        cli::Command::Version | cli::Command::CheckConfig { .. } => {
            unreachable!("main() answers --version and check-config before the runtime starts")
        }
    }
}

/// Runs the `create-user` subcommand: connects the database, reads the
/// password from stdin, stores the account, and prints one line naming the
/// created user. Never prints the password, a hash, or a URL.
async fn create_user_command(
    config: &ServerConfig,
    username: &str,
    admin: bool,
) -> Result<(), String> {
    let Some(db) = connect_db(&config.db).await? else {
        return Err("create-user needs a [db] database_url in the config".to_string());
    };
    let password = cli::read_password_line(std::io::BufReader::new(std::io::stdin()))?;
    let created = cli::create_user(&db, username, &password, admin).await?;
    println!("created user {created}");
    Ok(())
}

async fn run(config: ServerConfig) -> Result<(), ServerError> {
    let storage_dir = Path::new(&config.data_dir).join("rustypipe");
    fs::create_dir_all(&storage_dir).map_err(|source| ServerError::CreateDataDir {
        path: storage_dir.clone(),
        source,
    })?;
    let database = connect_db(&config.db)
        .await
        .map_err(|message| ServerError::Database { message })?;
    if database.is_some() {
        logging::info("renard database ready");
    } else {
        logging::info("renard accounts disabled (no database configured)");
    }
    if let Some(db) = database.as_ref() {
        server::cache_sweep::spawn_cache_sweep(db.clone());
    }
    let inner = build_extractor(&config, &storage_dir).await?;
    let rate_limited = RateLimitedExtractor::new(inner, config.rate_limit.to_rate_config());
    let extractor = std::sync::Arc::new(match database.clone() {
        Some(db) => CachedExtractor::new(rate_limited, config.cache.to_cache_config())
            .with_persistent(std::sync::Arc::new(PersistentCache::new(db.clone())))
            .with_playability_recorder(std::sync::Arc::new(api::ItemFlagsRecorder::new(db))),
        None => CachedExtractor::new(rate_limited, config.cache.to_cache_config()),
    });
    let feed_db = database.clone();
    let check_db = database.clone().filter(|_| config.feed.check_new_items);
    let live_db = database.clone();
    let router = app_with_database(
        &config,
        std::sync::Arc::clone(&extractor),
        config.relay.to_relay_config(),
        database,
    );
    if config.youtube.keeper.chromium.is_some() {
        if feed_db.is_some() {
            let mode = if config.youtube.keeper.xvfb.is_some() {
                "Chromium on its own Xvfb display"
            } else {
                "headless Chromium"
            };
            logging::info(&format!(
                "session keeper enabled: {mode} keeps saved YouTube sessions renewed"
            ));
        } else {
            logging::warn("[youtube.keeper] needs the account database; it stays off");
        }
    }
    // The proxy builds its own client (with the allowlist redirect
    // policy); this general one only feeds the RSS refresh loop.
    let client = relay::base_client();
    if let Some(db) = feed_db {
        let _refresher = server::feed_refresh_loop::spawn_feed_refresh(
            db,
            std::sync::Arc::clone(&extractor),
            client,
            server::feed_rss::RSS_BASE_URL.to_string(),
        );
    }
    if let Some(db) = check_db {
        let _checker = server::flag_check_loop::spawn_flag_check(
            db,
            std::sync::Arc::clone(&extractor),
            config.feed.check_rate_per_hour,
        );
    }
    if let Some(db) = live_db {
        let _poller = server::twitch_live_loop::spawn_twitch_live_loop(
            db,
            api::TwitchSource::web(),
            std::time::Duration::from_secs(server::twitch_live_loop::TWITCH_LIVE_TICK_SECS),
        );
    }
    match config.listen {
        ListenAddr::Tcp(addr) => {
            let listener = tokio::net::TcpListener::bind(addr)
                .await
                .map_err(|source| ServerError::Bind {
                    listen: ListenAddr::Tcp(addr),
                    source,
                })?;
            logging::info(&format!("renard listening on {addr}"));
            axum::serve(
                listener,
                router.into_make_service_with_connect_info::<SocketAddr>(),
            )
            .with_graceful_shutdown(shutdown_signal())
            .await
            .map_err(|source| ServerError::Serve { source })?;
        }
        ListenAddr::Unix(path) => {
            remove_stale_socket(&path)?;
            let listener =
                tokio::net::UnixListener::bind(&path).map_err(|source| ServerError::Bind {
                    listen: ListenAddr::Unix(path.clone()),
                    source,
                })?;
            fs::set_permissions(&path, fs::Permissions::from_mode(config.socket_mode))
                .map_err(|source| ServerError::SetPermissions { source })?;
            logging::info(&format!("renard listening on {}", path.display()));
            // A unix-socket connection has no connect info of its own; the
            // marker tells the api's client-address rule
            // (`api::client_addr`) that a local proxy is in front, so its
            // forwarded headers count.
            let router = router.layer(Extension(api::client_addr::UnixPeer));
            axum::serve(listener, router)
                .with_graceful_shutdown(shutdown_signal())
                .await
                .map_err(|source| ServerError::Serve { source })?;
            if let Err(err) = fs::remove_file(&path) {
                eprintln!("renard: failed to remove socket {}: {err}", path.display());
            }
        }
    }
    Ok(())
}

/// Added to a failed test token: the usual cause.
const BOTGUARD_TOKEN_HINT: &str = "botguard ran but could not make a token; under systemd, \
     MemoryDenyWriteExecute=true causes this (docs/INSTALL.md, Botguard)";

/// Builds the inner extractor. With `[youtube.botguard] bin` configured
/// the sidecar is probed first (hard timeout, typed errors): a usable one
/// is reported once at startup (version only, never tokens), and an
/// unusable one degrades to today's botguard-less behaviour with a single
/// warning instead of failing the start.
async fn build_extractor(
    config: &ServerConfig,
    storage_dir: &Path,
) -> Result<RustyPipeExtractor, ServerError> {
    let botguard = match config.botguard_config() {
        None => {
            if config.attestor().is_some() {
                logging::warn("attestor configured without [youtube.botguard]; it stays off");
            }
            return RustyPipeExtractor::new(storage_dir)
                .map_err(|source| ServerError::Extractor { source });
        }
        Some(botguard) => botguard,
    };
    let kind = config.sabr_player_client();
    let client = extractor::BotguardClient::new(botguard.clone());
    let checked = match client.version().await {
        Ok(version) => client.self_test().await.map(|()| version).map_err(|error| {
            format!(
                "{} ({BOTGUARD_TOKEN_HINT})",
                cli::first_line(&error.to_string())
            )
        }),
        Err(error) => Err(error.to_string()),
    };
    match checked {
        Ok(version) => {
            logging::info(&format!(
                "botguard enabled: {version} (sabr player client {kind})"
            ));
            let extractor = RustyPipeExtractor::with_botguard(storage_dir, botguard, kind)
                .map_err(|source| ServerError::Extractor { source })?;
            Ok(match config.attestor() {
                Some(attestor) => {
                    let mode = if config.youtube.attestor.xvfb.is_some() {
                        "Chromium on Xvfb"
                    } else {
                        "headless Chromium (unreliable: set [youtube.attestor] xvfb)"
                    };
                    logging::info(&format!(
                        "attestor enabled: {mode} attests the visitor every 15 minutes \
                         while guests use SABR"
                    ));
                    if std::process::id() == 1 {
                        logging::warn(
                            "attestor: renard runs as process 1 (systemd PrivatePIDs=yes, \
                             or a container without an init), so Chromium's detached \
                             helper processes are never reaped; set PrivatePIDs=no or run \
                             with an init (e.g. docker --init)",
                        );
                    }
                    attestor.spawn_refresh(attestor_report());
                    extractor.with_attestor(attestor)
                }
                None => extractor,
            })
        }
        Err(error) => {
            logging::warn(&format!(
                "botguard configured but unusable: {error}; \
                 SABR stays on the no-token path"
            ));
            if config.youtube.attestor.chromium.is_some() {
                logging::warn("attestor needs a usable botguard; it stays off");
            }
            RustyPipeExtractor::new(storage_dir).map_err(|source| ServerError::Extractor { source })
        }
    }
}

/// Logs the attestor's results: every failure, and a success only when it
/// is the first or follows a failure (a refresh every 15 minutes would
/// otherwise fill the journal).
fn attestor_report() -> impl Fn(&Result<(), extractor::AttestError>) + Send + 'static {
    let last_ok = std::sync::atomic::AtomicBool::new(false);
    move |result| match result {
        Ok(()) => {
            if !last_ok.swap(true, std::sync::atomic::Ordering::Relaxed) {
                logging::info("attestor: visitor attested; web-client SABR is trusted");
            }
        }
        Err(error) => {
            last_ok.store(false, std::sync::atomic::Ordering::Relaxed);
            logging::warn(&format!(
                "attestor: {error}; web-client SABR may fall back to plain links"
            ));
        }
    }
}

/// Opens and migrates the account database when a URL is configured. The
/// error messages are fixed and never include the connection URL.
async fn connect_db(config: &DbConfig) -> Result<Option<db::Db>, String> {
    let Some(url) = config.database_url.as_deref() else {
        return Ok(None);
    };
    let db = db::Db::connect(url, config.max_connections)
        .await
        .map_err(|_| "database connection failed".to_string())?;
    db.migrate()
        .await
        .map_err(|_| "database migration failed".to_string())?;
    Ok(Some(db))
}

/// Removes a stale Unix socket file; refuses to touch any other file type.
fn remove_stale_socket(path: &Path) -> Result<(), ServerError> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.file_type().is_socket() => {
            fs::remove_file(path).map_err(|source| ServerError::RemoveStaleSocket {
                path: path.to_path_buf(),
                source,
            })?;
        }
        Ok(_) => {
            return Err(ServerError::NotASocket {
                path: path.to_path_buf(),
            });
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
        Err(err) => {
            return Err(ServerError::StatSocket {
                path: path.to_path_buf(),
                source: err,
            });
        }
    }
    Ok(())
}

/// Awaits Ctrl-C (SIGINT) or SIGTERM and prints which one fired.
async fn shutdown_signal() {
    let mut terminate =
        signal(SignalKind::terminate()).expect("SIGTERM is supported on this platform");
    tokio::select! {
        ctrl_c = tokio::signal::ctrl_c() => {
            if let Err(err) = ctrl_c {
                eprintln!("renard: failed to wait for Ctrl-C: {err}");
                // Returning here would shut the server down at once; only
                // SIGTERM can stop it now.
                terminate.recv().await;
                logging::info("renard shutting down (SIGTERM)");
            } else {
                logging::info("renard shutting down (SIGINT)");
            }
        }
        Some(()) = terminate.recv() => {
            logging::info("renard shutting down (SIGTERM)");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn no_url_yields_no_database() {
        let db = connect_db(&DbConfig::default())
            .await
            .expect("no URL is not an error");
        assert!(db.is_none(), "no database without a configured URL");
    }
}
