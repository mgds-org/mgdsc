use std::sync::Arc;

use axum::{
    Json,
    extract::{Path, State},
};
use serenity::model::guild::Role;

use crate::services::discord_roles::discord_roles_service::{
    CategoryName, DiscordRolesServiceInfoProvider,
};

pub async fn api_v0_discord_roles_guilds(
    State(service): State<Arc<dyn DiscordRolesServiceInfoProvider + Send + Sync>>,
) -> Json<Vec<String>> {
    Json(service.guilds())
}

pub async fn api_v0_discord_roles_guild_categories(
    State(service): State<Arc<dyn DiscordRolesServiceInfoProvider + Send + Sync>>,
    Path(guild_name): Path<String>,
) -> Json<Vec<CategoryName>> {
    Json(service.guild_role_categories(&guild_name))
}

pub async fn api_v0_discord_roles_guild_category_roles(
    State(service): State<Arc<dyn DiscordRolesServiceInfoProvider + Send + Sync>>,
    Path((guild_name, category_name)): Path<(String, String)>,
) -> Json<Arc<[Role]>> {
    Json(service.guild_role_categories_roles(&guild_name, &category_name))
}
