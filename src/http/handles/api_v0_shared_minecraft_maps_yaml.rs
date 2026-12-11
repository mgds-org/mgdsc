use std::sync::Arc;

use axum::{
    Json,
    extract::{Path, State},
};

use crate::http::error::ApiError;
use crate::services::shared_content::minecraft_maps_service::MinecraftMapsService;

/// `GET /api/v0/shared/minecraft/maps/{slug}/yaml`
///
/// Returns the public metadata of a published map, or `404 Not Found` when the
/// map does not exist or is not published.
pub async fn api_v0_shared_minecraft_maps_yaml(
    State(service): State<Arc<MinecraftMapsService>>,
    Path(slug): Path<String>,
) -> Result<
    Json<
        crate::domain::http::api_v0_shared_minecraft_maps_yaml_res::ApiV0SharedMinecraftMapsYamlRes,
    >,
    ApiError,
> {
    service
        .get_minecraft_map_public(&slug)
        .map_err(|_| ApiError::Internal)?
        .map(Json)
        .ok_or_else(|| ApiError::NotFound(format!("map '{slug}' not found")))
}
