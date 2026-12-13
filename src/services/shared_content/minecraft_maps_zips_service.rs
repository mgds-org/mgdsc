use std::path::PathBuf;
use std::sync::Arc;

use crate::domain::shared_content::minecraft_maps_zips::MinecraftZipArchives;

/// Business logic for downloadable Minecraft map archives.
///
/// Filesystem access is delegated to [`MinecraftMapsZips`].
pub struct MinecraftMapsZipsService {
    minecraft_maps_zips: Arc<MinecraftZipArchives>,
}

impl MinecraftMapsZipsService {
    pub fn new(minecraft_maps_zips: Arc<MinecraftZipArchives>) -> Self {
        Self {
            minecraft_maps_zips,
        }
    }

    /// Returns the path to a map archive if it exists.
    pub fn get_minecraft_map_zip(&self, slug: &str) -> Option<PathBuf> {
        self.minecraft_maps_zips.get_by_slug(slug)
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::sync::Arc;

    use super::MinecraftMapsZipsService;
    use crate::domain::shared_content::minecraft_maps_zips::{
        MinecraftArchiveKind, MinecraftZipArchives,
    };

    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!(
                "mgdsc-minecraft-maps-zips-service-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
            fs::create_dir_all(path.join("minecraft_maps_zips")).unwrap();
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

    fn service(shared_root: &Path) -> MinecraftMapsZipsService {
        MinecraftMapsZipsService::new(Arc::new(MinecraftZipArchives::new(
            shared_root,
            MinecraftArchiveKind::Map,
        )))
    }

    #[test]
    fn returns_archive_path_when_present() {
        let dir = TempDir::new();
        fs::write(dir.path().join("minecraft_maps_zips/alpha.zip"), []).unwrap();

        let service = service(dir.path());

        assert_eq!(
            service.get_minecraft_map_zip("alpha"),
            Some(dir.path().join("minecraft_maps_zips/alpha.zip"))
        );
        assert!(service.get_minecraft_map_zip("missing").is_none());
    }
}
