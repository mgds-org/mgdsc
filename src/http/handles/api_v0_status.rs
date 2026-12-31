use axum::{Json, http::StatusCode};

use crate::domain::http::api_v0_status_res::ApiV0StatusRes;

/// `GET /api/v0/status`
///
/// Returns the general API status.
pub async fn api_v0_status() -> (StatusCode, Json<ApiV0StatusRes>) {
    let api_v0_status_res = ApiV0StatusRes {
        status: "ok".to_string(),
    };
    (StatusCode::OK, Json(api_v0_status_res))
}
