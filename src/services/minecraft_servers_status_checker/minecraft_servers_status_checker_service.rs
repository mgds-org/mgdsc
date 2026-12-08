
use std::collections::HashMap;
use std::sync::{Arc, RwLock};
use std::time::Duration;

use serde::Serialize;
use tokio::net::TcpStream;
use tokio::sync::Mutex;
use tokio::time;
use tracing::{debug, info, warn};

use crate::config::ConfigMinecraftServersStatusChecker;
use crate::scheduler::rebuild_index::rebuild_index_scheduler::{
    IndexRebuildable, RebuildFuture,
};

pub trait MinecraftServerStatusCheckerInfoProvider: Send + Sync {
    fn get_status_by_slug(&self, slug: &str) -> Option<MinecraftServerStatus>;
    fn get_all_statuses(&self) -> Arc<HashMap<String, MinecraftServerStatus>>;
    fn get_configured_slugs(&self) -> Vec<String>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(tag = "status", rename_all = "lowercase")]
pub enum MinecraftServerStatus {
    Unknown {},
    Online {},
    Offline {},
    Shutdown {},
}

pub struct MinecraftServerStatusChecker {
    server_stats_index: RwLock<Arc<HashMap<String, MinecraftServerStatus>>>,
    config: ConfigMinecraftServersStatusChecker,
    rebuild_lock: Mutex<()>,
}

impl MinecraftServerStatusCheckerInfoProvider for MinecraftServerStatusChecker {
    fn get_status_by_slug(&self, slug: &str) -> Option<MinecraftServerStatus> {
        self.server_stats_index.read().unwrap().get(slug).copied()
    }

    fn get_all_statuses(&self) -> Arc<HashMap<String, MinecraftServerStatus>> {
        Arc::clone(&self.server_stats_index.read().unwrap())
    }

    fn get_configured_slugs(&self) -> Vec<String> {
        self.config
            .minecraft_server_to_check
            .iter()
            .map(|server| server.slug.clone())
            .collect()
    }
}

impl IndexRebuildable for MinecraftServerStatusChecker {
    fn rebuild_index(&self) -> RebuildFuture<'_> {
        Box::pin(async move {
            self.rebuild_statuses_index().await;

            Ok(())
        })
    }

    fn rebuild_index_duration_in_seconds(&self) -> u64 {
        self.config.check_duration_in_seconds
    }
}

impl MinecraftServerStatusChecker {
    const CONNECTION_TIMEOUT: Duration = Duration::from_secs(3);

    pub fn new(config: ConfigMinecraftServersStatusChecker) -> Arc<Self> {
        let initial_statuses = config
            .minecraft_server_to_check
            .iter()
            .map(|server| {
                (server.slug.clone(), MinecraftServerStatus::Unknown {})
            })
            .collect();
        Arc::new(Self {
            server_stats_index: RwLock::new(Arc::new(initial_statuses)),

            config,
            rebuild_lock: Mutex::new(()),
        })
    }

    /// Marks a server as intentionally shut down until it responds again.
    pub fn mark_shutdown(&self, slug: &str) {
        let mut index = self.server_stats_index.write().unwrap();

        Arc::make_mut(&mut *index)
            .insert(slug.to_string(), MinecraftServerStatus::Shutdown {});
    }

    async fn check_server_status(host: &str, port: u16) -> bool {
        debug!("Checking Minecraft server {}:{}", host, port);

        match time::timeout(
            Self::CONNECTION_TIMEOUT,
            TcpStream::connect((host, port)),
        )
        .await
        {
            Ok(Ok(_)) => true,
            Ok(Err(e)) => {
                debug!("Connection to {}:{} failed: {}", host, port, e);
                false
            }
            Err(_) => {
                debug!("Connection to {}:{} timed out", host, port);
                false
            }
        }
    }

    async fn rebuild_statuses_index(&self) {
        let _guard = self.rebuild_lock.lock().await;

        for server in &self.config.minecraft_server_to_check {
            let online = Self::check_server_status(
                &server.host,
                server.port,
            )
            .await;

            let mut index = self.server_stats_index.write().unwrap();
            let previous = index.get(&server.slug).copied();

            let status = if online {
                MinecraftServerStatus::Online {}
            } else if previous == Some(MinecraftServerStatus::Shutdown {}) {
                MinecraftServerStatus::Shutdown {}
            } else {
                MinecraftServerStatus::Offline {}
            };

            // Avoid unnecessary writes and repeated log messages.
            if previous == Some(status) {
                continue;
            }

            match status {
                MinecraftServerStatus::Online {} => {
                    info!("Minecraft server {} is online", server.slug);
                }
                MinecraftServerStatus::Offline {} if server.must_work => {
                    warn!(
                        "Minecraft server {} ({}:{}) is offline but must work",
                        server.slug, server.host, server.port
                    );
                }
                _ => {}
            }

            Arc::make_mut(&mut *index)
                .insert(server.slug.clone(), status);
        }
    }
}
