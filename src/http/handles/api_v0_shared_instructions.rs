use std::sync::Arc;

use axum::{
    Json,
    extract::{Path, State},
};

use crate::domain::http::api_v0_shared_instructions_markdown_res::ApiV0SharedInstructionsMarkdownRes;
use crate::domain::http::api_v0_shared_instructions_yaml_res::ApiV0SharedInstructionsYamlRes;
use crate::http::error::ApiError;
use crate::services::shared_content::instructions_service::InstructionsService;

/// `GET /api/v0/shared/instructions/list`
///
/// Returns a JSON array with the slugs of all instruction metadata files.
pub async fn api_v0_shared_instructions_list(
    State(service): State<Arc<InstructionsService>>,
) -> Json<Arc<Vec<String>>> {
    Json(service.get_instructions_list())
}

/// `GET /api/v0/shared/instructions/{slug}/yaml`
///
/// Returns the public metadata of an instruction, or `404 Not Found` when the
/// instruction does not exist.
pub async fn api_v0_shared_instructions_yaml(
    State(service): State<Arc<InstructionsService>>,
    Path(slug): Path<String>,
) -> Result<Json<Arc<ApiV0SharedInstructionsYamlRes>>, ApiError> {
    service
        .get_instruction(&slug)
        .map_err(|_| ApiError::Internal)?
        .map(Json)
        .ok_or_else(|| ApiError::NotFound(format!("instruction '{slug}' not found")))
}

/// `GET /api/v0/shared/instructions/{slug}/markdown`
///
/// Returns the Markdown body of an instruction, or `404 Not Found` when the
/// instruction or its Markdown file does not exist.
pub async fn api_v0_shared_instructions_markdown(
    State(service): State<Arc<InstructionsService>>,
    Path(slug): Path<String>,
) -> Result<Json<Arc<ApiV0SharedInstructionsMarkdownRes>>, ApiError> {
    service
        .get_instruction_markdown(&slug)
        .map_err(|_| ApiError::Internal)?
        .map(Json)
        .ok_or_else(|| ApiError::NotFound(format!("instruction '{slug}' not found")))
}
