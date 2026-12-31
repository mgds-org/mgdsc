use crate::domain::shared_content::content_store::ContentStore;
use std::{fmt::Write, sync::Arc};

use axum::{
    Json,
    extract::{Path, State},
    http::{
        HeaderValue, StatusCode,
        header::{CONTENT_DISPOSITION, CONTENT_TYPE, HeaderName},
    },
    response::{IntoResponse, Response},
};

use crate::http::error::ApiError;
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

#[derive(Clone)]
pub struct ApiV0SharedMinecraftWorldsFileHandlerState {
    pub minecraft_worlds: Arc<MinecraftWorldsService>,
    pub archives: Arc<ContentStore<std::path::PathBuf>>,
    pub previews: Arc<ContentStore<std::path::PathBuf>>,
}

/// `GET /api/v0/shared/minecraft/worlds/{slug}/zip`
///
/// Returns an `X-Accel-Redirect` response for a published world archive. Nginx
/// can use that header to serve the file without copying it through Rust.
pub async fn api_v0_shared_minecraft_worlds_zips(
    State(state): State<ApiV0SharedMinecraftWorldsFileHandlerState>,
    Path(slug): Path<String>,
) -> Response {
    match state.minecraft_worlds.get_minecraft_world_public(&slug) {
        Ok(Some(_world)) => match state.archives.path_by_slug(&slug).ok().flatten() {
            Some(path_to_zip) => {
                let Some(filename) = path_to_zip.file_name().and_then(|name| name.to_str()) else {
                    return ApiError::Internal.into_response();
                };
                let Some(content_disposition) =
                    crate::http::handles::zip_content_disposition(filename)
                else {
                    return ApiError::Internal.into_response();
                };
                match HeaderValue::from_str(&archive_uri(filename)) {
                    Ok(path) => (
                        StatusCode::OK,
                        [
                            (HeaderName::from_static("x-accel-redirect"), path),
                            (CONTENT_TYPE, HeaderValue::from_static("application/zip")),
                            (CONTENT_DISPOSITION, content_disposition),
                        ],
                    )
                        .into_response(),
                    Err(_) => ApiError::Internal.into_response(),
                }
            }
            None => ApiError::NotFound(format!("world '{slug}' not found")).into_response(),
        },
        Err(_) => ApiError::Internal.into_response(),
        Ok(_) => ApiError::NotFound(format!("world '{slug}' not found")).into_response(),
    }
}

/// Builds the internal nginx URI for a world archive filename.
fn archive_uri(filename: &str) -> String {
    let mut uri = String::from("/_internal/minecraft-world-archives/");
    for byte in filename.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            uri.push(char::from(byte));
        } else {
            write!(uri, "%{byte:02X}").expect("writing to a String cannot fail");
        }
    }
    uri
}

/// Returns the WebP preview for a published world via nginx.
pub async fn api_v0_shared_minecraft_worlds_preview(
    State(state): State<ApiV0SharedMinecraftWorldsFileHandlerState>,
    Path(slug): Path<String>,
) -> Response {
    match state.minecraft_worlds.get_minecraft_world_public(&slug) {
        Ok(Some(_)) => match state.previews.path_by_slug(&slug).ok().flatten() {
            Some(path) => crate::http::handles::preview_response(
                &path,
                "/_internal/minecraft-world-previews/",
            ),
            None => ApiError::NotFound(format!("world '{slug}' not found")).into_response(),
        },
        Ok(None) => ApiError::NotFound(format!("world '{slug}' not found")).into_response(),
        Err(_) => ApiError::Internal.into_response(),
    }
}
