use std::fs;
use std::path::{Path, PathBuf};

use tracing::info;

use super::config_context::ConfigContext;
use super::error::ConfigError;

/// Source label used for the config embedded at build time.
pub const DEFAULT_CONFIG_SOURCE: &str = "embedded:config/config.default.yaml";

/// Fallback config embedded into the binary at build time.
///
/// Mirrors the classpath resource `config/config.default.yaml` of the Java
/// implementation.
pub const DEFAULT_CONFIG: &str = include_str!("config.default.yaml");

/// Reads, validates and assembles the application configuration.
///
/// The loader resolves a YAML file in two steps:
///
/// 1. If a path is given (normally from [`CONFIG_ENV`]) and the file exists, it
///    is read from disk.
/// 2. Otherwise the embedded [`DEFAULT_CONFIG`] is used.
///
/// Deserialization rejects missing required fields and unknown fields, so a
/// typo cannot silently fall back to a default port or root. A file that exists
/// but cannot be read is an error, not a fallback.
///
/// # Example
///
/// ```ignore
/// let config = ConfigLoader::new().load_from_env()?;
/// ```
#[derive(Debug, Default, Clone, Copy)]
pub struct ConfigLoader;

impl ConfigLoader {
    /// Creates a loader.
    pub fn new() -> Self {
        Self
    }

    /// Loads the config from `path`, falling back to the embedded default when
    /// no path is given or the file does not exist.
    ///
    /// A path that exists but cannot be read or parsed is an error.
    pub fn load(&self, path: Option<&PathBuf>) -> Result<ConfigContext, ConfigError> {
        let Some(path) = path else {
            info!("No config file specified, using the embedded default config");
            return self.load_default();
        };

        match fs::read_to_string(path) {
            Ok(yaml) => self.parse(&yaml, &path.display().to_string()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                info!(
                    "Config file {} does not exist, using the embedded default config",
                    path.display()
                );
                self.load_default()
            }
            Err(error) => Err(ConfigError::Io {
                path: path.display().to_string(),
                message: error.to_string(),
            }),
        }
    }

    /// Loads the fallback config embedded into the binary.
    pub fn load_default(&self) -> Result<ConfigContext, ConfigError> {
        self.parse(DEFAULT_CONFIG, DEFAULT_CONFIG_SOURCE)
    }

