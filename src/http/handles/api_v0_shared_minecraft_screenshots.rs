use std::sync::Arc;

use axum::{
    Json,
    extract::{Path, State},
    response::{IntoResponse, Response},
};

use crate::domain::http::api_v0_shared_minecraft_screenshots_yaml_res::ApiV0SharedMinecraftScreenshotsYamlRes;
use crate::domain::shared_content::content_store::ContentStore;
use crate::http::error::ApiError;
use crate::services::shared_content::minecraft_screenshots_service::MinecraftScreenshotsService;

/// `GET /api/v0/shared/minecraft/screenshots/list`
///
/// Returns a JSON array with the slugs of all Minecraft screenshots.
pub async fn api_v0_shared_minecraft_screenshots_list(
    State(service): State<Arc<MinecraftScreenshotsService>>,
) -> Json<Arc<Vec<String>>> {
    Json(service.get_screenshots_list())
}

/// `GET /api/v0/shared/minecraft/screenshots/{slug}/yaml`
///
/// Returns the public metadata of a screenshot, or `404 Not Found` when it
/// does not exist.
pub async fn api_v0_shared_minecraft_screenshots_yaml(
    State(service): State<Arc<MinecraftScreenshotsService>>,
    Path(slug): Path<String>,
) -> Result<Json<Arc<ApiV0SharedMinecraftScreenshotsYamlRes>>, ApiError> {
    service
        .get_screenshot(&slug)
        .map_err(|_| ApiError::Internal)?
        .map(Json)
        .ok_or_else(|| ApiError::NotFound(format!("screenshot '{slug}' not found")))
}

#[derive(Clone)]
pub struct ApiV0SharedMinecraftScreenshotsFileHandlerState {
    pub screenshots: Arc<MinecraftScreenshotsService>,
    pub files: Arc<ContentStore<std::path::PathBuf>>,
}

/// `GET /api/v0/shared/minecraft/screenshots/{slug}/png`
///
/// Returns an `X-Accel-Redirect` response for the original PNG screenshot.
/// Nginx can use that header to serve the file without copying it through Rust.
pub async fn api_v0_shared_minecraft_screenshots_png(
    State(state): State<ApiV0SharedMinecraftScreenshotsFileHandlerState>,
    Path(slug): Path<String>,
) -> Response {
    match state.screenshots.get_screenshot(&slug) {
        Ok(Some(_)) => match state.files.path_by_slug(&slug).ok().flatten() {
            Some(path) => crate::http::handles::inline_file_response(
                &path,
                "/_internal/minecraft-screenshots/",
                "image/png",
            ),
            None => ApiError::NotFound(format!("screenshot '{slug}' not found")).into_response(),
        },
        Ok(None) => ApiError::NotFound(format!("screenshot '{slug}' not found")).into_response(),
        Err(_) => ApiError::Internal.into_response(),
    }
}
