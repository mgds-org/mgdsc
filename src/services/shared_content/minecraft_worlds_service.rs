use std::collections::HashMap;
use std::io;
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

use crate::domain::http::api_v0_shared_minecraft_worlds_yaml_res::ApiV0SharedMinecraftWorldsYamlRes;
use crate::domain::shared_content::{content_store::ContentStore, minecraft_world::MinecraftWorld};
use crate::scheduler::rebuild_index::rebuild_index_scheduler::{IndexRebuildable, RebuildFuture};

const REFRESH_SECONDS: u64 = 5;
const MAX_SNAPSHOT_AGE: Duration = Duration::from_secs(10);

type PublicWorld = ApiV0SharedMinecraftWorldsYamlRes;

struct Catalog {
    scanned_at: Instant,
    slugs: Arc<Vec<String>>,
    worlds: HashMap<String, io::Result<Arc<PublicWorld>>>,
}

/// Publishes one snapshot for the list, metadata and archive permissions.
#[derive(Clone)]
pub struct MinecraftWorldsService {
    minecraft_worlds: Arc<ContentStore<MinecraftWorld>>,
    catalog: Arc<RwLock<Arc<Catalog>>>,
    rebuild_lock: Arc<Mutex<()>>,
}

impl MinecraftWorldsService {
    pub fn new(minecraft_worlds: Arc<ContentStore<MinecraftWorld>>) -> Self {
        let catalog = Self::scan(&minecraft_worlds, false);
        Self {
            minecraft_worlds,
            catalog: Arc::new(RwLock::new(Arc::new(catalog))),
            rebuild_lock: Arc::new(Mutex::new(())),
        }
    }

    fn scan(store: &ContentStore<MinecraftWorld>, rescan: bool) -> Catalog {
        let scanned_at = Instant::now();
        if rescan {
            store.rebuild_slug_list();
        }
        let mut slugs = Vec::new();
        let mut worlds = HashMap::new();
        for slug in store.slugs() {
            match store.get_by_slug(&slug) {
                Ok(Some(world)) if world.published() => {
                    slugs.push(slug.clone());
                    worlds.insert(slug, Ok(Arc::new(PublicWorld::from(&world))));
                }
                Err(error) => {
                    tracing::error!(%error, "Could not index Minecraft world metadata");
                    worlds.insert(slug, Err(error));
                }
                Ok(_) => {}
            }
        }
        Catalog {
            scanned_at,
            slugs: Arc::new(slugs),
            worlds,
        }
    }

    fn rebuild_minecraft_worlds_slug_list(&self) {
        let _guard = self.rebuild_lock.lock().unwrap_or_else(|e| e.into_inner());
        let catalog = Arc::new(Self::scan(&self.minecraft_worlds, true));
        let previous = {
            let mut current = self.catalog.write().unwrap_or_else(|e| e.into_inner());
            std::mem::replace(&mut *current, catalog)
        };
        drop(previous);
    }

    fn snapshot(&self) -> io::Result<Arc<Catalog>> {
        let snapshot = Arc::clone(&self.catalog.read().unwrap_or_else(|e| e.into_inner()));
        if snapshot.scanned_at.elapsed() >= MAX_SNAPSHOT_AGE {
            return Err(io::Error::other("Minecraft world catalog is stale"));
        }
        Ok(snapshot)
    }

    pub fn get_minecraft_world_public(&self, slug: &str) -> io::Result<Option<Arc<PublicWorld>>> {
        match self.snapshot()?.worlds.get(slug) {
            Some(Ok(world)) => Ok(Some(Arc::clone(world))),
            Some(Err(error)) => Err(io::Error::new(error.kind(), error.to_string())),
            None => Ok(None),
        }
    }

    pub fn get_minecraft_worlds_public_list(&self) -> io::Result<Arc<Vec<String>>> {
        Ok(Arc::clone(&self.snapshot()?.slugs))
    }
}

impl IndexRebuildable for MinecraftWorldsService {
    fn rebuild_index(&self) -> RebuildFuture<'_> {
        let service = self.clone();
        Box::pin(async move {
            tokio::task::spawn_blocking(move || service.rebuild_minecraft_worlds_slug_list())
                .await?;
            Ok(())
        })
    }

    fn rebuild_index_duration_in_seconds(&self) -> u64 {
        REFRESH_SECONDS
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn publishes_and_refreshes_valid_worlds() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("minecraft_worlds");
        fs::create_dir(&folder).unwrap();
        let example = include_str!(
            "../../resources_data/examples/minecraft_worlds/minecraft_world.example.yaml"
        );
        fs::write(folder.join("example-world.yaml"), example).unwrap();
        let service = MinecraftWorldsService::new(Arc::new(ContentStore::<MinecraftWorld>::new(
            dir.path(),
            crate::resources::resources_base_path::ResourcesBasePath::MinecraftWorldMetadata,
            ".yaml",
        )));
        assert!(
            service
                .get_minecraft_world_public("example-world")
                .unwrap()
                .is_none()
        );
        fs::write(
            folder.join("example-world.yaml"),
            example.replace("published: false", "published: true"),
        )
        .unwrap();
        service.rebuild_minecraft_worlds_slug_list();
        assert_eq!(
            &**service.get_minecraft_worlds_public_list().unwrap(),
            &["example-world"]
        );
        let world = service
            .get_minecraft_world_public("example-world")
            .unwrap()
            .unwrap();
        assert_eq!(world.name, "Example World");
        assert!(
            !serde_json::to_value(&*world)
                .unwrap()
                .as_object()
                .unwrap()
                .contains_key("published")
        );
        fs::write(
            folder.join("example-world.yaml"),
            example
                .replace("published: false", "published: true")
                .replace(&"0".repeat(64), "bad"),
        )
        .unwrap();
        service.rebuild_minecraft_worlds_slug_list();
        assert!(service.get_minecraft_world_public("example-world").is_err());
    }
}
