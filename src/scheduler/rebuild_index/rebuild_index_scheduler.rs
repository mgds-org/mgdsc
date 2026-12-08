use std::error::Error;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use tokio::task::JoinHandle;
use tokio::time::{self, MissedTickBehavior};
use tracing::info;

pub type RebuildError = Box<dyn Error + Send + Sync>;
pub type RebuildFuture<'a> = Pin<Box<dyn Future<Output = Result<(), RebuildError>> + Send + 'a>>;

pub trait IndexRebuildable: Send + Sync + 'static {
    fn rebuild_index(&self) -> RebuildFuture<'_>;
    fn rebuild_index_duration_in_seconds(&self) -> u64;
}

pub struct RebuildIndexScheduler {
    servers_to_rebuild: Vec<Arc<dyn IndexRebuildable>>,
}

impl RebuildIndexScheduler {
    pub fn new(servers_to_rebuild: Vec<Arc<dyn IndexRebuildable>>) -> Self {
        Self { servers_to_rebuild }
    }

    /// Starts one independent task per server. A zero interval is rejected before
    /// any tasks are started. Abort the returned handles to stop the tasks.
    pub fn start_rebuild_index_thread(&self) -> Result<Vec<JoinHandle<()>>, &'static str> {
        info!("starting index rebuild scheduler");

        let intervals: Vec<_> = self
            .servers_to_rebuild
            .iter()
            .map(|server| server.rebuild_index_duration_in_seconds())
            .collect();
        if intervals.contains(&0) {
            return Err("index rebuild interval must be greater than zero");
        }

        Ok(self
            .servers_to_rebuild
            .iter()
            .zip(intervals)
            .map(|(server, seconds)| {
                let server = Arc::clone(server);
                tokio::spawn(async move {
                    let duration = Duration::from_secs(seconds);
                    let mut interval = time::interval(duration);
                    interval.set_missed_tick_behavior(MissedTickBehavior::Skip);
                    loop {
                        interval.tick().await;
                        if let Err(err) = server.rebuild_index().await {
                            tracing::error!(error = %err, "Failed to rebuild index");
                        }
                    }
                })
            })
            .collect())
    }
}
