use std::collections::HashMap;
use std::sync::{Arc, RwLock};
use tokio::sync::Mutex;

use serde::Serialize;
use tokio::net::TcpStream;
use tracing::{debug, info, warn};

use crate::config::ConfigMinecraftServersStatusChecker;
use crate::scheduler::rebuild_index::rebuild_index_scheduler::{IndexRebuildable, RebuildFuture};

pub trait MinecraftServerStatusCheckerInfoProvider: Send + Sync {
    fn get_status_by_slug(&self, slug: &str) -> Option<MinecraftServerStatus>;
    fn get_all_statuses(&self) -> HashMap<String, MinecraftServerStatus>;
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
    server_stats_index: RwLock<HashMap<String, MinecraftServerStatus>>,
    config: ConfigMinecraftServersStatusChecker,
    rebuild_lock: Mutex<()>,
}

impl MinecraftServerStatusCheckerInfoProvider for MinecraftServerStatusChecker {
    fn get_status_by_slug(&self, slug: &str) -> Option<MinecraftServerStatus> {
        self.server_stats_index.read().unwrap().get(slug).copied()
    }

    fn get_all_statuses(&self) -> HashMap<String, MinecraftServerStatus> {
        self.server_stats_index.read().unwrap().clone()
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
            self.rebuild_statues_index().await;
            Ok(())
        })
    }

    fn rebuild_index_duration_in_seconds(&self) -> u64 {
        self.config.check_duration_in_seconds
    }
}

impl MinecraftServerStatusChecker {
    pub fn new(config: ConfigMinecraftServersStatusChecker) -> Arc<Self> {
        let initial_statuses = config
            .minecraft_server_to_check
            .iter()
            .map(|server| (server.slug.clone(), MinecraftServerStatus::Unknown {}))
            .collect();
        Arc::new(Self {
            server_stats_index: RwLock::new(initial_statuses),
            config,
            rebuild_lock: Mutex::new(()),
        })
    }

    /// Marks a server as intentionally shut down until it responds again.
    pub fn mark_shutdown(&self, slug: &str) {
        self.server_stats_index
            .write()
            .unwrap()
            .insert(slug.to_string(), MinecraftServerStatus::Shutdown {});
    }

    async fn check_server_status(&self, host: &str, port: u16) -> bool {
        debug!("start checking {}:{}", host, port);

        match TcpStream::connect((host, port)).await {
            Ok(stream) => {
                drop(stream);
                true
            }
            Err(error) => {
                debug!("connection to {}:{} failed: {}", host, port, error);
                false
            }
        }
    }

    async fn rebuild_statues_index(&self) {
        let _guard = self.rebuild_lock.lock().await;

        let servers: Vec<(String, String, u16, bool)> = self
            .config
            .minecraft_server_to_check
            .iter()
            .map(|server| {
                (
                    server.slug.clone(),
                    server.host.clone(),
                    server.port,
                    server.must_work,
                )
            })
            .collect();

        for (slug, host, port, must_work) in servers {
            let online = self.check_server_status(&host, port).await;
            let previous = self.server_stats_index.read().unwrap().get(&slug).copied();

            let status = if online {
                info!("Minecraft server {} is online", slug);
                MinecraftServerStatus::Online {}
            } else if previous == Some(MinecraftServerStatus::Shutdown {}) {
                MinecraftServerStatus::Shutdown {}
            } else {
                if previous != Some(MinecraftServerStatus::Offline {}) && must_work {
                    warn!(
                        "Minecraft server {} ({}:{}) is offline but must work",
                        slug, host, port
                    );
                }
                MinecraftServerStatus::Offline {}
            };

            self.server_stats_index
                .write()
                .unwrap()
                .insert(slug, status);
        }
    }
}
