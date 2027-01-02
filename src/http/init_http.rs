use std::sync::Arc;

use axum::{
    Router,
    http::{StatusCode, header::CONTENT_TYPE},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::get,
};
use tower_http::catch_panic::CatchPanicLayer;

use crate::http::handles::{
    api_v0_discord_roles, api_v0_health, api_v0_shared_instructions, api_v0_shared_minecraft_maps,
    api_v0_shared_minecraft_screenshots, api_v0_shared_minecraft_servers as servers,
    api_v0_shared_minecraft_worlds, api_v0_version,
};
use crate::http::{error::ApiError, handles::api_v0_status};
use crate::services::discord_roles::discord_roles_service::{
    DiscordRolesService, DiscordRolesServiceInfoProvider,
};
use crate::services::minecraft_servers::minecraft_servers_service::MinecraftServersService;
use crate::services::shared_content::instructions_service::InstructionsService;
use crate::services::shared_content::minecraft_maps_service::MinecraftMapsService;
use crate::services::shared_content::minecraft_screenshots_service::MinecraftScreenshotsService;
use crate::{
    domain::shared_content::content_store::ContentStore,
    http::handles::api_v0_shared_minecraft_maps::ApiV0SharedMinecraftMapsFileHandlerState,
    resources::resources_base_path::ResourcesBasePath,
};

