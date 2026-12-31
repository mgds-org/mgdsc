use super::content_item::ContentItem;
use crate::resources::{disk_path::checked_child, resources_base_path::ResourcesBasePath};
use std::{
    fs, io,
    path::{Path, PathBuf},
};
use std::{
    marker::PhantomData,
    sync::{OnceLock, RwLock},
};
use tracing::{error, warn};

/// Files named `<slug><suffix>` under one resource directory.
pub struct ContentStore<T> {
    index: OnceLock<RwLock<Vec<String>>>, // slug list
    marker: PhantomData<T>,
    root: PathBuf,
    base: ResourcesBasePath,
    suffix: &'static str,
}

impl<T> ContentStore<T> {
    pub fn new(root: impl AsRef<Path>, base: ResourcesBasePath, suffix: &'static str) -> Self {
        Self {
            root: if root.as_ref().is_absolute() {
                root.as_ref().to_owned()
            } else {
                std::env::current_dir()
                    .expect("cannot resolve content root")
                    .join(root)
            },
            index: OnceLock::new(),
            marker: PhantomData,
            base,
            suffix,
        }
    }

    fn index(&self) -> &RwLock<Vec<String>> {
        self.index.get_or_init(|| RwLock::new(self.scan_slugs()))
    }

    pub fn slugs(&self) -> Vec<String> {
        self.index()
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    pub fn rebuild_slug_list(&self) {
        let slugs = self.scan_slugs();
        *self
            .index
            .get_or_init(RwLock::default)
            .write()
            .unwrap_or_else(|e| e.into_inner()) = slugs;
    }

    pub fn path_by_slug(&self, slug: &str) -> io::Result<Option<PathBuf>> {
        if slug.is_empty() {
            return Ok(None);
        }
        let Ok(relative) = self.base.resolve(&format!("{slug}{}", self.suffix)) else {
            return Ok(None);
        };
        let result = checked_child(&self.root, Path::new(&relative)).and_then(|path| {
            if !fs::metadata(&path)?.is_file() {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "expected a regular file",
                ));
            }
            Ok(path)
        });
        match result {
            Ok(path) => Ok(Some(path)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(with_path(&self.root.join(relative), e)),
        }
    }

    pub fn get_by_slug(&self, slug: &str) -> io::Result<Option<T>>
    where
        T: ContentItem,
    {
        let Some(path) = self.path_by_slug(slug)? else {
            return Ok(None);
        };
        let bytes = match fs::read(&path) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(with_path(&path, e)),
        };
        T::parse(&bytes, slug)
            .map(Some)
            .map_err(|e| with_path(&path, e))
    }

    fn scan_slugs(&self) -> Vec<String> {
        let Ok(root) = checked_child(&self.root, Path::new(self.base.base_path())) else {
            return Vec::new();
        };
        if !root.is_dir() {
            warn!("Content directory does not exist: {}", root.display());
            return Vec::new();
        }

        let entries = match fs::read_dir(&root) {
            Ok(entries) => entries,
            Err(error) => {
                error!("Failed to list files in {}: {error}", root.display());
                return Vec::new();
            }
        };

        let mut slugs: Vec<String> = entries
            .filter_map(|entry| entry.ok())
            .filter(|entry| {
                checked_child(&root, Path::new(&entry.file_name())).is_ok_and(|path| path.is_file())
            })
            .filter_map(|entry| entry.file_name().into_string().ok())
            .filter_map(|name| name.strip_suffix(self.suffix).map(str::to_owned))
            .collect();

        slugs.sort_unstable();
        slugs
    }
}

