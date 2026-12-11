use std::collections::HashMap;
use std::error::Error;
use std::future::Future;
use std::io;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use tokio::task::{Id, JoinSet};
use tokio::time::{self, Instant, MissedTickBehavior};
use tracing::{debug, error, warn};

pub type RebuildError = Box<dyn Error + Send + Sync>;
pub type RebuildFuture<'a> = Pin<Box<dyn Future<Output = Result<(), RebuildError>> + Send + 'a>>;

pub trait IndexRebuildable: Send + Sync + 'static {
    fn rebuild_index(&self) -> RebuildFuture<'_>;
    fn rebuild_index_duration_in_seconds(&self) -> u64;
}

pub struct RebuildIndexScheduler {
    services: Vec<(&'static str, Arc<dyn IndexRebuildable>)>,
}

pub struct RebuildTasks {
    tasks: JoinSet<()>,
    names: HashMap<Id, &'static str>,
}

impl RebuildTasks {
    /// Reports the first unexpected worker exit. Dropping this supervisor
    /// aborts its remaining workers.
    pub async fn wait_for_exit(&mut self) -> io::Error {
        match self.tasks.join_next_with_id().await {
            Some(Ok((id, ()))) => io::Error::other(format!(
                "index worker {} exited unexpectedly",
                self.names[&id]
            )),
            Some(Err(error)) => io::Error::other(format!(
                "index worker {} terminated: {error}",
                self.names[&error.id()]
            )),
            None => std::future::pending().await,
        }
    }
}

impl RebuildIndexScheduler {
    pub fn new(services: Vec<(&'static str, Arc<dyn IndexRebuildable>)>) -> Self {
        Self { services }
    }

    pub fn start(self) -> io::Result<RebuildTasks> {
        let mut tasks = JoinSet::new();
        let mut names = HashMap::new();
        let intervals: Vec<_> = self
            .services
            .iter()
            .map(|(_, service)| service.rebuild_index_duration_in_seconds())
            .collect();
        for ((name, _), seconds) in self.services.iter().zip(&intervals) {
            if *seconds == 0 {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!("index worker {name} needs an interval greater than zero"),
                ));
            }
        }

        for ((name, service), seconds) in self.services.into_iter().zip(intervals) {
            let task = tasks.spawn(rebuild_loop(name, service, Duration::from_secs(seconds)));
            names.insert(task.id(), name);
        }

        Ok(RebuildTasks { tasks, names })
    }
}

async fn rebuild_loop(name: &'static str, service: Arc<dyn IndexRebuildable>, period: Duration) {
    let mut interval = time::interval(period);
    interval.set_missed_tick_behavior(MissedTickBehavior::Skip);
    let started = Instant::now();
    let mut last_success = None;
    let stale_after = period.saturating_mul(2);

    loop {
        interval.tick().await;
        let deadline = stale_after.saturating_sub(last_success.unwrap_or(started).elapsed());
        let rebuild = service.rebuild_index();
        tokio::pin!(rebuild);
        let result = tokio::select! {
            result = &mut rebuild => result,
            () = time::sleep(deadline) => {
                warn!(
                    service = name,
                    ready = last_success.is_some(),
                    snapshot_age_seconds = ?last_success.map(|at| at.elapsed().as_secs()),
                    "Index refresh is overdue"
                );
                rebuild.await
            }
        };

        match result {
            Ok(()) => {
                last_success = Some(Instant::now());
                debug!(service = name, "Index refresh completed");
            }
            Err(error) => error!(
                service = name,
                %error,
                ready = last_success.is_some(),
                snapshot_age_seconds = ?last_success.map(|at| at.elapsed().as_secs()),
                stale = last_success.unwrap_or(started).elapsed() >= stale_after,
                "Index refresh failed"
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use tokio::sync::Notify;

    use super::*;

    #[derive(Default)]
    struct MockRebuild {
        attempts: AtomicUsize,
        retried: Notify,
        panic: bool,
    }

    impl IndexRebuildable for MockRebuild {
        fn rebuild_index(&self) -> RebuildFuture<'_> {
            Box::pin(async {
                assert!(!self.panic, "worker panic");
                if self.attempts.fetch_add(1, Ordering::Relaxed) == 0 {
                    return Err(io::Error::other("temporary failure").into());
                }
                self.retried.notify_one();
                Ok(())
            })
        }

        fn rebuild_index_duration_in_seconds(&self) -> u64 {
            1
        }
    }

    #[tokio::test]
    async fn retries_a_failed_rebuild_without_stopping_the_worker() {
        let service = Arc::new(MockRebuild::default());
        let mut tasks = RebuildIndexScheduler::new(vec![("test", service.clone())])
            .start()
            .unwrap();

        tokio::select! {
            result = time::timeout(Duration::from_secs(5), service.retried.notified()) => result.unwrap(),
            error = tasks.wait_for_exit() => panic!("{error}"),
        }
        assert_eq!(service.attempts.load(Ordering::Relaxed), 2);
    }

    #[tokio::test]
    async fn reports_a_panicked_worker_by_name() {
        let service = Arc::new(MockRebuild {
            panic: true,
            ..MockRebuild::default()
        });
        let mut tasks = RebuildIndexScheduler::new(vec![("test", service)])
            .start()
            .unwrap();
        let error = time::timeout(Duration::from_secs(5), tasks.wait_for_exit())
            .await
            .unwrap();
        assert!(
            error.to_string().contains("index worker test terminated"),
            "{error}"
        );
    }
}
