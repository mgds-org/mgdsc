use std::sync::Arc;

use axum::{
    Router,
    http::{StatusCode, header::CONTENT_TYPE},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::get,
};
use tower_http::catch_panic::CatchPanicLayer;

use crate::http::handles::api_v0_shared_minecraft_maps_zip::ApiV0SharedMinecraftMapsZipHandlerState;
use crate::http::handles::{
    api_v0_health, api_v0_shared_minecraft_maps_list, api_v0_shared_minecraft_maps_yaml,
    api_v0_shared_minecraft_maps_zip, api_v0_status_minecraft_servers, api_v0_version,
};
use crate::http::{error::ApiError, handles::api_v0_status};
use crate::services::minecraft_servers_status_checker::minecraft_servers_status_checker_service::MinecraftServerStatusChecker;
use crate::services::shared_content::minecraft_maps_service::MinecraftMapsService;
use crate::services::shared_content::minecraft_maps_zips_service::MinecraftMapsZipsService;

/// Builds the HTTP router with the shared application state.
pub fn init_http(
    minecraft_maps_service: Arc<MinecraftMapsService>,
    minecraft_maps_zips_service: Arc<MinecraftMapsZipsService>,
    minecraft_server_status_checker: Arc<MinecraftServerStatusChecker>,
) -> Router {
    let maps_router = Router::new()
        .route("/api/v0/health", get(api_v0_health::api_v0_health))
        .route("/api/v0/status", get(api_v0_status::api_v0_status))
        .route("/api/v0/version", get(api_v0_version::api_v0_version))
        .route(
            "/api/v0/shared/minecraft/maps/list",
            get(api_v0_shared_minecraft_maps_list::api_v0_shared_minecraft_maps_list),
        )
        .route(
            "/api/v0/shared/minecraft/maps/{slug}/yaml",
            get(api_v0_shared_minecraft_maps_yaml::api_v0_shared_minecraft_maps_yaml),
        )
        .with_state(Arc::clone(&minecraft_maps_service));

    let zip_router = Router::new()
        .route(
            "/api/v0/shared/minecraft/maps/{slug}/zip",
            get(api_v0_shared_minecraft_maps_zip::api_v0_shared_minecraft_maps_zips),
        )
        .with_state(ApiV0SharedMinecraftMapsZipHandlerState {
            minecraft_maps: minecraft_maps_service,
            minecraft_zips: minecraft_maps_zips_service,
        });

    let minecraft_status_router = Router::new()
        .route(
            "/api/v0/status/minecraft/servers",
            get(api_v0_status_minecraft_servers::api_v0_status_minecraft_servers),
        )
        .route(
            "/api/v0/status/minecraft/servers/list",
            get(api_v0_status_minecraft_servers::api_v0_status_minecraft_servers_list),
        )
        .route(
            "/api/v0/status/minecraft/servers/{slug}",
            get(api_v0_status_minecraft_servers::api_v0_status_minecraft_server),
        )
        .with_state(minecraft_server_status_checker);

    maps_router
        .merge(zip_router)
        .merge(minecraft_status_router)
        .fallback(|| async { ApiError::NotFound("route not found".to_owned()) })
        .method_not_allowed_fallback(|| async {
            ApiError::MethodNotAllowed("method not allowed".to_owned())
        })
        .layer(middleware::from_fn(json_error_middleware))
        .layer(CatchPanicLayer::custom(
            |panic: Box<dyn std::any::Any + Send + 'static>| {
                let detail = panic
                    .downcast_ref::<&str>()
                    .copied()
                    .or_else(|| panic.downcast_ref::<String>().map(String::as_str))
                    .unwrap_or("non-string panic payload");
                tracing::error!("HTTP handler panicked: {detail}");
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    axum::Json(serde_json::json!({
                        "error": "internal_error",
                        "message": "internal server error"
                    })),
                )
                    .into_response()
            },
        ))
}

