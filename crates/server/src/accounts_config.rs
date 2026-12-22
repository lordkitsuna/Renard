//! The `[accounts]` section of the server config.

/// Account settings.
#[derive(Debug, Clone, PartialEq, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct AccountsConfig {
    /// Whether new accounts can be registered.
    pub registration_enabled: bool,
    /// The lifetime of login sessions, in days.
    pub session_ttl_days: u32,
    /// Whether every request must be signed in to a Renard account: a
    /// private instance (needs the database).
    pub login_required: bool,
}

impl Default for AccountsConfig {
    fn default() -> Self {
        Self {
            registration_enabled: false,
            session_ttl_days: 90,
            login_required: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server_config::ServerConfig;

    #[test]
    fn accounts_config_defaults() {
        let config: ServerConfig = toml::from_str("").expect("empty file parses");
        assert_eq!(
            config.accounts,
            AccountsConfig::default(),
            "all defaults apply"
        );
        assert!(
            !config.accounts.registration_enabled,
            "registration is off by default"
        );
        assert_eq!(
            config.accounts.session_ttl_days, 90,
            "session TTL defaults to 90 days"
        );
    }

    #[test]
    fn accounts_config_overrides_parse() {
        let config: ServerConfig =
            toml::from_str("[accounts]\nregistration_enabled = true\nsession_ttl_days = 30\n")
                .expect("parses");
        assert!(config.accounts.registration_enabled, "flag parses");
        assert_eq!(config.accounts.session_ttl_days, 30, "TTL parses");
    }

    #[test]
    fn unknown_accounts_key_is_an_error() {
        let result: Result<ServerConfig, _> = toml::from_str("[accounts]\nsession_ttl = 90\n");
        assert!(
            result.is_err(),
            "deny_unknown_fields rejects unknown accounts keys"
        );
    }

    #[test]
    fn login_required_is_off_by_default_and_needs_the_database() {
        let config: ServerConfig = toml::from_str("").expect("empty file parses");
        assert!(!config.accounts.login_required, "off by default");
        let without_db: ServerConfig =
            toml::from_str("[accounts]\nlogin_required = true\n").expect("parses");
        assert!(without_db.accounts.login_required, "flag parses");
        assert!(
            without_db.validate().is_err(),
            "login_required without a database is refused"
        );
        let with_db: ServerConfig = toml::from_str(
            "[db]\ndatabase_url = \"postgres://u:fakepass@host/db\"\n\
             [accounts]\nlogin_required = true\n",
        )
        .expect("parses");
        assert!(
            with_db.validate().is_ok(),
            "login_required with a database passes"
        );
    }
}
