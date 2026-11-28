use std::sync::Arc;

use axum::{
    Json,
    extract::{Path, State},
};
use serde::Serialize;

use crate::http::error::ApiError;
use crate::services::minecraft_servers_status_checker::minecraft_servers_status_checker_service::{
    MinecraftServerStatus, MinecraftServerStatusChecker,
};

/// `GET /api/v0/status/minecraft/servers/{slug}`
pub async fn api_v0_status_minecraft_server(
    State(checker): State<Arc<MinecraftServerStatusChecker>>,
    Path(slug): Path<String>,
) -> Result<Json<MinecraftServerStatus>, ApiError> {
    checker
        .get_status_by_slug(&slug)
        .map(Json)
        .ok_or_else(|| ApiError::NotFound(format!("server '{slug}' not found")))
}

/// `GET /api/v0/status/minecraft/servers/list`
pub async fn api_v0_status_minecraft_servers_list(
    State(checker): State<Arc<MinecraftServerStatusChecker>>,
) -> Json<ServersList> {
    Json(ServersList {
        servers: checker.get_configured_slugs(),
    })
}

#[derive(Serialize)]
pub struct ServersList {
    pub servers: Vec<String>,
}

/// `GET /api/v0/status/minecraft/servers`
pub async fn api_v0_status_minecraft_servers(
    State(checker): State<Arc<MinecraftServerStatusChecker>>,
) -> Json<std::collections::HashMap<String, MinecraftServerStatus>> {
    Json(checker.get_all_statuses())
}
