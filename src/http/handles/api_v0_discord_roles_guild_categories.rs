use std::sync::Arc;

use axum::{
    Json,
    extract::{Path, State},
};

use crate::services::discord_roles::discord_roles_service::{
    CategoryName, DiscordRolesServiceInfoProvider,
};

pub async fn api_v0_discord_roles_guild_categories(
    State(service): State<Arc<dyn DiscordRolesServiceInfoProvider + Send + Sync>>,
    Path(guild_name): Path<String>,
) -> Json<Vec<CategoryName>> {
    Json(service.guild_role_categories(&guild_name))
}
