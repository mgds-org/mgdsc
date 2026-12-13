use std::sync::Arc;

use axum::{
    Json,
    extract::{Path, State},
};

use crate::http::error::ApiError;
use crate::services::shared_content::minecraft_worlds_service::MinecraftWorldsService;

/// `GET /api/v0/shared/minecraft/worlds/{slug}/yaml`
///
/// Returns the public metadata of a published map, or `404 Not Found` when the
/// world does not exist or is not published.
pub async fn api_v0_shared_minecraft_worlds_yaml(
    State(service): State<Arc<MinecraftWorldsService>>,
    Path(slug): Path<String>,
) -> Result<
    Json<Arc<crate::domain::http::api_v0_shared_minecraft_worlds_yaml_res::ApiV0SharedMinecraftWorldsYamlRes>>,
    ApiError,
>{
    service
        .get_minecraft_world_public(&slug)
        .map_err(|_| ApiError::Internal)?
        .map(Json)
        .ok_or_else(|| ApiError::NotFound(format!("world '{slug}' not found")))
}
