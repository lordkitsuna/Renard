//! The `rustpiped` binary: config, wiring, startup.

use std::fs;
use std::os::unix::fs::FileTypeExt;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use clap::Parser;
use tokio::signal::unix::{SignalKind, signal};

use extractor::CacheConfig;
use extractor::CachedExtractor;
use extractor::ExtractError;
use extractor::RateLimitConfig;
use extractor::RateLimitedExtractor;
use extractor::RustyPipeExtractor;
use relay::RelayConfig;
use server::app::app;
use server::listen_addr::ListenAddr;
use server::server_config::ServerConfig;

/// The `rustpiped` binary: config, wiring, startup.
#[derive(Debug, Parser)]
struct Cli {
    /// The path of the TOML config file.
    #[arg(long)]
    config: Option<PathBuf>,
}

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
    #[error("failed to serve: {source}")]
    Serve {
        #[source]
        source: std::io::Error,
    },
}

#[tokio::main]
async fn main() {
    let cli = Cli::parse();
    let config = match ServerConfig::load(cli.config.as_deref()) {
        Ok(config) => config,
        Err(err) => {
            eprintln!("rustpiped: {err}");
            std::process::exit(2);
        }
    };
    if let Err(err) = run(config).await {
        eprintln!("rustpiped: {err}");
        std::process::exit(1);
    }
}

async fn run(config: ServerConfig) -> Result<(), ServerError> {
    let storage_dir = Path::new(&config.data_dir).join("rustypipe");
    fs::create_dir_all(&storage_dir).map_err(|source| ServerError::CreateDataDir {
        path: storage_dir.clone(),
        source,
    })?;
    let inner = RustyPipeExtractor::new(&storage_dir)
        .map_err(|source| ServerError::Extractor { source })?;
    let rate_limited = RateLimitedExtractor::new(inner, RateLimitConfig::default());
    let extractor = CachedExtractor::new(rate_limited, CacheConfig::default());
    let router = app(
        &config,
        reqwest::Client::new(),
        extractor,
        RelayConfig::default(),
    );
    match config.listen {
        ListenAddr::Tcp(addr) => {
            let listener = tokio::net::TcpListener::bind(addr)
                .await
                .map_err(|source| ServerError::Bind {
                    listen: ListenAddr::Tcp(addr),
                    source,
                })?;
            eprintln!("rustpiped listening on {addr}");
            axum::serve(listener, router)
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
            eprintln!("rustpiped listening on {}", path.display());
            axum::serve(listener, router)
                .with_graceful_shutdown(shutdown_signal())
                .await
                .map_err(|source| ServerError::Serve { source })?;
            if let Err(err) = fs::remove_file(&path) {
                eprintln!(
                    "rustpiped: failed to remove socket {}: {err}",
                    path.display()
                );
            }
        }
    }
    Ok(())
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
                eprintln!("rustpiped: failed to wait for Ctrl-C: {err}");
            } else {
                eprintln!("rustpiped shutting down (SIGINT)");
            }
        }
        Some(()) = terminate.recv() => {
            eprintln!("rustpiped shutting down (SIGTERM)");
        }
    }
}