    fn parse(&self, yaml: &str, source: &str) -> Result<ConfigContext, ConfigError> {
        let config: ConfigContext =
            serde_yaml::from_str(yaml).map_err(|error| ConfigError::Parse {
                source: source.to_owned(),
                message: error.to_string(),
            })?;
        config.http.validate(source)?;
        Ok(config)
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use mgdsl_discord_roles::DiscordRolesFilterMethod;
    use serenity::model::id::{GuildId, RoleId};

    use super::{ConfigLoader, DEFAULT_CONFIG, DEFAULT_CONFIG_SOURCE};
    use crate::config::error::ConfigError;

    fn parse(yaml: &str) -> Result<super::ConfigContext, ConfigError> {
        ConfigLoader::new().parse(yaml, "test")
    }

    #[test]
    fn default_config_has_the_java_values() {
        let config = ConfigLoader::new().load_default().unwrap();

        assert_eq!(config.http.port, 8080);
        assert_eq!(config.resources.content_base_path, "data/content/");
        assert_eq!(config.resources.shared_base_path, "data/shared/");
        assert_eq!(config.resources.examples_base_path, "data/examples/");
        assert_eq!(config.minecraft_servers.check_duration_in_seconds, 30);
        assert!(config.discord_roles.guilds.is_empty());
        assert!(config.discord_roles.bot_token.is_none());
    }

    #[test]
    fn parses_discord_guilds_and_converts_both_category_filters() {
        let base = DEFAULT_CONFIG.split_once("discord_roles:").unwrap().0;
        let config = parse(&format!(
            "{base}discord_roles:
  checkDurationInSeconds: 120
  botToken: 'test-token'
  guilds:
    mgds:
      guildId: '123'
      categories:
        games:
          method: prefix
          prefix: 'Game: '
        regions:
          method: divisiveRoles
          startRoleId: 456
          endRoleId: '789'
"
        ))
        .unwrap();

        assert_eq!(
            config.discord_roles.bot_token.as_deref(),
            Some("test-token")
        );
        assert!(!format!("{config:?}").contains("test-token"));

        let guild = &config.discord_roles.guilds["mgds"];
        assert_eq!(guild.guild_id, GuildId::new(123));
        assert!(matches!(
            DiscordRolesFilterMethod::from(guild.categories["games"].clone()),
            DiscordRolesFilterMethod::Prefix(prefix) if prefix == "Game: "
        ));
        assert!(matches!(
            DiscordRolesFilterMethod::from(guild.categories["regions"].clone()),
            DiscordRolesFilterMethod::DivisiveRoles { start_role_id, end_role_id }
                if start_role_id == RoleId::new(456) && end_role_id == RoleId::new(789)
        ));

        let guilds = std::collections::HashMap::from(config.discord_roles);
        assert!(guilds.contains_key("mgds"));
    }

    #[test]
    fn rejects_unknown_discord_filter_fields_and_invalid_ids() {
        let base = DEFAULT_CONFIG.split_once("discord_roles:").unwrap().0;
        for (guild_id, extra, expected) in [
            ("123", "\n          typo: true", "unknown field"),
            ("0", "", "invalid value"),
        ] {
            let error = parse(&format!(
                "{base}discord_roles:
  guilds:
    mgds:
      guildId: {guild_id}
      categories:
        games:
          method: prefix
          prefix: 'Game: '{extra}
"
            ))
            .unwrap_err();
            assert!(matches!(error, ConfigError::Parse { .. }));
            assert!(error.to_string().contains(expected), "{error}");
        }
    }

    #[test]
    fn embedded_default_is_not_empty() {
        assert!(!DEFAULT_CONFIG.trim().is_empty());
        assert!(
            ConfigLoader::new()
                .parse(DEFAULT_CONFIG, DEFAULT_CONFIG_SOURCE)
                .is_ok()
        );
    }

    #[test]
    fn missing_http_section_is_an_error() {
        let error = parse(
            r#"
resources:
  maxCacheableSize: 1
  contentBasePath: "c/"
  sharedBasePath: "h/"
  examplesBasePath: "e/"
minecraftServers:
  checkDurationInSeconds: 20
"#,
        )
        .unwrap_err();

        assert!(matches!(error, ConfigError::Parse { .. }));
        assert!(error.to_string().contains("missing field `http`"));
    }

    #[test]
    fn missing_resources_section_is_an_error() {
        let error = parse("http:\n  port: 8080\nminecraftServers:\n  checkDurationInSeconds: 20\n")
            .unwrap_err();
        assert!(matches!(error, ConfigError::Parse { .. }));
        assert!(error.to_string().contains("missing field `resources`"));
    }

    #[test]
    fn missing_minecraft_servers_section_is_an_error() {
        let error = parse(
            r#"
http:
  port: 8080
resources:
  maxCacheableSize: 1
  contentBasePath: "c/"
  sharedBasePath: "h/"
  examplesBasePath: "e/"
"#,
        )
        .unwrap_err();

        assert!(matches!(error, ConfigError::Parse { .. }));
        assert!(
            error
                .to_string()
                .contains("missing field `minecraftServers`")
        );
    }

    #[test]
    fn unknown_fields_are_rejected() {
        let error = parse(
            r#"
http:
  port: 8080
  host: "0.0.0.0"
resources:
  maxCacheableSize: 1
  contentBasePath: "c/"
  sharedBasePath: "h/"
  examplesBasePath: "e/"
minecraftServers:
  checkDurationInSeconds: 20
"#,
        )
        .unwrap_err();

        assert!(matches!(error, ConfigError::Parse { .. }));
        assert!(error.to_string().contains("unknown field"));
    }

    #[test]
    fn port_zero_is_out_of_range() {
        let error = parse(
            r#"
http:
  port: 0
resources:
  maxCacheableSize: 1
  contentBasePath: "c/"
  sharedBasePath: "h/"
  examplesBasePath: "e/"
minecraftServers:
  checkDurationInSeconds: 20
"#,
        )
        .unwrap_err();

        assert_eq!(
            error,
            ConfigError::PortOutOfRange {
                port: 0,
                source: "test".to_owned()
            }
        );
    }

    #[test]
    fn port_above_u16_is_rejected() {
        let error = parse(
            r#"
http:
  port: 70000
resources:
  maxCacheableSize: 1
  contentBasePath: "c/"
  sharedBasePath: "h/"
  examplesBasePath: "e/"
minecraftServers:
  checkDurationInSeconds: 20
"#,
        )
        .unwrap_err();

        assert!(matches!(error, ConfigError::Parse { .. }));
    }

    #[test]
    fn negative_cache_size_is_rejected() {
        let error = parse(
            r#"
http:
  port: 8080
resources:
  maxCacheableSize: -1
  contentBasePath: "c/"
  sharedBasePath: "h/"
  examplesBasePath: "e/"
minecraftServers:
  checkDurationInSeconds: 20
"#,
        )
        .unwrap_err();

        assert!(matches!(error, ConfigError::Parse { .. }));
    }

    #[test]
    fn missing_file_falls_back_to_default() {
        let path = PathBuf::from("target/config-loader-does-not-exist.yaml");
        let config = ConfigLoader::new().load(Some(&path)).unwrap();
        assert_eq!(config.http.port, 8080);
    }

    #[test]
    fn a_directory_as_config_is_an_io_error() {
        let path = std::env::temp_dir();
        let error = ConfigLoader::new().load(Some(&path)).unwrap_err();
        assert!(
            matches!(error, ConfigError::Io { path: source, .. } if source == path.display().to_string())
        );
    }

    #[test]
    fn a_file_on_disk_overrides_the_default() {
        let path = PathBuf::from("target/config-loader-override.yaml");
        std::fs::write(
            &path,
            r#"
http:
  port: 9090
resources:
  maxCacheableSize: 42
  contentBasePath: "/srv/content/"
  sharedBasePath: "/srv/shared/"
  examplesBasePath: "/srv/examples/"
minecraftServers:
  checkDurationInSeconds: 20
"#,
        )
        .unwrap();

        let config = ConfigLoader::new().load(Some(&path)).unwrap();
        let _ = std::fs::remove_file(&path);

        assert_eq!(config.http.port, 9090);
        assert!(config.discord_roles.guilds.is_empty());
        assert_eq!(config.minecraft_servers.check_duration_in_seconds, 20);
    }
}
