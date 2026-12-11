use crate::resources::disk_path::checked_child;
use std::path::{Path, PathBuf};

use crate::resources::resources_base_path::ResourcesBasePath;

const ZIP_EXTENSION: &str = ".zip";

/// Access to downloadable Minecraft map archives stored on disk.
///
/// Archives are expected at `shared_root/minecraft_maps_zips/<slug>.zip`.
/// The slug is always validated before it is used to construct a path, so a
/// caller cannot use this type to access a file outside the archive directory.
pub struct MinecraftMapsZips {
    root: PathBuf,
}

impl MinecraftMapsZips {
    /// Creates an archive store for the shared root.
    pub fn new(shared_root: impl AsRef<Path>) -> Self {
        let shared_root = shared_root.as_ref();
        let shared_root = if shared_root.is_absolute() {
            shared_root.to_owned()
        } else {
            std::env::current_dir()
                .expect("current working directory must be available")
                .join(shared_root)
        };
        Self { root: shared_root }
    }

    /// Returns the path to `<slug>.zip`, if that archive exists.
    pub fn get_by_slug(&self, slug: &str) -> Option<PathBuf> {
        if slug.is_empty() {
            return None;
        }

        let relative = ResourcesBasePath::MapArchives
            .resolve(&format!("{slug}{ZIP_EXTENSION}"))
            .ok()?;
        let path = checked_child(&self.root, Path::new(&relative)).ok()?;
        path.is_file().then_some(path)
    }

    /// Alias describing explicitly that the result is a filesystem path.
    #[allow(dead_code)]
    pub fn path_by_slug(&self, slug: &str) -> Option<PathBuf> {
        self.get_by_slug(slug)
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::MinecraftMapsZips;

    #[test]
    fn resolves_zip_paths_and_rejects_traversal() {
        let dir = tempfile_dir();
        let zips = dir.path().join("minecraft_maps_zips");
        fs::create_dir_all(&zips).unwrap();
        fs::write(zips.join("alpha.zip"), []).unwrap();

        let maps = MinecraftMapsZips::new(dir.path());

        assert_eq!(maps.get_by_slug("alpha"), Some(zips.join("alpha.zip")));
        assert!(maps.get_by_slug("../alpha").is_none());
    }

    #[test]
    fn finds_archives_added_after_construction() {
        let dir = tempfile_dir();
        let zips = dir.path().join("minecraft_maps_zips");
        fs::create_dir_all(&zips).unwrap();
        let maps = MinecraftMapsZips::new(dir.path());

        assert!(maps.get_by_slug("late").is_none());
        let archive = zips.join("late.zip");
        fs::write(&archive, []).unwrap();
        assert_eq!(maps.get_by_slug("late"), Some(archive));
    }

    struct TempDir(std::path::PathBuf);

    impl TempDir {
        fn path(&self) -> &std::path::Path {
            &self.0
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn tempfile_dir() -> TempDir {
        let path = std::env::temp_dir().join(format!(
            "mgdsc-minecraft-maps-zips-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&path).unwrap();
        TempDir(path)
    }
}