async fn json_error_middleware(request: axum::extract::Request, next: Next) -> Response {
    let response = next.run(request).await;
    if response.status().is_success()
        || response.headers().get(CONTENT_TYPE).is_some_and(|value| {
            value
                .to_str()
                .is_ok_and(|value| value.starts_with("application/json"))
        })
    {
        return response;
    }

    match response.status() {
        StatusCode::NOT_FOUND => ApiError::NotFound("route not found".to_owned()).into_response(),
        StatusCode::METHOD_NOT_ALLOWED => {
            ApiError::MethodNotAllowed("method not allowed".to_owned()).into_response()
        }
        StatusCode::BAD_REQUEST => ApiError::BadRequest("bad request".to_owned()).into_response(),
        _ => ApiError::Internal.into_response(),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use axum::{
        Router,
        body::Body,
        http::{Request, header::CONTENT_TYPE},
        routing::get,
    };
    use tower::ServiceExt;

    use crate::{
        config::{ConfigMinecraftServersStatusChecker, MinecraftServerToCheck},
        http::{
            error::ApiError,
            handles::api_v0_status_minecraft_servers::api_v0_status_minecraft_server,
        },
        services::minecraft_servers_status_checker::minecraft_servers_status_checker_service::MinecraftServerStatusChecker,
    };

    fn router() -> Router {
        let checker = MinecraftServerStatusChecker::new(ConfigMinecraftServersStatusChecker {
            check_duration_in_seconds: 60,
            minecraft_server_to_check: vec![MinecraftServerToCheck {
                slug: "alpha".into(),
                host: "127.0.0.1".into(),
                port: 1,
                must_work: false,
            }],
        });

        Router::new()
            .route(
                "/api/v0/status/minecraft/servers/{slug}",
                get(api_v0_status_minecraft_server),
            )
            .with_state(Arc::clone(&checker))
            .fallback(|| async { ApiError::NotFound("route not found".into()) })
            .method_not_allowed_fallback(|| async {
                ApiError::MethodNotAllowed("method not allowed".into())
            })
    }

    async fn request(path: &str, method: &str) -> (u16, String, serde_json::Value) {
        let response = router()
            .oneshot(
                Request::builder()
                    .method(method)
                    .uri(path)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let status = response.status().as_u16();
        let content_type = response
            .headers()
            .get(CONTENT_TYPE)
            .unwrap()
            .to_str()
            .unwrap()
            .to_owned();
        let body = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        (status, content_type, serde_json::from_slice(&body).unwrap())
    }

    #[tokio::test]
    async fn returns_status_as_json_object() {
        let (status, content_type, body) =
            request("/api/v0/status/minecraft/servers/alpha", "GET").await;
        assert_eq!(status, 200);
        assert!(content_type.starts_with("application/json"));
        assert_eq!(body, serde_json::json!({"status":"unknown"}));
    }

    #[tokio::test]
    async fn unknown_slug_is_json_not_found() {
        let (status, content_type, body) =
            request("/api/v0/status/minecraft/servers/missing", "GET").await;
        assert_eq!(status, 404);
        assert!(content_type.starts_with("application/json"));
        assert_eq!(
            body,
            serde_json::json!({"error":"not_found","message":"server 'missing' not found"})
        );
    }

    #[tokio::test]
    async fn unknown_route_is_json_not_found() {
        let (status, content_type, body) = request("/does-not-exist", "GET").await;
        assert_eq!(status, 404);
        assert!(content_type.starts_with("application/json"));
        assert_eq!(
            body,
            serde_json::json!({"error":"not_found","message":"route not found"})
        );
    }

    #[tokio::test]
    async fn wrong_method_is_json_method_not_allowed() {
        let (status, content_type, body) =
            request("/api/v0/status/minecraft/servers/alpha", "POST").await;
        assert_eq!(status, 405);
        assert!(content_type.starts_with("application/json"));
        assert_eq!(
            body,
            serde_json::json!({"error":"method_not_allowed","message":"method not allowed"})
        );
    }
}
