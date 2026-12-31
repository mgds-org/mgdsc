use std::sync::Arc;

use axum::{
    Json,
    extract::{Path, State},
};
use serenity::model::guild::Role;

use crate::services::discord_roles::discord_roles_service::{
    CategoryName, DiscordRolesServiceInfoProvider,
};

/// `GET /api/v0/discord/roles/guilds`
///
/// Returns the names of all configured Discord guilds.
pub async fn api_v0_discord_roles_guilds(
    State(service): State<Arc<dyn DiscordRolesServiceInfoProvider + Send + Sync>>,
) -> Json<Vec<String>> {
    Json(service.guilds())
}

/// `GET /api/v0/discord/roles/guilds/{guild_name}/categories`
///
/// Returns the role categories of the specified Discord guild.
pub async fn api_v0_discord_roles_guild_categories(
    State(service): State<Arc<dyn DiscordRolesServiceInfoProvider + Send + Sync>>,
    Path(guild_name): Path<String>,
) -> Json<Vec<CategoryName>> {
    Json(service.guild_role_categories(&guild_name))
}

/// `GET /api/v0/discord/roles/guilds/{guild_name}/categories/{category_name}/roles`
///
/// Returns the Discord roles in the specified guild category.
pub async fn api_v0_discord_roles_guild_category_roles(
    State(service): State<Arc<dyn DiscordRolesServiceInfoProvider + Send + Sync>>,
    Path((guild_name, category_name)): Path<(String, String)>,
) -> Json<Arc<[Role]>> {
    Json(service.guild_role_categories_roles(&guild_name, &category_name))
}
