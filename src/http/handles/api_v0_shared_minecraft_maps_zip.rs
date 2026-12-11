use std::{fmt::Write, sync::Arc};

use axum::{
    Json,
    extract::{Path, State},
    http::{HeaderValue, StatusCode, header::HeaderName},
    response::{IntoResponse, Response},
};

use crate::http::error::ApiError;
use crate::services::shared_content::minecraft_maps_service::MinecraftMapsService;
use crate::services::shared_content::minecraft_maps_zips_service::MinecraftMapsZipsService;

#[derive(Clone)]
pub struct ApiV0SharedMinecraftMapsZipHandlerState {
    pub minecraft_maps: Arc<MinecraftMapsService>,
    pub minecraft_zips: Arc<MinecraftMapsZipsService>,
}

/// `GET /api/v0/shared/minecraft/maps/{slug}/zip`
///
/// Returns an `X-Accel-Redirect` response for a published map archive with preview disabled. Nginx
/// can use that header to serve the file without copying it through Rust.
pub async fn api_v0_shared_minecraft_maps_zips(
    State(state): State<ApiV0SharedMinecraftMapsZipHandlerState>,
    Path(slug): Path<String>,
) -> Response {
    match state.minecraft_maps.get_minecraft_map_public(&slug) {
        Ok(Some(map)) if !map.preview => match state.minecraft_zips.get_minecraft_map_zip(&slug) {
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
            None => ApiError::NotFound(format!("map '{slug}' not found")).into_response(),
        },
        Err(_) => ApiError::Internal.into_response(),
        Ok(_) => ApiError::NotFound(format!("map '{slug}' not found")).into_response(),
    }
}

fn archive_uri(filename: &str) -> String {
    let mut uri = String::from("/_internal/minecraft-map-archives/");
    for byte in filename.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            uri.push(char::from(byte));
        } else {
            write!(uri, "%{byte:02X}").expect("writing to a String cannot fail");
        }
    }
    uri
}
