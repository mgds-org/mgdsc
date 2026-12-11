use std::sync::Arc;

use axum::{
    Json,
    extract::{Path, State},
};
use serenity::model::guild::Role;

use crate::services::discord_roles::discord_roles_service::DiscordRolesServiceInfoProvider;

pub async fn api_v0_discord_roles_guild_category_roles(
    State(service): State<Arc<dyn DiscordRolesServiceInfoProvider + Send + Sync>>,
    Path((guild_name, category_name)): Path<(String, String)>,
) -> Json<Arc<[Role]>> {
    Json(service.guild_role_categories_roles(&guild_name, &category_name))
}
