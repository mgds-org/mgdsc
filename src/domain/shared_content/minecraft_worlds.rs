use crate::resources::disk_path::checked_child;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::RwLock;

use tracing::{error, warn};

use crate::domain::shared_content::minecraft_world::MinecraftWorld;
use crate::resources::resources_base_path::ResourcesBasePath;

const YAML_EXTENSION: &str = ".yaml";

/// Access to the Minecraft world metadata stored on disk.
///
/// Owns the content-side concerns: it reads world YAML files from the
/// operator-managed content root, keeps the list of available slugs and parses
/// raw YAML bytes into [`MinecraftWorld`] values. It deliberately contains no
/// public API or business rules; those belong to
/// [`crate::services::shared_content::minecraft_worlds_service::MinecraftWorldsService`].
pub struct MinecraftWorlds {
    /// Configured content root.
    root: PathBuf,
    /// Slugs currently known to the store, sorted alphabetically.
    slugs: RwLock<Vec<String>>,
}

impl MinecraftWorlds {
    /// Creates a world store that reads world YAML from
    /// `content_root/minecraft_worlds/` and immediately scans it for slugs.
    ///
    /// The scan cost grows with the number of files, but parsing happens only
    /// when a specific map is requested.
    pub fn new(content_root: impl AsRef<Path>) -> Self {
        let root = content_root.as_ref().to_owned();

        let slugs = Self::scan_slugs(&root);

        Self {
            root,
            slugs: RwLock::new(slugs),
        }
    }

    /// Rescans the content root for `*.yaml` files and atomically replaces the
    /// cached slug list.
    pub fn rebuild_slug_list(&self) {
        let slugs = Self::scan_slugs(&self.root);
        *self.slugs.write().unwrap_or_else(|e| e.into_inner()) = slugs;
    }

    /// All map slugs available in the content root, sorted alphabetically.
    ///
    /// The returned slugs are file names without the `.yaml` extension.
    pub fn slugs(&self) -> Vec<String> {
        self.slugs.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Reads and validates the world metadata for a slug.
    ///
    /// Missing files and invalid lookup slugs return `Ok(None)`.
    pub fn get_by_slug(&self, slug: &str) -> io::Result<Option<MinecraftWorld>> {
        if slug.is_empty() {
            return Ok(None);
        }
        let Ok(relative) =
            ResourcesBasePath::MinecraftWorldMetadata.resolve(&format!("{slug}{YAML_EXTENSION}"))
        else {
            return Ok(None);
        };

        let path = self.root.join(&relative);
        let with_path =
            |error: io::Error| io::Error::new(error.kind(), format!("{}: {error}", path.display()));
        let invalid =
            |message: &str| with_path(io::Error::new(io::ErrorKind::InvalidData, message));

        let bytes = match checked_child(&self.root, Path::new(&relative)).and_then(|path| {
            if !fs::metadata(&path)?.is_file() {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "expected a regular file",
                ));
            }
            fs::read(path)
        }) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(with_path(error)),
        };
        let map =
            Self::parse(&bytes).map_err(|error| invalid(&format!("invalid YAML: {error}")))?;
        if map.slug() != slug {
            return Err(invalid(&format!(
                "slug {:?} must match filename slug {slug:?}",
                map.slug()
            )));
        }
        let checksum = map.zip_sha256();
        if checksum.len() != 64 || !checksum.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Err(invalid(
                "zipSha256 must contain exactly 64 hexadecimal characters",
            ));
        }
        Ok(Some(map))
    }

    /// Parses raw YAML bytes into a [`MinecraftWorld`].
    pub fn parse(yaml_bytes: &[u8]) -> Result<MinecraftWorld, serde_yaml::Error> {
        serde_yaml::from_slice(yaml_bytes)
    }

    /// Lists `*.yaml` file names under `root` and strips the extension.
    ///
    /// A missing or unreadable directory yields an empty list: a world store
    /// without content is valid.
    fn scan_slugs(root: &Path) -> Vec<String> {
        let Ok(root) = checked_child(
            root,
            Path::new(ResourcesBasePath::MinecraftWorldMetadata.base_path()),
        ) else {
            return Vec::new();
        };
        if !root.is_dir() {
            warn!(
                "Minecraft worlds directory does not exist: {}",
                root.display()
            );
            return Vec::new();
        }

        let entries = match fs::read_dir(&root) {
            Ok(entries) => entries,
            Err(error) => {
                error!(
                    "Failed to list minecraft worlds in {}: {error}",
                    root.display()
                );
                return Vec::new();
            }
        };

        let mut slugs: Vec<String> = entries
            .filter_map(|entry| entry.ok())
            .filter(|entry| {
                checked_child(&root, Path::new(&entry.file_name())).is_ok_and(|path| path.is_file())
            })
            .filter_map(|entry| entry.file_name().into_string().ok())
            .filter_map(|name| name.strip_suffix(YAML_EXTENSION).map(str::to_owned))
            .collect();

        slugs.sort_unstable();
        slugs
    }
}
