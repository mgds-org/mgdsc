use std::{fmt::Write, sync::Arc};

use axum::{
    Json,
    extract::{Path, State},
    http::{HeaderValue, StatusCode, header::HeaderName},
    response::{IntoResponse, Response},
};

use crate::domain::shared_content::minecraft_maps_zips::MinecraftZipArchives;
use crate::http::error::ApiError;
use crate::services::shared_content::minecraft_worlds_service::MinecraftWorldsService;

#[derive(Clone)]
pub struct ApiV0SharedMinecraftWorldsZipHandlerState {
    pub minecraft_worlds: Arc<MinecraftWorldsService>,
    pub minecraft_zips: Arc<MinecraftZipArchives>,
}

/// `GET /api/v0/shared/minecraft/worlds/{slug}/zip`
///
/// Returns an `X-Accel-Redirect` response for a published world archive. Nginx
/// can use that header to serve the file without copying it through Rust.
pub async fn api_v0_shared_minecraft_worlds_zips(
    State(state): State<ApiV0SharedMinecraftWorldsZipHandlerState>,
    Path(slug): Path<String>,
) -> Response {
    match state.minecraft_worlds.get_minecraft_world_public(&slug) {
        Ok(Some(_world)) => match state.minecraft_zips.get_by_slug(&slug) {
            Some(path_to_zip) => {
                let Some(filename) = path_to_zip.file_name().and_then(|name| name.to_str()) else {
                    return ApiError::Internal.into_response();
                };
                match HeaderValue::from_str(&archive_uri(filename)) {
                    Ok(path) => (
                        StatusCode::OK,
                        [(HeaderName::from_static("x-accel-redirect"), path)],
                        Json(serde_json::json!({ "status": "ok" })),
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
