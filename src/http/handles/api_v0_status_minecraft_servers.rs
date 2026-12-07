use std::sync::Arc;

use axum::{
    Json,
    extract::{Path, State},
};
use serde::Serialize;

use crate::services::minecraft_servers_status_checker::minecraft_servers_status_checker_service::MinecraftServerStatus;
use crate::{
    http::error::ApiError,
    services::minecraft_servers_status_checker::minecraft_servers_status_checker_service::MinecraftServerStatusCheckerInfoProvider,
};

/// `GET /api/v0/status/minecraft/servers/{slug}`
pub async fn api_v0_status_minecraft_server(
    State(checker_info_provider): State<Arc<dyn MinecraftServerStatusCheckerInfoProvider>>,
    Path(slug): Path<String>,
) -> Result<Json<MinecraftServerStatus>, ApiError> {
    checker_info_provider
        .get_status_by_slug(&slug)
        .map(Json)
        .ok_or_else(|| ApiError::NotFound(format!("server '{slug}' not found")))
}

/// `GET /api/v0/status/minecraft/servers/list`
pub async fn api_v0_status_minecraft_servers_list(
    State(checker_info_provider): State<Arc<dyn MinecraftServerStatusCheckerInfoProvider>>,
) -> Json<ServersList> {
    Json(ServersList {
        servers: checker_info_provider.get_configured_slugs(),
    })
}

#[derive(Serialize)]
pub struct ServersList {
    pub servers: Vec<String>,
}

/// `GET /api/v0/status/minecraft/servers`
pub async fn api_v0_status_minecraft_servers(
    State(checker_info_provider): State<Arc<dyn MinecraftServerStatusCheckerInfoProvider>>,
) -> Json<std::collections::HashMap<String, MinecraftServerStatus>> {
    Json(checker_info_provider.get_all_statuses())
}
