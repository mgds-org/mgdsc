use crate::resources::disk_path::checked_child;
use std::path::{Path, PathBuf};

use crate::resources::resources_base_path::ResourcesBasePath;

const ZIP_EXTENSION: &str = ".zip";

/// Selects the type of Minecraft content.
#[derive(Clone, Copy)]
pub enum MinecraftContentKind {
    Map,
    World,
}

/// Access to Minecraft archives and previews under the shared root.
/// Slugs are validated and resource paths cannot contain symbolic links.
pub struct MinecraftFiles {
    root: PathBuf,
    kind: MinecraftContentKind,
}

impl MinecraftFiles {
    /// Creates a file store for the shared root.
    pub fn new(shared_root: impl AsRef<Path>, kind: MinecraftContentKind) -> Self {
        let shared_root = shared_root.as_ref();
        let shared_root = if shared_root.is_absolute() {
            shared_root.to_owned()
        } else {
            std::env::current_dir()
                .expect("current working directory must be available")
                .join(shared_root)
        };
        Self {
            root: shared_root,
            kind,
        }
    }

    /// Returns the path to `<slug>.zip`, if that archive exists.
    pub fn archive_by_slug(&self, slug: &str) -> Option<PathBuf> {
        self.file_by_slug(slug, false)
    }

    /// Returns the path to `<slug>.webp`, if that preview exists.
    pub fn preview_by_slug(&self, slug: &str) -> Option<PathBuf> {
        self.file_by_slug(slug, true)
    }

    fn file_by_slug(&self, slug: &str, preview: bool) -> Option<PathBuf> {
        if slug.is_empty() {
            return None;
        }

        let directory = match (self.kind, preview) {
            (MinecraftContentKind::Map, false) => ResourcesBasePath::MinecraftMapArchives,
            (MinecraftContentKind::World, false) => ResourcesBasePath::MinecraftWorldArchives,
            (MinecraftContentKind::Map, true) => ResourcesBasePath::MinecraftMapPreviews,
            (MinecraftContentKind::World, true) => ResourcesBasePath::MinecraftWorldPreviews,
        };
        let extension = if preview { ".webp" } else { ZIP_EXTENSION };
        let relative = directory.resolve(&format!("{slug}{extension}")).ok()?;
        let path = checked_child(&self.root, Path::new(&relative)).ok()?;
        path.is_file().then_some(path)
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::{MinecraftContentKind, MinecraftFiles};

    #[test]
    fn resolves_zip_paths_and_rejects_traversal() {
        let dir = tempfile_dir();
        let zips = dir.path().join("minecraft_maps_zips");
        fs::create_dir_all(&zips).unwrap();
        fs::write(zips.join("alpha.zip"), []).unwrap();

        let maps = MinecraftFiles::new(dir.path(), MinecraftContentKind::Map);

        assert_eq!(maps.archive_by_slug("alpha"), Some(zips.join("alpha.zip")));
        assert!(maps.archive_by_slug("../alpha").is_none());
    }

    #[test]
    fn separates_map_and_world_archives() {
        let dir = tempfile_dir();
        for folder in ["minecraft_maps_zips", "minecraft_worlds_zips"] {
            fs::create_dir_all(dir.path().join(folder)).unwrap();
            fs::write(dir.path().join(folder).join("same.zip"), []).unwrap();
        }
        let maps = MinecraftFiles::new(dir.path(), MinecraftContentKind::Map);
        let worlds = MinecraftFiles::new(dir.path(), MinecraftContentKind::World);
        assert_eq!(
            maps.archive_by_slug("same"),
            Some(dir.path().join("minecraft_maps_zips/same.zip"))
        );
        assert_eq!(
            worlds.archive_by_slug("same"),
            Some(dir.path().join("minecraft_worlds_zips/same.zip"))
        );
        assert!(worlds.archive_by_slug("../same").is_none());
    }

    #[test]
    fn finds_archives_added_after_construction() {
        let dir = tempfile_dir();
        let zips = dir.path().join("minecraft_maps_zips");
        fs::create_dir_all(&zips).unwrap();
        let maps = MinecraftFiles::new(dir.path(), MinecraftContentKind::Map);

        assert!(maps.archive_by_slug("late").is_none());
        let archive = zips.join("late.zip");
        fs::write(&archive, []).unwrap();
        assert_eq!(maps.archive_by_slug("late"), Some(archive));
    }

    #[test]
    fn resolves_previews_separately_and_rejects_invalid_paths() {
        let dir = tempfile_dir();
        for folder in ["minecraft_maps_previews", "minecraft_worlds_previews"] {
            fs::create_dir_all(dir.path().join(folder)).unwrap();
            fs::write(dir.path().join(folder).join("same.webp"), []).unwrap();
        }
        for (kind, folder) in [
            (MinecraftContentKind::Map, "minecraft_maps_previews"),
            (MinecraftContentKind::World, "minecraft_worlds_previews"),
        ] {
            let files = MinecraftFiles::new(dir.path(), kind);
            assert_eq!(
                files.preview_by_slug("same"),
                Some(dir.path().join(folder).join("same.webp"))
            );
            for slug in ["", "../same", "a/b", "a%2fb", "missing"] {
                assert!(files.preview_by_slug(slug).is_none());
            }
            assert!(files.archive_by_slug("same").is_none());
        }
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(
                dir.path().join("minecraft_worlds_previews/same.webp"),
                dir.path().join("minecraft_maps_previews/link.webp"),
            )
            .unwrap();
            assert!(
                MinecraftFiles::new(dir.path(), MinecraftContentKind::Map)
                    .preview_by_slug("link")
                    .is_none()
            );
        }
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
