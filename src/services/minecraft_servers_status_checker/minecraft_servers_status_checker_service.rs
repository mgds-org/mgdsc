use std::collections::HashMap;
use std::sync::{Arc, RwLock};
use std::time::Duration;
use tokio::sync::Mutex;

use serde::Serialize;
use tokio::net::TcpStream;
use tokio::time;
use tracing::{debug, info, warn};

use crate::config::ConfigMinecraftServersStatusChecker;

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

impl MinecraftServerStatusChecker {
    pub fn new(config: ConfigMinecraftServersStatusChecker) -> Arc<Self> {
        let initial_statuses = config
            .minecraft_server_to_check
            .iter()
            .map(|server| (server.slug.clone(), MinecraftServerStatus::Unknown {}))
            .collect();
        let service = Arc::new(Self {
            server_stats_index: RwLock::new(initial_statuses),
            config,
            rebuild_lock: Mutex::new(()),
        });

        Arc::clone(&service).start_thread_for_check();
        service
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

                    self.server_stats_index.write().unwrap().insert(slug, status);
                }
            
    }


    fn start_thread_for_check(self: Arc<Self>) {
        let check_duration = self.config.check_duration_in_seconds;

        tokio::spawn(async move {
            info!("Minecraft servers status checker started.");

            // Check immediately, then repeat at the configured interval.
            let mut interval = time::interval(Duration::from_secs(check_duration.max(1)));
            loop {
                interval.tick().await;
                self.rebuild_statues_index().await;
            }
        });
    }
}
