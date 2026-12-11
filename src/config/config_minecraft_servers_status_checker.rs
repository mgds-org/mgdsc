use std::collections::HashSet;

use serde::Deserialize;

use super::error::ConfigError;

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct MinecraftServerToCheck {
    pub slug: String,
    pub host: String,
    pub port: u16,
    #[serde(rename = "mustWork", alias = "must_work")]
    pub must_work: bool,
}

/// Settings for periodically checking configured Minecraft servers.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ConfigMinecraftServersStatusChecker {
    pub check_duration_in_seconds: u64,
    pub minecraft_server_to_check: Vec<MinecraftServerToCheck>,
}

impl ConfigMinecraftServersStatusChecker {
    pub(super) fn validate(&self, source: &str) -> Result<(), ConfigError> {
        let mut slugs = HashSet::new();
        for (index, server) in self.minecraft_server_to_check.iter().enumerate() {
            let slug = &server.slug;
            let problem = if slug.is_empty()
                || matches!(slug.as_str(), "." | "..")
                || slug.chars().any(|c| {
                    c.is_whitespace() || c.is_control() || matches!(c, '/' | '\\' | '%' | '?' | '#')
                }) {
                "slug must be a nonempty URL path segment"
            } else if !slugs.insert(slug) {
                "duplicate slug"
            } else if server.host.is_empty()
                || server.host.chars().any(|c| {
                    c.is_whitespace() || c.is_control() || matches!(c, '/' | '\\' | '?' | '#')
                })
            {
                "host must be a hostname or IP address without whitespace"
            } else if server.port == 0 {
                "port must be in 1..=65535"
            } else {
                continue;
            };
            return Err(ConfigError::InvalidMinecraftServer {
                source: source.to_owned(),
                index,
                slug: slug.clone(),
                problem,
            });
        }
        Ok(())
    }
}
