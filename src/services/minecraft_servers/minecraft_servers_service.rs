use super::minecraft_servers_status_checker::MinecraftServerStatus;
use crate::{
    domain::shared_content::{content_store::ContentStore, minecraft_server::MinecraftServer},
    resources::resources_base_path::ResourcesBasePath,
    scheduler::rebuild_index::rebuild_index_scheduler::{IndexRebuildable, RebuildFuture},
};
use std::{
    collections::{BTreeMap, HashMap},
    path::Path,
    sync::{Arc, RwLock},
};

#[derive(Default)]
pub(super) struct Catalog {
    pub servers: BTreeMap<String, Arc<MinecraftServer>>,
    pub statuses: Arc<HashMap<String, MinecraftServerStatus>>,
}

#[derive(Clone)]
pub struct MinecraftServersService {
    store: Arc<ContentStore<MinecraftServer>>,
    pub(super) catalog: Arc<RwLock<Catalog>>,
}

impl MinecraftServersService {
    pub fn new(root: &Path) -> Self {
        let service = Self {
            store: Arc::new(ContentStore::new(
                root,
                ResourcesBasePath::MinecraftServerMetadata,
                ".yaml",
            )),
            catalog: Default::default(),
        };
        service.scan();
        service
    }

    fn scan(&self) {
        self.store.rebuild_slug_list();
        let mut servers = BTreeMap::new();
        for slug in self.store.slugs() {
            match self.store.get_by_slug(&slug) {
                Ok(Some(server)) => {
                    servers.insert(slug, Arc::new(server));
                }
                Ok(None) => {}
                Err(error) => tracing::error!(%error, "Could not index Minecraft server"),
            }
        }
        let mut catalog = self.catalog.write().unwrap();
        if catalog.servers == servers {
            return;
        }
        let mut statuses = HashMap::new();
        for (slug, server) in &mut servers {
            let mut status = MinecraftServerStatus::Unknown {};
            if let Some(old) = catalog.servers.get(slug) {
                if old.host == server.host && old.port == server.port {
                    status = catalog.statuses[slug].clone();
                }
                if old == server {
                    *server = old.clone();
                }
            }
            statuses.insert(slug.clone(), status);
        }
        *catalog = Catalog {
            servers,
            statuses: Arc::new(statuses),
        };
    }

    pub fn published(&self, slug: &str) -> Option<Arc<MinecraftServer>> {
        self.catalog
            .read()
            .unwrap()
            .servers
            .get(slug)
            .filter(|s| s.published)
            .cloned()
    }
    pub fn slugs(&self) -> Vec<String> {
        self.catalog
            .read()
            .unwrap()
            .servers
            .values()
            .filter(|s| s.published)
            .map(|s| s.slug.clone())
            .collect()
    }
    pub fn status(&self, slug: &str) -> Option<MinecraftServerStatus> {
        let c = self.catalog.read().unwrap();
        c.servers
            .get(slug)
            .filter(|s| s.published)
            .map(|_| c.statuses[slug].clone())
    }
    pub fn statuses(&self) -> HashMap<String, MinecraftServerStatus> {
        let c = self.catalog.read().unwrap();
        c.servers
            .values()
            .filter(|s| s.published)
            .map(|s| (s.slug.clone(), c.statuses[&s.slug].clone()))
            .collect()
    }
}

impl IndexRebuildable for MinecraftServersService {
    fn rebuild_index_duration_in_seconds(&self) -> u64 {
        5
    }
    fn rebuild_index(&self) -> RebuildFuture<'_> {
        let service = self.clone();
        Box::pin(async move {
            tokio::task::spawn_blocking(move || service.scan()).await?;
            Ok(())
        })
    }
}
