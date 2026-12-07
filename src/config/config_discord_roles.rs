use std::collections::HashMap;
use std::fmt;

use mgdsl_discord_roles::DiscordRolesFilterMethod;
use serde::Deserialize;
use serenity::model::id::{GuildId, RoleId};

use crate::services::discord_roles::discord_roles_service::{CategoryName, GuildName, GuildRoles};

/// Settings for indexing Discord roles by guild and category.
#[derive(Clone, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ConfigDiscordRoles {
    pub bot_token: Option<String>,
    pub guilds: HashMap<GuildName, ConfigDiscordGuildRoles>,
    pub check_duration_in_seconds: u64,
}

impl fmt::Debug for ConfigDiscordRoles {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ConfigDiscordRoles")
            .field("bot_token", &self.bot_token.as_ref().map(|_| "[redacted]"))
            .field("guilds", &self.guilds)
            .finish()
    }
}

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ConfigDiscordGuildRoles {
    pub guild_id: GuildId,
    pub categories: HashMap<CategoryName, ConfigDiscordRolesFilter>,
}

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(
    tag = "method",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum ConfigDiscordRolesFilter {
    Prefix {
        prefix: String,
    },
    DivisiveRoles {
        start_role_id: RoleId,
        end_role_id: RoleId,
    },
}

impl From<ConfigDiscordRolesFilter> for DiscordRolesFilterMethod {
    fn from(config: ConfigDiscordRolesFilter) -> Self {
        match config {
            ConfigDiscordRolesFilter::Prefix { prefix } => Self::Prefix(prefix),
            ConfigDiscordRolesFilter::DivisiveRoles {
                start_role_id,
                end_role_id,
            } => Self::DivisiveRoles {
                start_role_id,
                end_role_id,
            },
        }
    }
}

impl From<ConfigDiscordRoles> for HashMap<GuildName, GuildRoles> {
    fn from(config: ConfigDiscordRoles) -> Self {
        config
            .guilds
            .into_iter()
            .map(|(name, guild)| {
                let categories = guild
                    .categories
                    .into_iter()
                    .map(|(category, filter)| (category, filter.into()))
                    .collect();
                (name, GuildRoles::new(guild.guild_id, categories))
            })
            .collect()
    }
}
