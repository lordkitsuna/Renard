//! The listen address from the config file.

use std::fmt;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::str::FromStr;

/// The address the server listens on: a TCP socket address, or a Unix
/// socket path (config value `unix:/path`).
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(try_from = "String")]
pub enum ListenAddr {
    Tcp(SocketAddr),
    Unix(PathBuf),
}

impl Default for ListenAddr {
    fn default() -> Self {
        ListenAddr::Tcp(SocketAddr::from(([127, 0, 0, 1], 8080)))
    }
}

/// Error returned when a listen address cannot be parsed.
#[derive(Debug, thiserror::Error)]
#[error("invalid listen address {0:?}: expected `host:port` or `unix:/path`")]
pub struct InvalidListenAddr(String);

impl TryFrom<String> for ListenAddr {
    type Error = InvalidListenAddr;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        ListenAddr::from_str(&value)
    }
}

impl FromStr for ListenAddr {
    type Err = InvalidListenAddr;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        if let Some(path) = value.strip_prefix("unix:") {
            if path.is_empty() {
                return Err(InvalidListenAddr(value.to_string()));
            }
            return Ok(ListenAddr::Unix(PathBuf::from(path)));
        }
        let addr: SocketAddr = value
            .parse()
            .map_err(|_| InvalidListenAddr(value.to_string()))?;
        Ok(ListenAddr::Tcp(addr))
    }
}

impl fmt::Display for ListenAddr {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            ListenAddr::Tcp(addr) => write!(f, "{addr}"),
            ListenAddr::Unix(path) => write!(f, "unix:{}", path.display()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_tcp_addresses() {
        let parsed: ListenAddr = "127.0.0.1:8080".parse().expect("parses");
        assert_eq!(
            parsed,
            ListenAddr::Tcp(SocketAddr::from(([127, 0, 0, 1], 8080))),
            "IPv4 address parses"
        );
        let parsed: ListenAddr = "[::1]:8080".parse().expect("parses");
        assert_eq!(
            parsed,
            ListenAddr::Tcp(SocketAddr::from(([0, 0, 0, 0, 0, 0, 0, 1], 8080))),
            "IPv6 address parses"
        );
    }

    #[test]
    fn parses_unix_socket_paths() {
        let parsed: ListenAddr = "unix:/run/rustpiped/rustpiped.sock"
            .parse()
            .expect("parses");
        assert_eq!(
            parsed,
            ListenAddr::Unix(PathBuf::from("/run/rustpiped/rustpiped.sock")),
            "unix: prefix yields the path"
        );
    }

    #[test]
    fn rejects_invalid_addresses() {
        assert!(
            "unix:".parse::<ListenAddr>().is_err(),
            "unix: without a path is rejected"
        );
        assert!(
            "localhost".parse::<ListenAddr>().is_err(),
            "a bare hostname is rejected"
        );
    }

    #[test]
    fn display_round_trips() {
        let parsed: ListenAddr = "unix:/run/rustpiped/rustpiped.sock"
            .parse()
            .expect("parses");
        assert_eq!(
            parsed
                .to_string()
                .parse::<ListenAddr>()
                .expect("round-trips"),
            parsed,
            "Display output parses back to the same value"
        );
    }
}
