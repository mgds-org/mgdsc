use std::collections::HashMap;
use std::io;
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

use crate::domain::http::api_v0_shared_minecraft_maps_yaml_res::ApiV0SharedMinecraftMapsYamlRes;
use crate::domain::shared_content::{content_store::ContentStore, minecraft_map::MinecraftMap};
use crate::scheduler::rebuild_index::rebuild_index_scheduler::{IndexRebuildable, RebuildFuture};

const REFRESH_SECONDS: u64 = 5;
const MAX_SNAPSHOT_AGE: Duration = Duration::from_secs(10);

type PublicMap = ApiV0SharedMinecraftMapsYamlRes;

struct Catalog {
    scanned_at: Instant,
    slugs: Arc<Vec<String>>,
    maps: HashMap<String, io::Result<Arc<PublicMap>>>,
}

/// Publishes one snapshot for the list, metadata and archive permissions.
#[derive(Clone)]
pub struct MinecraftMapsService {
    minecraft_maps: Arc<ContentStore<MinecraftMap>>,
    catalog: Arc<RwLock<Arc<Catalog>>>,
    rebuild_lock: Arc<Mutex<()>>,
}

impl MinecraftMapsService {
    pub fn new(minecraft_maps: Arc<ContentStore<MinecraftMap>>) -> Self {
        let catalog = Self::scan(&minecraft_maps, false);
        Self {
            minecraft_maps,
            catalog: Arc::new(RwLock::new(Arc::new(catalog))),
            rebuild_lock: Arc::new(Mutex::new(())),
        }
    }

    fn scan(store: &ContentStore<MinecraftMap>, rescan: bool) -> Catalog {
        let scanned_at = Instant::now();
        if rescan {
            store.rebuild_slug_list();
        }
        let mut slugs = Vec::new();
        let mut maps = HashMap::new();
        for slug in store.slugs() {
            match store.get_by_slug(&slug) {
                Ok(Some(map)) if map.published() => {
                    slugs.push(slug.clone());
                    maps.insert(slug, Ok(Arc::new(PublicMap::from(&map))));
                }
                Err(error) => {
                    tracing::error!(%error, "Could not index Minecraft map metadata");
                    maps.insert(slug, Err(error));
                }
                Ok(_) => {}
            }
        }
        Catalog {
            scanned_at,
            slugs: Arc::new(slugs),
            maps,
        }
    }

    fn rebuild_minecraft_maps_slug_list(&self) {
        let _guard = self.rebuild_lock.lock().unwrap_or_else(|e| e.into_inner());
        let catalog = Arc::new(Self::scan(&self.minecraft_maps, true));
        let previous = {
            let mut current = self.catalog.write().unwrap_or_else(|e| e.into_inner());
            std::mem::replace(&mut *current, catalog)
        };
        drop(previous);
    }

    fn snapshot(&self) -> io::Result<Arc<Catalog>> {
        let snapshot = Arc::clone(&self.catalog.read().unwrap_or_else(|e| e.into_inner()));
        if snapshot.scanned_at.elapsed() >= MAX_SNAPSHOT_AGE {
            return Err(io::Error::other("Minecraft map catalog is stale"));
        }
        Ok(snapshot)
    }

    pub fn get_minecraft_map_public(&self, slug: &str) -> io::Result<Option<Arc<PublicMap>>> {
        match self.snapshot()?.maps.get(slug) {
            Some(Ok(map)) => Ok(Some(Arc::clone(map))),
            Some(Err(error)) => Err(io::Error::new(error.kind(), error.to_string())),
            None => Ok(None),
        }
    }

    pub fn get_minecraft_maps_public_list(&self) -> io::Result<Arc<Vec<String>>> {
        Ok(Arc::clone(&self.snapshot()?.slugs))
    }
}

impl IndexRebuildable for MinecraftMapsService {
    fn rebuild_index(&self) -> RebuildFuture<'_> {
        let service = self.clone();
        Box::pin(async move {
            tokio::task::spawn_blocking(move || service.rebuild_minecraft_maps_slug_list()).await?;
            Ok(())
        })
    }

    fn rebuild_index_duration_in_seconds(&self) -> u64 {
        REFRESH_SECONDS
    }
}

#[cfg(test)]
mod tests {
    use super::MinecraftMapsService;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::sync::Arc;

    use crate::domain::shared_content::{content_store::ContentStore, minecraft_map::MinecraftMap};

    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> Self {
            let unique = format!(
                "mgdsc-minecraft-maps-service-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            );
            let path = std::env::temp_dir().join(unique);
            fs::create_dir_all(path.join("minecraft_maps")).unwrap();
            Self(path)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn write_map(content_root: &Path, slug: &str, published: bool) {
        let yaml = format!(
            r#"slug: "{slug}"
name: "Map {slug}"
authors:
  - "Author"
description: "Description"
license: "CC0"
mapVersion: "1.0.0"
releaseDate: 2026-01-01
minecraftVersion: "1.21.4"
published: {published}
preview: true
zipSha256: "0000000000000000000000000000000000000000000000000000000000000000"
"#
        );
        fs::write(
            content_root
                .join("minecraft_maps")
                .join(format!("{slug}.yaml")),
            yaml,
        )
        .unwrap();
    }

    fn service(content_root: &Path) -> MinecraftMapsService {
        MinecraftMapsService::new(Arc::new(ContentStore::<MinecraftMap>::new(
            content_root,
            crate::resources::resources_base_path::ResourcesBasePath::MinecraftMapMetadata,
            ".yaml",
        )))
    }

    #[test]
    fn public_list_contains_only_published_maps() {
        let dir = TempDir::new();
        write_map(dir.path(), "alpha", true);
        write_map(dir.path(), "beta", false);

        let service = service(dir.path());

        assert_eq!(
            *service.get_minecraft_maps_public_list().unwrap(),
            ["alpha"]
        );
    }

    #[test]
    fn public_map_is_returned_without_published_flag() {
        let dir = TempDir::new();
        write_map(dir.path(), "alpha", true);

        let map = service(dir.path())
            .get_minecraft_map_public("alpha")
            .unwrap()
            .expect("published map should be public");

        assert_eq!(map.slug, "alpha");
        assert_eq!(map.name, "Map alpha");
        assert_eq!(map.map_version, "1.0.0");
        assert_eq!(map.release_date.to_string(), "2026-01-01");
        assert!(map.preview);
    }

    #[test]
    fn unpublished_and_unknown_maps_are_not_public() {
        let dir = TempDir::new();
        write_map(dir.path(), "hidden", false);
        let service = service(dir.path());

        assert!(
            service
                .get_minecraft_map_public("hidden")
                .unwrap()
                .is_none()
        );
        assert!(
            service
                .get_minecraft_map_public("unknown")
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn rebuild_refreshes_the_public_snapshot() {
        let dir = TempDir::new();
        write_map(dir.path(), "alpha", true);
        let service = service(dir.path());
        assert_eq!(
            *service.get_minecraft_maps_public_list().unwrap(),
            ["alpha"]
        );

        write_map(dir.path(), "beta", true);
        service.rebuild_minecraft_maps_slug_list();

        assert_eq!(
            *service.get_minecraft_maps_public_list().unwrap(),
            ["alpha", "beta"]
        );
    }
}
