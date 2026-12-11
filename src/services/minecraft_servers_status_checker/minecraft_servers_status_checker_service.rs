use std::collections::HashMap;
use std::future::Future;
use std::sync::{Arc, RwLock};
use std::time::Duration;

use futures_util::{StreamExt, stream};
use serde::Serialize;
use tokio::net::TcpStream;
use tokio::sync::Mutex;
use tokio::time;
use tracing::{debug, info, warn};

use crate::config::{ConfigMinecraftServersStatusChecker, MinecraftServerToCheck};
use crate::scheduler::rebuild_index::rebuild_index_scheduler::{IndexRebuildable, RebuildFuture};

pub trait MinecraftServerStatusCheckerInfoProvider: Send + Sync {
    fn get_status_by_slug(&self, slug: &str) -> Option<MinecraftServerStatus>;
    fn get_all_statuses(&self) -> Arc<HashMap<String, MinecraftServerStatus>>;
    fn get_configured_slugs(&self) -> Arc<Vec<String>>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(tag = "status", rename_all = "lowercase")]
pub enum MinecraftServerStatus {
    Unknown {},
    /// The configured address accepted a TCP connection.
    Online {},
    Offline {},
    Shutdown {},
}

pub struct MinecraftServerStatusChecker {
    server_stats_index: RwLock<Arc<HashMap<String, MinecraftServerStatus>>>,
    config: ConfigMinecraftServersStatusChecker,
    configured_slugs: Arc<Vec<String>>,
    rebuild_lock: Mutex<()>,
}

impl MinecraftServerStatusCheckerInfoProvider for MinecraftServerStatusChecker {
    fn get_status_by_slug(&self, slug: &str) -> Option<MinecraftServerStatus> {
        self.server_stats_index.read().unwrap().get(slug).copied()
    }

    fn get_all_statuses(&self) -> Arc<HashMap<String, MinecraftServerStatus>> {
        Arc::clone(&self.server_stats_index.read().unwrap())
    }

    fn get_configured_slugs(&self) -> Arc<Vec<String>> {
        Arc::clone(&self.configured_slugs)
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
    const MAX_CONCURRENT_CHECKS: usize = 8;
    const CONNECTION_TIMEOUT: Duration = Duration::from_secs(3);

    pub fn new(config: ConfigMinecraftServersStatusChecker) -> Arc<Self> {
        let initial_statuses = config
            .minecraft_server_to_check
            .iter()
            .map(|server| (server.slug.clone(), MinecraftServerStatus::Unknown {}))
            .collect();
        let configured_slugs = config
            .minecraft_server_to_check
            .iter()
            .map(|server| server.slug.clone())
            .collect();
        Arc::new(Self {
            server_stats_index: RwLock::new(Arc::new(initial_statuses)),

            config,
            configured_slugs: Arc::new(configured_slugs),
            rebuild_lock: Mutex::new(()),
        })
    }

    /// Marks a server as intentionally shut down until it responds again.
    pub fn mark_shutdown(&self, slug: &str) {
        let mut index = self.server_stats_index.write().unwrap();

        Arc::make_mut(&mut *index).insert(slug.to_string(), MinecraftServerStatus::Shutdown {});
    }

    async fn check_server_status(host: &str, port: u16) -> bool {
        debug!("Checking Minecraft server {}:{}", host, port);

        match time::timeout(Self::CONNECTION_TIMEOUT, TcpStream::connect((host, port))).await {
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

        let checks = self
            .config
            .minecraft_server_to_check
            .iter()
            .map(Self::probe);
        let results = Self::run_checks(checks).await;

        // Read the current index after polling so concurrent shutdown marks
        // are preserved when a probe fails.
        let mut index = self.server_stats_index.write().unwrap();
        for (server, online) in results {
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

            Arc::make_mut(&mut *index).insert(server.slug.clone(), status);
        }
    }
    async fn probe(server: &MinecraftServerToCheck) -> (&MinecraftServerToCheck, bool) {
        let online = Self::check_server_status(&server.host, server.port).await;
        (server, online)
    }

    async fn run_checks<T>(checks: impl IntoIterator<Item = impl Future<Output = T>>) -> Vec<T> {
        stream::iter(checks)
            .buffer_unordered(Self::MAX_CONCURRENT_CHECKS)
            .collect()
            .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tokio::net::TcpListener;

    #[tokio::test]
    async fn polls_at_most_eight_checks_at_a_time() {
        let started = AtomicUsize::new(0);
        let gate = tokio::sync::Semaphore::new(0);
        let checks = (0..10).map(|_| async {
            started.fetch_add(1, Ordering::Relaxed);
            gate.acquire().await.unwrap().forget();
        });
        let polling = MinecraftServerStatusChecker::run_checks(checks);
        let release = async {
            while started.load(Ordering::Relaxed) < 8 {
                tokio::task::yield_now().await;
            }
            assert_eq!(started.load(Ordering::Relaxed), 8);
            gate.add_permits(10);
        };
        let (completed, ()) = time::timeout(Duration::from_secs(1), async {
            tokio::join!(polling, release)
        })
        .await
        .unwrap();
        assert_eq!(completed.len(), 10);
    }

    #[tokio::test]
    async fn polls_tcp_and_keeps_shutdown_until_server_accepts_connections() {
        let online = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let stopped = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let stopped_address = stopped.local_addr().unwrap();
        drop(stopped);

        let server = |slug: &str, port| MinecraftServerToCheck {
            slug: slug.to_owned(),
            host: "127.0.0.1".to_owned(),
            port,
            must_work: true,
        };
        let checker = MinecraftServerStatusChecker::new(ConfigMinecraftServersStatusChecker {
            check_duration_in_seconds: 20,
            minecraft_server_to_check: vec![
                server("online", online.local_addr().unwrap().port()),
                server("stopped", stopped_address.port()),
            ],
        });
        checker.mark_shutdown("stopped");
        let previous = checker.get_all_statuses();
        checker.rebuild_index().await.unwrap();
        assert_eq!(previous["online"], MinecraftServerStatus::Unknown {});
        assert_eq!(
            checker.get_status_by_slug("online"),
            Some(MinecraftServerStatus::Online {})
        );
        assert_eq!(
            checker.get_status_by_slug("stopped"),
            Some(MinecraftServerStatus::Shutdown {})
        );

        let _restarted = TcpListener::bind(stopped_address).await.unwrap();
        checker.rebuild_index().await.unwrap();
        assert_eq!(
            checker.get_status_by_slug("stopped"),
            Some(MinecraftServerStatus::Online {})
        );
        let stable = checker.get_all_statuses();
        checker.rebuild_index().await.unwrap();
        assert!(Arc::ptr_eq(&stable, &checker.get_all_statuses()));
    }
}