fn with_path(path: &Path, error: io::Error) -> io::Error {
    io::Error::new(error.kind(), format!("{}: {error}", path.display()))
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::shared_content::{
        minecraft_map::MinecraftMap, minecraft_world::MinecraftWorld,
    };
    use ResourcesBasePath::*;
    use std::fs;

    #[test]
    fn indexes_yaml_by_directory_and_refreshes_on_demand() {
        let root = tempfile::tempdir().unwrap();
        let maps = ContentStore::<MinecraftMap>::new(root.path(), MinecraftMapMetadata, ".yaml");
        assert!(maps.slugs().is_empty());
        assert!(maps.get_by_slug("same").unwrap().is_none());
        let dir = root.path().join("minecraft_maps");
        fs::create_dir(&dir).unwrap();
        for name in ["same.yaml", "alpha.yaml", "notes.txt"] {
            fs::write(dir.join(name), []).unwrap();
        }
        let worlds_dir = root.path().join("minecraft_worlds");
        fs::create_dir(&worlds_dir).unwrap();
        fs::write(worlds_dir.join("same.yaml"), []).unwrap();
        let worlds =
            ContentStore::<MinecraftWorld>::new(root.path(), MinecraftWorldMetadata, ".yaml");
        assert!(maps.slugs().is_empty());
        maps.rebuild_slug_list();
        assert_eq!(maps.slugs(), ["alpha", "same"]);
        assert_eq!(worlds.slugs(), ["same"]);
    }

    #[cfg(unix)]
    #[test]
    fn linked_metadata_is_neither_indexed_nor_read() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("minecraft_maps");
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join("target"), []).unwrap();
        std::os::unix::fs::symlink("target", dir.join("linked.yaml")).unwrap();
        let maps = ContentStore::<MinecraftMap>::new(root.path(), MinecraftMapMetadata, ".yaml");
        assert!(maps.slugs().is_empty());
        assert_eq!(
            maps.get_by_slug("linked").unwrap_err().kind(),
            std::io::ErrorKind::PermissionDenied
        );
    }
    #[test]
    fn resolves_zip_paths_and_rejects_traversal() {
        let dir = tempfile::tempdir().unwrap();
        let zips = dir.path().join("minecraft_maps_zips");
        fs::create_dir_all(&zips).unwrap();
        fs::write(zips.join("alpha.zip"), []).unwrap();

        let maps = ContentStore::<PathBuf>::new(dir.path(), MinecraftMapArchives, ".zip");

        assert_eq!(
            maps.path_by_slug("alpha").unwrap(),
            Some(zips.join("alpha.zip"))
        );
        assert!(maps.path_by_slug("../alpha").unwrap().is_none());
    }

    #[test]
    fn separates_map_and_world_archives() {
        let dir = tempfile::tempdir().unwrap();
        for folder in ["minecraft_maps_zips", "minecraft_worlds_zips"] {
            fs::create_dir_all(dir.path().join(folder)).unwrap();
            fs::write(dir.path().join(folder).join("same.zip"), []).unwrap();
        }
        let maps = ContentStore::<PathBuf>::new(dir.path(), MinecraftMapArchives, ".zip");
        let worlds = ContentStore::<PathBuf>::new(dir.path(), MinecraftWorldArchives, ".zip");
        assert_eq!(
            maps.path_by_slug("same").unwrap(),
            Some(dir.path().join("minecraft_maps_zips/same.zip"))
        );
        assert_eq!(
            worlds.path_by_slug("same").unwrap(),
            Some(dir.path().join("minecraft_worlds_zips/same.zip"))
        );
        assert!(worlds.path_by_slug("../same").unwrap().is_none());
    }

    #[test]
    fn finds_archives_added_after_construction() {
        let dir = tempfile::tempdir().unwrap();
        let zips = dir.path().join("minecraft_maps_zips");
        fs::create_dir_all(&zips).unwrap();
        let maps = ContentStore::<PathBuf>::new(dir.path(), MinecraftMapArchives, ".zip");

        assert!(maps.path_by_slug("late").unwrap().is_none());
        let archive = zips.join("late.zip");
        fs::write(&archive, []).unwrap();
        assert_eq!(maps.path_by_slug("late").unwrap(), Some(archive));
    }

    #[test]
    fn resolves_previews_separately_and_rejects_invalid_paths() {
        let dir = tempfile::tempdir().unwrap();
        for folder in ["minecraft_maps_previews", "minecraft_worlds_previews"] {
            fs::create_dir_all(dir.path().join(folder)).unwrap();
            fs::write(dir.path().join(folder).join("same.webp"), []).unwrap();
        }
        for (kind, folder) in [
            (MinecraftMapPreviews, "minecraft_maps_previews"),
            (MinecraftWorldPreviews, "minecraft_worlds_previews"),
        ] {
            let files = ContentStore::<PathBuf>::new(dir.path(), kind, ".webp");
            assert_eq!(
                files.path_by_slug("same").unwrap(),
                Some(dir.path().join(folder).join("same.webp"))
            );
            for slug in ["", "../same", "a/b", "a%2fb", "missing"] {
                assert!(files.path_by_slug(slug).unwrap().is_none());
            }
            assert_eq!(files.slugs(), ["same"]);
        }
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(
                dir.path().join("minecraft_worlds_previews/same.webp"),
                dir.path().join("minecraft_maps_previews/link.webp"),
            )
            .unwrap();
            assert!(
                ContentStore::<PathBuf>::new(dir.path(), MinecraftMapPreviews, ".webp")
                    .path_by_slug("link")
                    .is_err()
            );
        }
    }
}
