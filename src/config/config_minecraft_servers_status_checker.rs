use serde::Deserialize;

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct MinecraftServerToCheck {
    pub host: String,
    pub port: u16,
}

/// Settings for periodically checking configured Minecraft servers.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ConfigMinecraftServersStatusChecker {
    pub check_duration_in_second: u64,
    pub minecraft_server_to_check: Vec<MinecraftServerToCheck>,
}
