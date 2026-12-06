use std::sync::Arc;

use axum::{Json, extract::State};

use crate::services::discord_roles::discord_roles_service::DiscordRolesServiceInfoProvider;

pub async fn api_v0_discord_roles_guilds(
    State(service): State<Arc<dyn DiscordRolesServiceInfoProvider + Send + Sync>>,
) -> Json<Vec<String>> {
    Json(service.guilds())
}
