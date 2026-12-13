use std::sync::Arc;

use crate::http::error::ApiError;

use axum::{Json, extract::State};

use crate::services::shared_content::minecraft_worlds_service::MinecraftWorldsService;

/// `GET /api/v0/shared/minecraft/worlds/list`
///
/// Returns a JSON array with the slugs of all **published** Minecraft worlds.
/// The list is the cached snapshot built by [`MinecraftWorldsService`], so
/// unpublished worlds are never exposed to outside callers.
pub async fn api_v0_shared_minecraft_worlds_list(
    State(service): State<Arc<MinecraftWorldsService>>,
) -> Result<Json<Arc<Vec<String>>>, ApiError> {
    service
        .get_minecraft_worlds_public_list()
        .map(Json)
        .map_err(|_| ApiError::Internal)
}
