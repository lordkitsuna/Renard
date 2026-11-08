//! The `[db]` section of the server config.

/// Optional account-database settings.
#[derive(Clone, PartialEq, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct DbConfig {
    /// The database connection URL; unset means accounts are disabled.
    pub database_url: Option<String>,
    /// The maximum pool size.
    pub max_connections: u32,
}

impl Default for DbConfig {
    fn default() -> Self {
        Self {
            database_url: None,
            max_connections: 10,
        }
    }
}

/// Prints a redacted placeholder for the URL so that config dumps and
/// error output never contain credentials.
impl std::fmt::Debug for DbConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let database_url = if self.database_url.is_some() {
            "Some(\"<redacted>\")"
        } else {
            "None"
        };
        write!(
            f,
            "DbConfig {{ database_url: {database_url}, max_connections: {} }}",
            self.max_connections
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server_config::ServerConfig;

    const FAKE_URL: &str = "postgres://u:fakepass@host/db";

    #[test]
    fn db_config_defaults() {
        let config: ServerConfig = toml::from_str("").expect("empty file parses");
        assert_eq!(config.db, DbConfig::default(), "all defaults apply");
        assert_eq!(config.db.database_url, None, "no URL by default");
        assert_eq!(config.db.max_connections, 10, "pool size defaults to 10");
    }

    #[test]
    fn db_config_overrides_parse() {
        let text = format!("[db]\ndatabase_url = \"{FAKE_URL}\"\nmax_connections = 25\n");
        let config: ServerConfig = toml::from_str(&text).expect("parses");
        assert_eq!(config.db.database_url.as_deref(), Some(FAKE_URL));
        assert_eq!(config.db.max_connections, 25);
    }

    #[test]
    fn debug_redacts_database_url() {
        let text = format!("[db]\ndatabase_url = \"{FAKE_URL}\"\n");
        let config: ServerConfig = toml::from_str(&text).expect("parses");
        let rendered = format!("{config:?}");
        assert!(
            !rendered.contains("fakepass"),
            "Debug output never contains the URL password"
        );
        assert!(
            !rendered.contains("postgres://"),
            "Debug output never contains the URL scheme"
        );
    }
}
