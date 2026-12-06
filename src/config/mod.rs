//! Application configuration.
//!
//! The module mirrors the Java config package of `pre-alpha-2026-11-09`:
//!
//! - [`ConfigLoader`] reads a YAML file from [`CONFIG_ENV`] or falls back to
//!   the config embedded into the binary;
//! - [`ConfigContext`] is the single object handed to the rest of the
//!   application;
//! - [`ConfigHttpInit`], [`ConfigResources`],
//!   [`ConfigMinecraftServersStatusChecker`] and [`ConfigDiscordRoles`]
//!   describe the corresponding YAML sections.
//!
//! Parsing rejects missing required fields and unknown fields.

#![allow(unused_imports)]

pub mod config_context;
pub mod config_discord_roles;
pub mod config_http_init;
pub mod config_loader;
pub mod config_minecraft_servers_status_checker;
pub mod config_resources;
pub mod error;

pub use config_context::ConfigContext;
pub use config_discord_roles::ConfigDiscordRoles;
pub use config_http_init::ConfigHttpInit;
pub use config_loader::{CONFIG_ENV, ConfigLoader, DEFAULT_CONFIG, DEFAULT_CONFIG_SOURCE};
pub use config_minecraft_servers_status_checker::{
    ConfigMinecraftServersStatusChecker, MinecraftServerToCheck,
};
pub use config_resources::ConfigResources;
pub use error::ConfigError;
