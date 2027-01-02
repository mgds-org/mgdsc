use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

use futures_util::{StreamExt, stream};
use serde::Serialize;
use tokio::net::TcpStream;
use tokio::sync::Mutex;
use tokio::time;
use tracing::{debug, info, warn};

use super::minecraft_servers_service::MinecraftServersService;
use crate::domain::shared_content::minecraft_server::MinecraftServer;
use crate::scheduler::rebuild_index::rebuild_index_scheduler::{IndexRebuildable, RebuildFuture};

use super::server_list_ping::query_status;
pub use super::server_list_ping::{
    MinecraftServerPlayers, MinecraftServerVersion, ServerStatusInfo,
};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "status", rename_all = "lowercase")]
pub enum MinecraftServerStatus {
    Unknown {},
    /// The configured address accepted a TCP connection. Version and player
    /// counts are present when the server answered the Server List Ping status
    /// request and included them in its response.
    Online {
        #[serde(skip_serializing_if = "Option::is_none")]
        version: Option<MinecraftServerVersion>,
        #[serde(skip_serializing_if = "Option::is_none")]
        players: Option<MinecraftServerPlayers>,
    },
    Offline {},
    Shutdown {},
}

pub struct MinecraftServerStatusChecker {
    service: Arc<MinecraftServersService>,
    interval: u64,
    rebuild_lock: Mutex<()>,
}
impl IndexRebuildable for MinecraftServerStatusChecker {
    fn rebuild_index(&self) -> RebuildFuture<'_> {
        Box::pin(async move {
            self.rebuild_statuses_index().await;

            Ok(())
        })
    }

    fn rebuild_index_duration_in_seconds(&self) -> u64 {
        self.interval
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum ServerProbe {
    Offline,
    Online(ServerStatusInfo),
}

impl MinecraftServerStatusChecker {
    const MAX_CONCURRENT_CHECKS: usize = 8;
    const CONNECTION_TIMEOUT: Duration = Duration::from_secs(3);
    const STATUS_TIMEOUT: Duration = Duration::from_secs(3);

    pub fn new(service: Arc<MinecraftServersService>, interval: u64) -> Self {
        Self {
            service,
            interval,
            rebuild_lock: Mutex::new(()),
        }
    }
    pub fn mark_shutdown(&self, slug: &str) {
        let mut c = self.service.catalog.write().unwrap();
        if c.servers.contains_key(slug) {
            Arc::make_mut(&mut c.statuses).insert(slug.into(), MinecraftServerStatus::Shutdown {});
        }
    }
    async fn probe_server(host: &str, port: u16) -> ServerProbe {
        debug!("Checking Minecraft server {}:{}", host, port);

        let mut stream =
            match time::timeout(Self::CONNECTION_TIMEOUT, TcpStream::connect((host, port))).await {
                Ok(Ok(stream)) => stream,
                Ok(Err(e)) => {
                    debug!("Connection to {}:{} failed: {}", host, port, e);
                    return ServerProbe::Offline;
                }
                Err(_) => {
                    debug!("Connection to {}:{} timed out", host, port);
                    return ServerProbe::Offline;
                }
            };

        let info = match time::timeout(Self::STATUS_TIMEOUT, query_status(&mut stream, host, port))
            .await
        {
            Ok(Ok(info)) => info,
            Ok(Err(e)) => {
                debug!("Status query to {}:{} failed: {}", host, port, e);
                ServerStatusInfo::default()
            }
            Err(_) => {
                debug!("Status query to {}:{} timed out", host, port);
                ServerStatusInfo::default()
            }
        };

        ServerProbe::Online(info)
    }

    async fn rebuild_statuses_index(&self) {
        let _guard = self.rebuild_lock.lock().await;

        let servers = self.service.catalog.read().unwrap().servers.clone();
        let results = Self::run_checks(servers.into_values().map(Self::probe)).await;
        let mut catalog = self.service.catalog.write().unwrap();
        for (server, probe) in results {
            // Only commit results for the exact record that initiated this probe.
            if !catalog
                .servers
                .get(&server.slug)
                .is_some_and(|current| Arc::ptr_eq(current, &server))
            {
                continue;
            }
            let index = &mut catalog.statuses;
            let previous = index.get(&server.slug).cloned();

            let status = match probe {
                ServerProbe::Online(info) => MinecraftServerStatus::Online {
                    version: info.version,
                    players: info.players,
                },
                ServerProbe::Offline if previous == Some(MinecraftServerStatus::Shutdown {}) => {
                    MinecraftServerStatus::Shutdown {}
                }
                ServerProbe::Offline => MinecraftServerStatus::Offline {},
            };

            // Avoid unnecessary writes and repeated log messages.
            if previous.as_ref() == Some(&status) {
                continue;
            }

            match &status {
                MinecraftServerStatus::Online { .. } => {
                    info!("Minecraft server {} is online", server.slug);
                }
                MinecraftServerStatus::Offline { .. } if server.must_work => {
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
    async fn probe(server: Arc<MinecraftServer>) -> (Arc<MinecraftServer>, ServerProbe) {
        let probe = Self::probe_server(&server.host, server.port).await;
        (server, probe)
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
    use crate::services::minecraft_servers::server_list_ping::spawn_status_responder;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tokio::net::TcpListener;

    const STATUS_JSON: &str =
        r#"{"version":{"name":"Paper 1.20.4","protocol":765},"players":{"online":7,"max":20}}"#;

    fn checker(slug: &str, port: u16) -> MinecraftServerStatusChecker {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("minecraft_servers");
        std::fs::create_dir(&root).unwrap();
        std::fs::write(root.join(format!("{slug}.yaml")),format!("slug: {slug}\nname: Test\ndescription: Test\nhost: 127.0.0.1\nport: {port}\npublished: true\nmustWork: true")).unwrap();
        MinecraftServerStatusChecker::new(Arc::new(MinecraftServersService::new(dir.path())), 20)
    }
    #[tokio::test]
    async fn reload_preserves_status_and_monitors_hidden_servers() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("minecraft_servers");
        std::fs::create_dir(&folder).unwrap();
        let file = folder.join("local.yaml");
        let service = Arc::new(MinecraftServersService::new(dir.path()));
        let checker = MinecraftServerStatusChecker::new(service.clone(), 30);
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let write = |published: bool, must_work: bool, port: u16| {
            std::fs::write(&file,format!("slug: local\nname: Local\ndescription: Test\nhost: 127.0.0.1\nport: {port}\npublished: {published}\nmustWork: {must_work}")).unwrap()
        };
        for published in [true, false] {
            for must_work in [true, false] {
                write(published, must_work, port);
                service.rebuild_index().await.unwrap();
                assert_eq!(service.status("local").is_some(), published);
                assert_eq!(service.statuses().contains_key("local"), published);
                assert_eq!(
                    service.catalog.read().unwrap().servers["local"].must_work,
                    must_work
                );
                checker.mark_shutdown("local");
                service.rebuild_index().await.unwrap();
                assert_eq!(
                    service.catalog.read().unwrap().statuses["local"],
                    MinecraftServerStatus::Shutdown {}
                );
            }
        }
        let responder = spawn_status_responder(listener, STATUS_JSON);
        checker.rebuild_index().await.unwrap();
        assert!(matches!(
            service.catalog.read().unwrap().statuses["local"],
            MinecraftServerStatus::Online { .. }
        ));
        responder.abort();
        write(true, true, port);
        service.rebuild_index().await.unwrap();
        assert!(matches!(
            service.status("local"),
            Some(MinecraftServerStatus::Online { .. })
        ));
        let delayed = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        write(true, true, delayed.local_addr().unwrap().port());
        service.rebuild_index().await.unwrap();
        assert_eq!(
            service.status("local"),
            Some(MinecraftServerStatus::Unknown {})
        );
        let change = async {
            let (socket, _) = delayed.accept().await.unwrap();
            write(true, true, 1);
            service.rebuild_index().await.unwrap();
            drop(socket);
        };
        let (result, ()) = tokio::join!(checker.rebuild_index(), change);
        result.unwrap();
        assert_eq!(
            service.status("local"),
            Some(MinecraftServerStatus::Unknown {})
        );
        std::fs::remove_file(file).unwrap();
        service.rebuild_index().await.unwrap();
        assert!(service.catalog.read().unwrap().statuses.is_empty());
    }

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
    async fn polls_servers_and_reports_version_and_player_counts() {
        let online = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let port = online.local_addr().unwrap().port();
        let responder = spawn_status_responder(online, STATUS_JSON);

        let checker = checker("online", port);
        let previous = checker.service.catalog.read().unwrap().statuses.clone();
        checker.rebuild_index().await.unwrap();

        assert_eq!(previous["online"], MinecraftServerStatus::Unknown {});
        assert_eq!(
            checker.service.status("online"),
            Some(MinecraftServerStatus::Online {
                version: Some(MinecraftServerVersion {
                    name: "Paper 1.20.4".to_owned(),
                    protocol: Some(765),
                }),
                players: Some(MinecraftServerPlayers { online: 7, max: 20 })
            })
        );

        responder.abort();
    }

    #[tokio::test]
    async fn keeps_shutdown_until_server_accepts_connections_again() {
        let stopped = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let stopped_address = stopped.local_addr().unwrap();
        drop(stopped);

        let checker = checker("stopped", stopped_address.port());
        checker.mark_shutdown("stopped");
        checker.rebuild_index().await.unwrap();
        assert_eq!(
            checker.service.status("stopped"),
            Some(MinecraftServerStatus::Shutdown {})
        );

        let restarted = TcpListener::bind(stopped_address).await.unwrap();
        let responder = spawn_status_responder(restarted, STATUS_JSON);
        checker.rebuild_index().await.unwrap();
        assert_eq!(
            checker.service.status("stopped"),
            Some(MinecraftServerStatus::Online {
                version: Some(MinecraftServerVersion {
                    name: "Paper 1.20.4".to_owned(),
                    protocol: Some(765),
                }),
                players: Some(MinecraftServerPlayers { online: 7, max: 20 })
            })
        );

        let stable = checker.service.catalog.read().unwrap().statuses.clone();
        checker.rebuild_index().await.unwrap();
        assert!(Arc::ptr_eq(
            &stable,
            &checker.service.catalog.read().unwrap().statuses.clone()
        ));

        responder.abort();
    }

    #[tokio::test]
    async fn server_without_status_response_is_still_online() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let server_task = tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                drop(stream);
            }
        });

        let checker = checker("online", port);
        checker.rebuild_index().await.unwrap();
        assert_eq!(
            checker.service.status("online"),
            Some(MinecraftServerStatus::Online {
                version: None,
                players: None
            })
        );

        server_task.abort();
    }

    #[test]
    fn serializes_online_status_with_and_without_version_and_players() {
        assert_eq!(
            serde_json::to_value(MinecraftServerStatus::Online {
                version: None,
                players: None
            })
            .unwrap(),
            serde_json::json!({"status": "online"})
        );
        assert_eq!(
            serde_json::to_value(MinecraftServerStatus::Online {
                version: Some(MinecraftServerVersion {
                    name: "Paper 1.20.4".to_owned(),
                    protocol: Some(765),
                }),
                players: Some(MinecraftServerPlayers { online: 7, max: 20 })
            })
            .unwrap(),
            serde_json::json!({
                "status": "online",
                "version": {"name": "Paper 1.20.4", "protocol": 765},
                "players": {"online": 7, "max": 20}
            })
        );
        assert_eq!(
            serde_json::to_value(MinecraftServerStatus::Online {
                version: Some(MinecraftServerVersion {
                    name: "Vanilla 1.21".to_owned(),
                    protocol: None,
                }),
                players: None
            })
            .unwrap(),
            serde_json::json!({
                "status": "online",
                "version": {"name": "Vanilla 1.21"}
            })
        );
        assert_eq!(
            serde_json::to_value(MinecraftServerStatus::Offline {}).unwrap(),
            serde_json::json!({"status": "offline"})
        );
    }
}