/// Builds the HTTP router with the shared application state.
pub fn init_http(
    minecraft_maps_service: Arc<MinecraftMapsService>,
    minecraft_worlds_service: Arc<
        crate::services::shared_content::minecraft_worlds_service::MinecraftWorldsService,
    >,
    instructions_service: Arc<InstructionsService>,
    minecraft_screenshots_service: Arc<MinecraftScreenshotsService>,
    shared_root: &std::path::Path,
    minecraft_servers: Arc<MinecraftServersService>,
    discord_roles_service: Option<Arc<DiscordRolesService>>,
) -> Router {
    let utils_router = Router::new()
        .route("/api/v0/health", get(api_v0_health::api_v0_health))
        .route("/api/v0/status", get(api_v0_status::api_v0_status))
        .route("/api/v0/version", get(api_v0_version::api_v0_version));

    let maps_router = Router::new()
        .route(
            "/api/v0/shared/minecraft/maps/list",
            get(api_v0_shared_minecraft_maps::api_v0_shared_minecraft_maps_list),
        )
        .route(
            "/api/v0/shared/minecraft/maps/{slug}/yaml",
            get(api_v0_shared_minecraft_maps::api_v0_shared_minecraft_maps_yaml),
        )
        .with_state(Arc::clone(&minecraft_maps_service))
        .route(
            "/api/v0/shared/minecraft/maps/{slug}/zip",
            get(api_v0_shared_minecraft_maps::api_v0_shared_minecraft_maps_zips),
        )
        .route(
            "/api/v0/shared/minecraft/maps/{slug}/preview",
            get(api_v0_shared_minecraft_maps::api_v0_shared_minecraft_maps_preview),
        )
        .with_state(ApiV0SharedMinecraftMapsFileHandlerState {
            minecraft_maps: minecraft_maps_service,
            archives: Arc::new(ContentStore::new(
                shared_root,
                ResourcesBasePath::MinecraftMapArchives,
                ".zip",
            )),
            previews: Arc::new(ContentStore::new(
                shared_root,
                ResourcesBasePath::MinecraftMapPreviews,
                ".webp",
            )),
        });

    let worlds_router = Router::new()
        .route(
            "/api/v0/shared/minecraft/worlds/list",
            get(api_v0_shared_minecraft_worlds::api_v0_shared_minecraft_worlds_list),
        )
        .route(
            "/api/v0/shared/minecraft/worlds/{slug}/yaml",
            get(api_v0_shared_minecraft_worlds::api_v0_shared_minecraft_worlds_yaml),
        )
        .with_state(minecraft_worlds_service.clone())
        .merge(
            Router::new()
                .route(
                    "/api/v0/shared/minecraft/worlds/{slug}/zip",
                    get(api_v0_shared_minecraft_worlds::api_v0_shared_minecraft_worlds_zips),
                )
                .route(
                    "/api/v0/shared/minecraft/worlds/{slug}/preview",
                    get(api_v0_shared_minecraft_worlds::api_v0_shared_minecraft_worlds_preview),
                )
                .with_state(
                    api_v0_shared_minecraft_worlds::ApiV0SharedMinecraftWorldsFileHandlerState {
                        minecraft_worlds: minecraft_worlds_service,
                        archives: Arc::new(ContentStore::new(
                            shared_root,
                            ResourcesBasePath::MinecraftWorldArchives,
                            ".zip",
                        )),
                        previews: Arc::new(ContentStore::new(
                            shared_root,
                            ResourcesBasePath::MinecraftWorldPreviews,
                            ".webp",
                        )),
                    },
                ),
        );

    let instructions_router = Router::new()
        .route(
            "/api/v0/shared/instructions/list",
            get(api_v0_shared_instructions::api_v0_shared_instructions_list),
        )
        .route(
            "/api/v0/shared/instructions/{slug}/yaml",
            get(api_v0_shared_instructions::api_v0_shared_instructions_yaml),
        )
        .route(
            "/api/v0/shared/instructions/{slug}/markdown",
            get(api_v0_shared_instructions::api_v0_shared_instructions_markdown),
        )
        .with_state(instructions_service);

    let screenshots_router = Router::new()
        .route(
            "/api/v0/shared/minecraft/screenshots/list",
            get(api_v0_shared_minecraft_screenshots::api_v0_shared_minecraft_screenshots_list),
        )
        .route(
            "/api/v0/shared/minecraft/screenshots/{slug}/yaml",
            get(api_v0_shared_minecraft_screenshots::api_v0_shared_minecraft_screenshots_yaml),
        )
        .with_state(minecraft_screenshots_service.clone())
        .merge(
            Router::new()
                .route(
                    "/api/v0/shared/minecraft/screenshots/{slug}/png",
                    get(api_v0_shared_minecraft_screenshots::api_v0_shared_minecraft_screenshots_png),
                )
                .with_state(
                    api_v0_shared_minecraft_screenshots::ApiV0SharedMinecraftScreenshotsFileHandlerState {
                        screenshots: minecraft_screenshots_service,
                        files: Arc::new(ContentStore::new(
                            shared_root,
                            ResourcesBasePath::MinecraftScreenshotFiles,
                            ".png",
                        )),
                    },
                ),
        );

    let minecraft_servers_router = Router::new()
        .route("/api/v0/shared/minecraft/servers/list", get(servers::list))
        .route(
            "/api/v0/shared/minecraft/servers/status",
            get(servers::statuses),
        )
        .route(
            "/api/v0/shared/minecraft/servers/{slug}/status",
            get(servers::status),
        )
        .route(
            "/api/v0/shared/minecraft/servers/{slug}/yaml",
            get(servers::yaml),
        )
        .route(
            "/api/v0/shared/minecraft/servers/{slug}/preview",
            get(servers::preview),
        )
        .with_state(servers::ServersState {
            service: minecraft_servers,
            previews: Arc::new(ContentStore::new(
                shared_root,
                ResourcesBasePath::MinecraftServerPreviews,
                ".webp",
            )),
        });

    let mut router = utils_router
        .merge(maps_router)
        .merge(worlds_router)
        .merge(instructions_router)
        .merge(screenshots_router)
        .merge(minecraft_servers_router);

    if let Some(service) = discord_roles_service {
        let state: Arc<dyn DiscordRolesServiceInfoProvider + Send + Sync> = service;
        let discord_roles_router = Router::new()
            .route(
                "/api/v0/discord/roles/guilds",
                get(api_v0_discord_roles::api_v0_discord_roles_guilds),
            )
            .route(
                "/api/v0/discord/roles/guilds/{guild_name}/categories",
                get(api_v0_discord_roles::api_v0_discord_roles_guild_categories),
            )
            .route(
                "/api/v0/discord/roles/guilds/{guild_name}/categories/{category_name}/roles",
                get(api_v0_discord_roles::api_v0_discord_roles_guild_category_roles),
            )
            .with_state(state);
        router = router.merge(discord_roles_router);
    }

    router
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
    use std::{fs, path::Path, sync::Arc};

    use axum::{
        Router,
        body::Body,
        http::{Request, header::CONTENT_TYPE},
    };
    use tower::ServiceExt;

    use super::{
        DiscordRolesService, InstructionsService, MinecraftMapsService, ResourcesBasePath,
        init_http,
    };
    use crate::domain::shared_content::{
        content_store::ContentStore, instruction::Instruction, minecraft_map::MinecraftMap,
        minecraft_world::MinecraftWorld,
    };

    fn router(discord_roles: Option<Arc<DiscordRolesService>>) -> Router {
        router_with_maps(discord_roles, Path::new(""), Path::new(""))
    }

    fn router_with_maps(
        discord_roles: Option<Arc<DiscordRolesService>>,
        content: &Path,
        shared: &Path,
    ) -> Router {
        router_with_catalog(
            discord_roles,
            Arc::new(MinecraftMapsService::new(Arc::new(ContentStore::<
                MinecraftMap,
            >::new(
                content,
                ResourcesBasePath::MinecraftMapMetadata,
                ".yaml",
            )))),
            content,
            shared,
        )
    }

    fn router_with_catalog(
        discord_roles: Option<Arc<DiscordRolesService>>,
        catalog: Arc<MinecraftMapsService>,
        content: &Path,
        shared: &Path,
    ) -> Router {
        let servers = Arc::new(super::MinecraftServersService::new(content));
        use crate::services::shared_content::minecraft_worlds_service::MinecraftWorldsService;
        let worlds = ContentStore::<MinecraftWorld>::new(
            content,
            ResourcesBasePath::MinecraftWorldMetadata,
            ".yaml",
        );
        let instructions = ContentStore::<Instruction>::new(
            content,
            ResourcesBasePath::InstructionsMetadata,
            ".yaml",
        );
        let markdown =
            ContentStore::<String>::new(content, ResourcesBasePath::InstructionsMarkdown, ".md");
        let screenshots = ContentStore::<
            crate::domain::shared_content::minecraft_screenshot::MinecraftScreenshot,
        >::new(
            content,
            ResourcesBasePath::MinecraftScreenshotMetadata,
            ".yaml",
        );
        init_http(
            catalog,
            Arc::new(MinecraftWorldsService::new(Arc::new(worlds))),
            Arc::new(InstructionsService::new(
                Arc::new(instructions),
                Arc::new(markdown),
            )),
            Arc::new(
                crate::services::shared_content::minecraft_screenshots_service::MinecraftScreenshotsService::new(
                    Arc::new(screenshots),
                ),
            ),
            shared,
            servers,
            discord_roles,
        )
    }

    async fn request(router: Router, path: &str, method: &str) -> (u16, String, serde_json::Value) {
        let response = router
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
    async fn previews_require_published_content_and_redirect_webp() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        for (kind, example, published_field) in [
            (
                "maps",
                include_str!(
                    "../resources_data/examples/minecraft_maps/minecraft_map.example.yaml"
                ),
                "published: true",
            ),
            (
                "worlds",
                include_str!(
                    "../resources_data/examples/minecraft_worlds/minecraft_world.example.yaml"
                ),
                "published: false",
            ),
        ] {
            let singular = if kind == "maps" { "map" } else { "world" };
            fs::create_dir_all(root.join(format!("minecraft_{kind}"))).unwrap();
            fs::create_dir_all(root.join(format!("minecraft_{kind}_previews"))).unwrap();
            for (slug, published, file) in [
                ("special #雪", true, true),
                ("hidden", false, true),
                ("missing", true, false),
            ] {
                let yaml = example
                    .replace(&format!("example-{singular}"), slug)
                    .replace(published_field, &format!("published: {published}"))
                    .replace("preview: false", "preview: true");
                fs::write(root.join(format!("minecraft_{kind}/{slug}.yaml")), yaml).unwrap();
                if file {
                    fs::write(
                        root.join(format!("minecraft_{kind}_previews/{slug}.webp")),
                        b"image",
                    )
                    .unwrap();
                }
            }
        }
        let app = router_with_maps(None, root, root);
        for (kind, singular) in [("maps", "map"), ("worlds", "world")] {
            for (slug, expected) in [
                ("special%20%23%E9%9B%AA", 200),
                ("hidden", 404),
                ("missing", 404),
                ("unknown", 404),
            ] {
                let response = app
                    .clone()
                    .oneshot(
                        Request::builder()
                            .uri(format!("/api/v0/shared/minecraft/{kind}/{slug}/preview"))
                            .body(Body::empty())
                            .unwrap(),
                    )
                    .await
                    .unwrap();
                assert_eq!(response.status(), expected);
                if expected == 200 {
                    assert_eq!(response.headers()[CONTENT_TYPE], "image/webp");
                    assert_eq!(
                        response.headers()["x-accel-redirect"],
                        format!("/_internal/minecraft-{singular}-previews/{slug}.webp")
                    );
                    assert!(!response.headers().contains_key("content-disposition"));
                }
            }
        }
    }

    #[tokio::test]
    async fn screenshot_routes_expose_metadata_and_redirect_png_files() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::create_dir_all(root.join("minecraft_screenshots")).unwrap();
        let content = root.join("content");
        fs::create_dir_all(content.join("minecraft_screenshots")).unwrap();
        let shared = root.join("shared");
        fs::create_dir_all(shared.join("minecraft_screenshots")).unwrap();
        let example = include_str!(
            "../resources_data/examples/minecraft_screenshots/minecraft_screenshot.example.yaml"
        );
        fs::write(
            content.join("minecraft_screenshots/example-screenshot.yaml"),
            example,
        )
        .unwrap();
        fs::write(
            content.join("minecraft_screenshots/special #雪.yaml"),
            example.replace("example-screenshot", "special #雪"),
        )
        .unwrap();
        fs::write(
            content.join("minecraft_screenshots/corrupt.yaml"),
            "slug: [",
        )
        .unwrap();
        fs::write(
            content.join("minecraft_screenshots/missing.yaml"),
            example.replace("example-screenshot", "missing"),
        )
        .unwrap();
        fs::write(
            shared.join("minecraft_screenshots/example-screenshot.png"),
            b"png",
        )
        .unwrap();
        fs::write(shared.join("minecraft_screenshots/special #雪.png"), b"png").unwrap();
        let app = router_with_maps(None, &content, &shared);

        let (status, _, list) = request(
            app.clone(),
            "/api/v0/shared/minecraft/screenshots/list",
            "GET",
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(
            list,
            serde_json::json!(["corrupt", "example-screenshot", "missing", "special #雪"])
        );

        let (status, _, metadata) = request(
            app.clone(),
            "/api/v0/shared/minecraft/screenshots/example-screenshot/yaml",
            "GET",
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(
            metadata,
            serde_json::json!({
                "slug": "example-screenshot",
                "name": "Example Screenshot",
                "tags": ["example", "sky"]
            })
        );

        for (encoded, expected_uri) in [
            (
                "example-screenshot",
                "/_internal/minecraft-screenshots/example-screenshot.png",
            ),
            (
                "special%20%23%E9%9B%AA",
                "/_internal/minecraft-screenshots/special%20%23%E9%9B%AA.png",
            ),
        ] {
            let response = app
                .clone()
                .oneshot(
                    Request::builder()
                        .uri(format!(
                            "/api/v0/shared/minecraft/screenshots/{encoded}/png"
                        ))
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(response.status(), 200, "{encoded}");
            assert_eq!(response.headers()[CONTENT_TYPE], "image/png");
            assert_eq!(response.headers()["x-accel-redirect"], expected_uri);
            assert!(!response.headers().contains_key("content-disposition"));
        }

        for path in [
            "/api/v0/shared/minecraft/screenshots/missing/png",
            "/api/v0/shared/minecraft/screenshots/unknown/yaml",
            "/api/v0/shared/minecraft/screenshots/unknown/png",
        ] {
            assert_eq!(request(app.clone(), path, "GET").await.0, 404, "{path}");
        }
        for path in [
            "/api/v0/shared/minecraft/screenshots/corrupt/yaml",
            "/api/v0/shared/minecraft/screenshots/corrupt/png",
        ] {
            assert_eq!(request(app.clone(), path, "GET").await.0, 500, "{path}");
        }
    }

    #[tokio::test]
    async fn world_routes_expose_only_published_worlds_and_redirect_archives() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::create_dir_all(root.join("minecraft_worlds")).unwrap();
        fs::create_dir_all(root.join("minecraft_worlds_zips")).unwrap();
        let example = include_str!(
            "../resources_data/examples/minecraft_worlds/minecraft_world.example.yaml"
        );
        fs::write(
            root.join("minecraft_worlds/example-world.yaml"),
            example.replace("published: false", "published: true"),
        )
        .unwrap();
        fs::write(
            root.join("minecraft_worlds/hidden.yaml"),
            example.replace("example-world", "hidden"),
        )
        .unwrap();
        fs::write(
            root.join("minecraft_worlds_zips/example-world.zip"),
            b"archive",
        )
        .unwrap();
        fs::write(root.join("minecraft_worlds_zips/hidden.zip"), b"archive").unwrap();
        let app = router_with_maps(None, root, root);
        let (_, _, list) =
            request(app.clone(), "/api/v0/shared/minecraft/worlds/list", "GET").await;
        assert_eq!(list, serde_json::json!(["example-world"]));
        let (status, _, metadata) = request(
            app.clone(),
            "/api/v0/shared/minecraft/worlds/example-world/yaml",
            "GET",
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(metadata["name"], "Example World");
        assert!(metadata.get("published").is_none());
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/v0/shared/minecraft/worlds/example-world/zip")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), 200);
        assert_eq!(
            response.headers()["x-accel-redirect"],
            "/_internal/minecraft-world-archives/example-world.zip"
        );
        assert_eq!(response.headers()[CONTENT_TYPE], "application/zip");
        assert_eq!(
            response.headers()["content-disposition"],
            "attachment; filename=\"example-world.zip\""
        );
        for path in [
            "/api/v0/shared/minecraft/worlds/hidden/zip",
            "/api/v0/shared/minecraft/worlds/missing/yaml",
        ] {
            assert_eq!(request(app.clone(), path, "GET").await.0, 404);
        }
        fs::remove_file(root.join("minecraft_worlds_zips/example-world.zip")).unwrap();
        assert_eq!(
            request(
                app,
                "/api/v0/shared/minecraft/worlds/example-world/zip",
                "GET"
            )
            .await
            .0,
            404
        );
    }

    #[tokio::test]
    async fn instruction_routes_return_public_metadata_and_reject_invalid_files() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::create_dir_all(root.join("instructions")).unwrap();
        let example =
            include_str!("../resources_data/examples/instructions/instruction.example.yaml");
        fs::write(root.join("instructions/example-instruction.yaml"), example).unwrap();
        fs::write(
            root.join("instructions/alpha.yaml"),
            example.replace("example-instruction", "alpha"),
        )
        .unwrap();
        fs::write(root.join("instructions/broken.yaml"), "slug: [").unwrap();
        fs::create_dir_all(root.join("instructions_markdown")).unwrap();
        fs::write(
            root.join("instructions_markdown/example-instruction.md"),
            "# Example\n\nSteps.",
        )
        .unwrap();
        fs::write(root.join("instructions_markdown/broken.md"), "# Broken").unwrap();
        let app = router_with_maps(None, root, root);

        let (status, _, list) =
            request(app.clone(), "/api/v0/shared/instructions/list", "GET").await;
        assert_eq!(status, 200);
        assert_eq!(
            list,
            serde_json::json!(["alpha", "broken", "example-instruction"])
        );

        let (status, _, metadata) = request(
            app.clone(),
            "/api/v0/shared/instructions/example-instruction/yaml",
            "GET",
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(metadata["slug"], "example-instruction");
        assert_eq!(metadata["name"], "Example Instruction");
        assert_eq!(
            metadata["authors"],
            serde_json::json!(["Author One", "Author Two"])
        );
        assert_eq!(
            metadata["description"],
            "A short description of the instruction."
        );
        assert_eq!(metadata["create_date"], "2026-01-01");
        assert_eq!(metadata["tags"], serde_json::json!(["example", "guide"]));

        assert_eq!(
            request(
                app.clone(),
                "/api/v0/shared/instructions/example-instruction/markdown",
                "GET"
            )
            .await,
            (
                200,
                "application/json".to_owned(),
                serde_json::json!({ "markdown": "# Example\n\nSteps." })
            )
        );
        for path in [
            "/api/v0/shared/instructions/alpha/markdown",
            "/api/v0/shared/instructions/unknown/markdown",
        ] {
            assert_eq!(request(app.clone(), path, "GET").await.0, 404);
        }
        assert_eq!(
            request(
                app.clone(),
                "/api/v0/shared/instructions/broken/markdown",
                "GET"
            )
            .await
            .0,
            500
        );
        assert_eq!(
            request(
                app.clone(),
                "/api/v0/shared/instructions/unknown/yaml",
                "GET"
            )
            .await
            .0,
            404
        );
        assert_eq!(
            request(
                app.clone(),
                "/api/v0/shared/instructions/broken/yaml",
                "GET"
            )
            .await
            .0,
            500
        );
        assert_eq!(
            request(app, "/api/v0/shared/instructions/list", "POST")
                .await
                .0,
            405
        );
    }

    #[tokio::test]
    async fn map_routes_refresh_together_without_restart() {
        use crate::scheduler::rebuild_index::rebuild_index_scheduler::IndexRebuildable;

        let root = std::env::temp_dir().join(format!(
            "mgdsc-catalog-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
        ));
        fs::create_dir_all(root.join("minecraft_maps")).unwrap();
        fs::create_dir_all(root.join("minecraft_maps_zips")).unwrap();
        fs::write(root.join("minecraft_maps_zips/example-map.zip"), b"archive").unwrap();
        let path = root.join("minecraft_maps/example-map.yaml");
        let yaml =
            include_str!("../resources_data/examples/minecraft_maps/minecraft_map.example.yaml");
        let catalog = Arc::new(MinecraftMapsService::new(Arc::new(ContentStore::<
            MinecraftMap,
        >::new(
            &root,
            ResourcesBasePath::MinecraftMapMetadata,
            ".yaml",
        ))));
        let router = router_with_catalog(None, catalog.clone(), &root, &root);
        let list = "/api/v0/shared/minecraft/maps/list";
        let metadata = "/api/v0/shared/minecraft/maps/example-map/yaml";
        let zip = "/api/v0/shared/minecraft/maps/example-map/zip";

        for (contents, visible, downloadable) in [
            (Some(yaml.to_owned()), true, true),
            (
                Some(yaml.replace("preview: false", "preview: true")),
                true,
                false,
            ),
            (
                Some(yaml.replace("published: true", "published: false")),
                false,
                false,
            ),
            (Some(yaml.to_owned()), true, true),
            (None, false, false),
        ] {
            if let Some(contents) = contents {
                fs::write(&path, contents).unwrap();
            } else {
                fs::remove_file(&path).unwrap();
            }
            let (_, list_during, metadata_during) = tokio::join!(
                async { catalog.rebuild_index().await.unwrap() },
                request(router.clone(), list, "GET"),
                request(router.clone(), metadata, "GET"),
            );
            assert_eq!(list_during.0, 200);
            assert!(matches!(metadata_during.0, 200 | 404));
            let (_, _, slugs) = request(router.clone(), list, "GET").await;
            assert_eq!(
                slugs,
                if visible {
                    serde_json::json!(["example-map"])
                } else {
                    serde_json::json!([])
                }
            );
            assert_eq!(
                request(router.clone(), metadata, "GET").await.0,
                if visible { 200 } else { 404 }
            );
            let response = router
                .clone()
                .oneshot(Request::builder().uri(zip).body(Body::empty()).unwrap())
                .await
                .unwrap();
            assert_eq!(
                response.status().as_u16(),
                if downloadable { 200 } else { 404 }
            );
            if downloadable {
                assert_eq!(response.headers()[CONTENT_TYPE], "application/zip");
                assert_eq!(
                    response.headers()["content-disposition"],
                    "attachment; filename=\"example-map.zip\""
                );
            }
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn zip_redirect_requires_published_non_preview_map_with_archive() {
        let root = std::env::temp_dir().join(format!(
            "mgdsc-map-download-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let content = root.join("content");
        let shared = root.join("shared");
        fs::create_dir_all(content.join("minecraft_maps")).unwrap();
        fs::create_dir_all(shared.join("minecraft_maps_zips")).unwrap();

        let cases = [
            ("downloadable", "downloadable", true, false, true),
            ("map #雪", "map%20%23%E9%9B%AA", true, false, true),
            ("missing-archive", "missing-archive", true, false, false),
            ("preview", "preview", true, true, true),
            ("unpublished", "unpublished", false, false, true),
        ];
        for (slug, _, published, preview, archive) in cases {
            let yaml = include_str!(
                "../resources_data/examples/minecraft_maps/minecraft_map.example.yaml"
            )
            .replace("example-map", slug)
            .replace("published: true", &format!("published: {published}"))
            .replace("preview: false", &format!("preview: {preview}"));
            fs::write(
                content.join("minecraft_maps").join(format!("{slug}.yaml")),
                yaml,
            )
            .unwrap();
            if archive {
                fs::write(
                    shared
                        .join("minecraft_maps_zips")
                        .join(format!("{slug}.zip")),
                    b"archive",
                )
                .unwrap();
            }
        }

        fs::write(content.join("minecraft_maps/corrupt.yaml"), "slug: [").unwrap();
        let router = router_with_maps(None, &content, &shared);
        let (status, _, body) =
            request(router.clone(), "/api/v0/shared/minecraft/maps/list", "GET").await;
        assert_eq!(status, 200);
        assert_eq!(
            body,
            serde_json::json!(["downloadable", "map #雪", "missing-archive", "preview"])
        );

        for (slug, encoded_slug, published, preview, archive) in cases {
            let response = router
                .clone()
                .oneshot(
                    Request::builder()
                        .uri(format!("/api/v0/shared/minecraft/maps/{encoded_slug}/zip"))
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
            let downloadable = published && !preview && archive;
            assert_eq!(
                response.status().as_u16(),
                if downloadable { 200 } else { 404 },
                "{slug}"
            );
            let expected = format!("/_internal/minecraft-map-archives/{encoded_slug}.zip");
            assert_eq!(
                response
                    .headers()
                    .get("x-accel-redirect")
                    .map(|value| value.to_str().unwrap()),
                downloadable.then_some(expected.as_str()),
                "{slug}"
            );
            assert_eq!(
                response
                    .headers()
                    .get(CONTENT_TYPE)
                    .map(|value| value.to_str().unwrap()),
                Some(if downloadable {
                    "application/zip"
                } else {
                    "application/json"
                }),
                "{slug}"
            );
            let expected_disposition = if slug == "map #雪" {
                "attachment; filename=\"map_#_.zip\"; filename*=UTF-8''map%20#%E9%9B%AA.zip"
            } else {
                // Only two downloadable ASCII slugs exist: "downloadable" and "map #雪".
                "attachment; filename=\"downloadable.zip\""
            };
            assert_eq!(
                response
                    .headers()
                    .get("content-disposition")
                    .map(|value| value.to_str().unwrap()),
                downloadable.then_some(expected_disposition),
                "{slug}"
            );
        }
        for endpoint in ["yaml", "zip"] {
            for (slug, expected_status, code) in [
                ("unknown", 404, "not_found"),
                ("corrupt", 500, "internal_error"),
            ] {
                let path = format!("/api/v0/shared/minecraft/maps/{slug}/{endpoint}");
                let (status, _, body) = request(router.clone(), &path, "GET").await;
                assert_eq!(status, expected_status, "{path}");
                assert_eq!(body["error"], code, "{path}");
            }
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn utility_routes_are_available_without_discord() {
        let router = router(None);
        for (path, expected) in [
            ("/api/v0/health", serde_json::json!({"health":"ok"})),
            ("/api/v0/status", serde_json::json!({"status":"ok"})),
            (
                "/api/v0/version",
                serde_json::json!({"version":crate::build_info::version()}),
            ),
        ] {
            let (status, _, body) = request(router.clone(), path, "GET").await;
            assert_eq!(status, 200, "{path}");
            assert_eq!(body, expected, "{path}");
        }
    }

    #[tokio::test]
    async fn discord_roles_routes_require_discord_roles_service() {
        let service = DiscordRolesService::new(
            Default::default(),
            serenity::http::Http::new("test-token"),
            1200,
        )
        .await;
        let disabled_router = router(None);
        let enabled_router = router(Some(Arc::new(service)));

        for path in [
            "/api/v0/discord/roles/guilds",
            "/api/v0/discord/roles/guilds/missing/categories",
            "/api/v0/discord/roles/guilds/missing/categories/games/roles",
        ] {
            let (status, _, body) = request(disabled_router.clone(), path, "GET").await;
            assert_eq!(status, 404, "{path}");
            assert_eq!(body["error"], "not_found", "{path}");

            let (status, _, body) = request(enabled_router.clone(), path, "GET").await;
            assert_eq!(status, 200, "{path}");
            assert_eq!(body, serde_json::json!([]), "{path}");
        }
    }

    #[tokio::test]
    async fn returns_status_as_json_object() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::create_dir(root.join("minecraft_servers")).unwrap();
        std::fs::write(
            root.join("minecraft_servers/survival.yaml"),
            include_str!(
                "../resources_data/examples/minecraft_servers/minecraft_server.example.yaml"
            ),
        )
        .unwrap();
        let yaml = std::fs::read_to_string(root.join("minecraft_servers/survival.yaml")).unwrap();
        std::fs::write(
            root.join("minecraft_servers/private.yaml"),
            yaml.replace("survival", "private")
                .replace("published: true", "published: false"),
        )
        .unwrap();
        let app = router_with_maps(None, root, root);
        let base = "/api/v0/shared/minecraft/servers";
        for (suffix, expected) in [
            ("list", serde_json::json!({"servers":["survival"]})),
            (
                "status",
                serde_json::json!({"survival":{"status":"unknown"}}),
            ),
            (
                "survival/yaml",
                serde_json::json!({"slug":"survival","name":"Survival","description":"Vanilla survival with friends.","host":"mc.example.com","port":25565}),
            ),
        ] {
            let (code, _, value) = request(app.clone(), &format!("{base}/{suffix}"), "GET").await;
            assert_eq!(code, 200);
            assert_eq!(value, expected);
        }
        assert_eq!(
            request(app.clone(), &format!("{base}/survival/preview"), "GET")
                .await
                .0,
            404
        );
        let previews = root.join("minecraft_servers_previews");
        std::fs::create_dir(&previews).unwrap();
        for slug in ["private", "survival"] {
            std::fs::write(previews.join(format!("{slug}.webp")), b"webp").unwrap();
        }
        for suffix in ["yaml", "status", "preview"] {
            assert_eq!(
                request(app.clone(), &format!("{base}/private/{suffix}"), "GET")
                    .await
                    .0,
                404
            );
        }
        for suffix in ["", "/list", "/survival"] {
            assert_eq!(
                request(
                    app.clone(),
                    &format!("/api/v0/status/minecraft/servers{suffix}"),
                    "GET"
                )
                .await
                .0,
                404
            );
        }
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("{base}/survival/preview"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(
            response.headers()["x-accel-redirect"],
            "/_internal/minecraft-server-previews/survival.webp"
        );
        assert_eq!(response.headers()[CONTENT_TYPE], "image/webp");
        let (status, content_type, body) = request(
            app,
            "/api/v0/shared/minecraft/servers/survival/status",
            "GET",
        )
        .await;
        assert_eq!(status, 200);
        assert!(content_type.starts_with("application/json"));
        assert_eq!(body, serde_json::json!({"status":"unknown"}));
    }

    #[tokio::test]
    async fn unknown_slug_is_json_not_found() {
        let (status, content_type, body) = request(
            router(None),
            "/api/v0/shared/minecraft/servers/missing/status",
            "GET",
        )
        .await;
        assert_eq!(status, 404);
        assert!(content_type.starts_with("application/json"));
        assert_eq!(
            body,
            serde_json::json!({"error":"not_found","message":"server 'missing' not found"})
        );
    }

    #[tokio::test]
    async fn unknown_route_is_json_not_found() {
        let (status, content_type, body) = request(router(None), "/does-not-exist", "GET").await;
        assert_eq!(status, 404);
        assert!(content_type.starts_with("application/json"));
        assert_eq!(
            body,
            serde_json::json!({"error":"not_found","message":"route not found"})
        );
    }

    #[tokio::test]
    async fn wrong_method_is_json_method_not_allowed() {
        let (status, content_type, body) = request(
            router(None),
            "/api/v0/shared/minecraft/servers/survival/status",
            "POST",
        )
        .await;
        assert_eq!(status, 405);
        assert!(content_type.starts_with("application/json"));
        assert_eq!(
            body,
            serde_json::json!({"error":"method_not_allowed","message":"method not allowed"})
        );
    }
}
