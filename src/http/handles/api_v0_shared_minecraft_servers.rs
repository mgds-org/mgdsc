use crate::{
    domain::shared_content::{content_store::ContentStore, minecraft_server::MinecraftServer},
    http::error::ApiError,
    services::minecraft_servers::{
        minecraft_servers_service::MinecraftServersService,
        minecraft_servers_status_checker::MinecraftServerStatus,
    },
};
use axum::{
    Json,
    extract::{Path, State},
    response::Response,
};
use serde::Serialize;
use std::{collections::HashMap, path::PathBuf, sync::Arc};

#[derive(Clone)]
pub struct ServersState {
    pub service: Arc<MinecraftServersService>,
    pub previews: Arc<ContentStore<PathBuf>>,
}
fn missing(slug: &str) -> ApiError {
    ApiError::NotFound(format!("server '{slug}' not found"))
}

#[derive(Serialize)]
pub struct ServersList {
    servers: Vec<String>,
}

pub async fn list(State(s): State<ServersState>) -> Json<ServersList> {
    Json(ServersList {
        servers: s.service.slugs(),
    })
}
pub async fn yaml(
    State(s): State<ServersState>,
    Path(slug): Path<String>,
) -> Result<Json<Arc<MinecraftServer>>, ApiError> {
    s.service
        .published(&slug)
        .map(Json)
        .ok_or_else(|| missing(&slug))
}
pub async fn status(
    State(s): State<ServersState>,
    Path(slug): Path<String>,
) -> Result<Json<MinecraftServerStatus>, ApiError> {
    s.service
        .status(&slug)
        .map(Json)
        .ok_or_else(|| missing(&slug))
}
pub async fn statuses(
    State(s): State<ServersState>,
) -> Json<HashMap<String, MinecraftServerStatus>> {
    Json(s.service.statuses())
}
pub async fn preview(
    State(s): State<ServersState>,
    Path(slug): Path<String>,
) -> Result<Response, ApiError> {
    s.service.published(&slug).ok_or_else(|| missing(&slug))?;
    let path = s
        .previews
        .path_by_slug(&slug)
        .ok()
        .flatten()
        .ok_or_else(|| missing(&slug))?;
    Ok(super::preview_response(
        &path,
        "/_internal/minecraft-server-previews/",
    ))
}
