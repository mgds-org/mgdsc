use crate::domain::shared_content::instruction::Instruction;
use crate::domain::shared_content::minecraft_world::MinecraftWorld;
use crate::resources::resources_base_path::ResourcesBasePath;
mod build_info;
mod envs;

mod config;
mod domain;
mod http;
mod resources;
mod scheduler;
#[allow(dead_code)]
mod services;

use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;

use tracing::{error, info};

use resources::{ResourceRoots, ResourcesUnpacker};

use crate::config::ConfigLoader;

use crate::domain::shared_content::{
    content_store::ContentStore, minecraft_map::MinecraftMap,
    minecraft_screenshot::MinecraftScreenshot,
};
use crate::http::init_http::init_http;
use crate::scheduler::rebuild_index::rebuild_index_scheduler::{
    IndexRebuildable, RebuildIndexScheduler,
};
use crate::services::discord_roles::discord_roles_service::DiscordRolesService;
use crate::services::minecraft_servers::{
    minecraft_servers_service::MinecraftServersService,
    minecraft_servers_status_checker::MinecraftServerStatusChecker,
};
use crate::services::shared_content::minecraft_maps_service::MinecraftMapsService;
use crate::services::shared_content::minecraft_screenshots_service::MinecraftScreenshotsService;

const MGDS_LOGO: &str = include_str!("logo.txt");

#[tokio::main]
async fn main() -> ExitCode {
    tracing_subscriber::fmt::init();

    println!("{}", MGDS_LOGO);

    match run().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            error!("mgdsc: {error}");
            ExitCode::FAILURE
        }
    }
}

async fn run() -> Result<(), Box<dyn std::error::Error>> {
    info!("mgdsc: {}", build_info::version());

    // init config
    let config_path = envs::Envs::MgdscConfig.get_env_val();
    let config_path: Option<PathBuf> = config_path.map(PathBuf::from);

    let config = ConfigLoader::new().load(config_path.as_ref())?;

    // init fs infra for resources.
    let roots = ResourceRoots::new(
        &config.resources.content_base_path,
        &config.resources.shared_base_path,
        &config.resources.examples_base_path,
        &config.resources.quarantine_base_path,
    );

    unpack_resources(&roots)?;

    // init services
    let servers = Arc::new(MinecraftServersService::new(&roots.content_root));
    let checker = Arc::new(MinecraftServerStatusChecker::new(
        servers.clone(),
        config.minecraft_servers.check_duration_in_seconds,
    ));

    let discord_roles_check_duration = config.discord_roles.check_duration_in_seconds;

    let discord_roles_service = if config.discord_roles.guilds.is_empty() {
        None
    } else {
        // check that bot token exist when role guild are configured.
        let bot_token = config
            .discord_roles
            .bot_token
            .as_deref()
            .map(str::trim)
            .filter(|token| !token.is_empty())
            .ok_or("discord_roles.botToken is required when Discord guilds are configured")?;
        let http = serenity::http::Http::new(bot_token);
        Some(Arc::new(
            DiscordRolesService::new(
                config.discord_roles.into(),
                http,
                discord_roles_check_duration,
            )
            .await,
        ))
    };

    // init services that need fs infra.
    let minecraft_maps = Arc::new(ContentStore::<MinecraftMap>::new(
        &roots.content_root,
        ResourcesBasePath::MinecraftMapMetadata,
        ".yaml",
    ));
    let minecraft_maps_service = Arc::new(MinecraftMapsService::new(minecraft_maps));
    let minecraft_worlds = Arc::new(ContentStore::<MinecraftWorld>::new(
        &roots.content_root,
        ResourcesBasePath::MinecraftWorldMetadata,
        ".yaml",
    ));
    let minecraft_worlds_service = Arc::new(
        crate::services::shared_content::minecraft_worlds_service::MinecraftWorldsService::new(
            minecraft_worlds,
        ),
    );

    let instructions = Arc::new(ContentStore::<Instruction>::new(
        &roots.content_root,
        ResourcesBasePath::InstructionsMetadata,
        ".yaml",
    ));
    let instruction_markdown = Arc::new(ContentStore::<String>::new(
        &roots.content_root,
        ResourcesBasePath::InstructionsMarkdown,
        ".md",
    ));
    let instructions_service = Arc::new(
        crate::services::shared_content::instructions_service::InstructionsService::new(
            instructions,
            instruction_markdown,
        ),
    );
    let minecraft_screenshots = Arc::new(ContentStore::<MinecraftScreenshot>::new(
        &roots.content_root,
        ResourcesBasePath::MinecraftScreenshotMetadata,
        ".yaml",
    ));
    let minecraft_screenshots_service =
        Arc::new(MinecraftScreenshotsService::new(minecraft_screenshots));

    // init schedules.

    // init rebuild_index service.
    let mut services_to_rebuild: Vec<(&str, Arc<dyn IndexRebuildable>)> = vec![
        ("minecraft_servers", servers.clone()),
        ("minecraft_server_status", checker),
        ("minecraft_maps", minecraft_maps_service.clone()),
        ("minecraft_worlds", minecraft_worlds_service.clone()),
        ("instructions", instructions_service.clone()),
        (
            "minecraft_screenshots",
            minecraft_screenshots_service.clone(),
        ),
    ];
    if let Some(service) = &discord_roles_service {
        services_to_rebuild.push(("discord_roles", service.clone()));
    }

    // init http layer.
    let svr = init_http(
        minecraft_maps_service,
        minecraft_worlds_service,
        instructions_service,
        minecraft_screenshots_service,
        &roots.shared_root,
        servers,
        discord_roles_service,
    );

    let listener = tokio::net::TcpListener::bind(("127.0.0.1", config.http.port)).await?;
    info!("Listening on http://{}", listener.local_addr()?);
    let mut rebuild_tasks = RebuildIndexScheduler::new(services_to_rebuild).start()?;
    tokio::select! {
        result = axum::serve(listener, svr) => result?,
        error = rebuild_tasks.wait_for_exit() => return Err(error.into()),
    }

    Ok(())
}

/// Creates the runtime roots and copies any packaged templates that are missing
/// or new in this build version.
fn unpack_resources(roots: &ResourceRoots) -> Result<(), Box<dyn std::error::Error>> {
    let unpacker = ResourcesUnpacker::new(build_info::version());

    if unpacker.unpack(roots)? {
        info!(
            "Unpacked resources into {} (version {})",
            roots.examples_root.display(),
            build_info::version()
        );
    } else {
        info!(
            "Resources already unpacked at {} (version {})",
            roots.examples_root.display(),
            build_info::version()
        );
    }

    Ok(())
}
