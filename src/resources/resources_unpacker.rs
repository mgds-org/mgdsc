use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use super::disk_path::{checked_child, physical_root};
use super::error::ResourcesError;
use super::resource_type::ResourceType;
use super::resources_base_path::ResourcesBasePath;
use super::resources_loader::{ResourcesLoader, absolute_normalize};

/// Marker file, relative to the static root, recording the unpacked version.
pub const MARKER_FILE: &str = ".unpacked";

/// The four independent roots resources are split into, one per
/// [`ResourceType`].
#[derive(Clone, Debug)]
pub struct ResourceRoots {
    /// Templates and static assets served by nginx (HTML, CSS, JS, images,
    /// partials).
    pub static_root: PathBuf,
    /// Operator-managed metadata that can change without rebuilding the server
    /// (for example, map YAML).
    pub content_root: PathBuf,
    /// Large shared files such as Minecraft map ZIP archives.
    pub shared_root: PathBuf,
    /// Example files copied out for the operator, never served over HTTP.
    pub examples_root: PathBuf,
}

impl ResourceRoots {
    /// Creates a set of roots, normalizing each one to an absolute path.
    pub fn new(
        static_root: impl AsRef<Path>,
        content_root: impl AsRef<Path>,
        shared_root: impl AsRef<Path>,
        examples_root: impl AsRef<Path>,
    ) -> Self {
        Self {
            static_root: absolute_normalize(static_root.as_ref()),
            content_root: absolute_normalize(content_root.as_ref()),
            shared_root: absolute_normalize(shared_root.as_ref()),
            examples_root: absolute_normalize(examples_root.as_ref()),
        }
    }

    fn root_for(&self, resource_type: ResourceType) -> &Path {
        match resource_type {
            ResourceType::Static => &self.static_root,
            ResourceType::Content => &self.content_root,
            ResourceType::Shared => &self.shared_root,
            ResourceType::Examples => &self.examples_root,
        }
    }

    /// Rejects equal or nested roots. The static root is served publicly, so
    /// content, shared data and examples must never live inside it (or inside
    /// each other).
    fn physical_roots(&self) -> Result<Self, ResourcesError> {
        let physical = Self {
            static_root: physical_root(&self.static_root)?,
            content_root: physical_root(&self.content_root)?,
            shared_root: physical_root(&self.shared_root)?,
            examples_root: physical_root(&self.examples_root)?,
        };
        let roots = [
            &physical.static_root,
            &physical.content_root,
            &physical.shared_root,
            &physical.examples_root,
        ];
        for (index, first) in roots.iter().enumerate() {
            for second in roots.iter().skip(index + 1) {
                if first == second || first.starts_with(second) || second.starts_with(first) {
                    return Err(ResourcesError::NestedRoots);
                }
            }
        }
        Ok(physical)
    }
}

/// Creates the runtime data directories and writes the packaged template
/// resources to disk whenever they are missing.
///
/// Every root and every directory declared by [`ResourcesBasePath`] is created
/// on startup. Only directories with
/// [`UnpackPolicy::Packaged`](super::unpack_policy::UnpackPolicy::Packaged) are
/// copied from the embedded tree, and each one is copied into the root of its
/// own [`ResourceType`]. Disk-only directories are created empty; their
/// contents are supplied by the operator.
///
/// The unpacker is deliberately conservative:
///
/// - a file that already exists on disk is never overwritten, so an edited
///   template or a dropped-in asset survives a re-run;
/// - every run checks the configured destination for missing templates;
/// - the marker records the build version after the files have been checked;
/// - the marker lives in the static root only, because only packaged templates
///   are versioned with the binary. Content and shared files are owned by the
///   operator.
pub struct ResourcesUnpacker {
    loader: ResourcesLoader,
    version: String,
}

impl ResourcesUnpacker {
    /// Creates an unpacker.
    ///
    /// The loader reads the packaged resources; the version is recorded in the
    /// marker.
    pub fn new(loader: ResourcesLoader, version: impl Into<String>) -> Self {
        Self {
            loader,
            version: version.into(),
        }
    }

    /// Ensures the roots exist and restores missing packaged templates.
    ///
    /// Returns whether a template was installed or the marker was updated.
    pub fn unpack(&self, roots: &ResourceRoots) -> Result<bool, ResourcesError> {
        let roots = roots.physical_roots()?;

        let marker = checked_child(&roots.static_root, Path::new(MARKER_FILE))?;
        let unpacked_version = if marker.is_file() {
            fs::read_to_string(&marker)
                .map(|contents| contents.trim().to_owned())
                .unwrap_or_default()
        } else {
            String::new()
        };
        let current = !unpacked_version.is_empty() && self.version == unpacked_version;

        for root in [
            &roots.static_root,
            &roots.content_root,
            &roots.shared_root,
            &roots.examples_root,
        ] {
            fs::create_dir_all(root)?;
        }

        for dir in ResourcesBasePath::directories_to_create() {
            self.create_directory(roots.root_for(dir.resource_type()), dir.base_path())?;
        }

        let mut installed = false;
        for dir in ResourcesBasePath::packaged_directories() {
            let dir_root = roots.root_for(dir.resource_type());
            installed |= self.copy_directory(dir_root, dir.source_path(), dir.base_path())?;
        }
        if !current {
            let marker = checked_child(&roots.static_root, Path::new(MARKER_FILE))?;
            fs::write(marker, format!("{}\n", self.version))?;
        }

        Ok(installed || !current)
    }

    fn create_directory(&self, root: &Path, dir: &str) -> Result<(), ResourcesError> {
        let target = checked_child(root, Path::new(dir))?;
        fs::create_dir_all(target)?;
        Ok(())
    }

    /// Copies every file of one packaged directory that is not already on disk.
    ///
    /// The embedded source and the destination directory may differ: files are
    /// written below `destination_dir` while the file names are taken relative
    /// to `source_dir`.
    fn copy_directory(
        &self,
        root: &Path,
        source_dir: &str,
        destination_dir: &str,
    ) -> Result<bool, ResourcesError> {
        let mut installed = false;

        for path in self.loader.list_classpath(source_dir) {
            let relative = &path[source_dir.len()..];
            let destination = format!("{destination_dir}{relative}");
            let target = checked_child(root, Path::new(&destination))?;
            if target.is_file() {
                continue;
            }
            let Some(data) = self.loader.load_from_classpath(&path) else {
                continue;
            };

            let parent = target
                .parent()
                .expect("packaged file has a parent directory");
            fs::create_dir_all(parent)?;
            installed |= install_file(parent, &target, |file| file.write_all(&data))?;
        }

        Ok(installed)
    }
}

/// Writes beside the destination before publishing, preserving any file
/// created by another unpacker or the operator in the meantime.
fn install_file(
    parent: &Path,
    target: &Path,
    write: impl FnOnce(&mut File) -> io::Result<()>,
) -> io::Result<bool> {
    let mut builder = tempfile::Builder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(fs::Permissions::from_mode(0o666));
    }
    let mut staged = builder.prefix(".unpack-").tempfile_in(parent)?;
    write(staged.as_file_mut())?;
    staged.as_file().sync_all()?;
    match staged.persist_noclobber(target) {
        Ok(_) => Ok(true),
        Err(error)
            if error.error.kind() == io::ErrorKind::AlreadyExists
                && fs::symlink_metadata(target).is_ok_and(|metadata| metadata.is_file()) =>
        {
            Ok(false)
        }
        Err(error) => Err(error.error),
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::{MARKER_FILE, ResourceRoots, ResourcesUnpacker};
    use crate::resources::error::ResourcesError;
    use crate::resources::resources_loader::ResourcesLoader;

    fn roots(base: PathBuf) -> ResourceRoots {
        ResourceRoots::new(
            base.join("static"),
            base.join("content"),
            base.join("shared"),
            base.join("examples"),
        )
    }

    #[test]
    fn rejects_nested_roots() {
        let base = PathBuf::from("target/unpacker-test");
        let nested = ResourceRoots::new(
            base.join("static"),
            base.join("static/content"),
            base.join("shared"),
            base.join("examples"),
        );
        assert_eq!(
            ResourcesUnpacker::new(ResourcesLoader::new(&base), "v")
                .unpack(&nested)
                .unwrap_err(),
            ResourcesError::NestedRoots
        );
    }

    #[cfg(unix)]
    #[test]
    fn rejects_linked_resource_paths_and_aliased_roots() {
        use std::fs;
        use std::os::unix::fs::symlink;

        use crate::domain::shared_content::{
            minecraft_maps::MinecraftMaps, minecraft_maps_zips::MinecraftMapsZips,
        };
        use crate::resources::LookupOrder;

        let base = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/unpacker-test-links");
        let _ = fs::remove_dir_all(&base);
        let roots = roots(base.clone());
        let outside = base.join("outside");
        fs::create_dir_all(&outside).unwrap();
        fs::create_dir_all(&roots.static_root).unwrap();
        fs::create_dir_all(&roots.content_root).unwrap();
        let unpacker = ResourcesUnpacker::new(ResourcesLoader::new(&base), "version");

        symlink(&roots.static_root, &roots.shared_root).unwrap();
        assert_eq!(unpacker.unpack(&roots), Err(ResourcesError::NestedRoots));
        fs::remove_file(&roots.shared_root).unwrap();

        let marker = roots.static_root.join(MARKER_FILE);
        let external_marker = outside.join("marker");
        fs::write(&external_marker, "operator data").unwrap();
        symlink(&external_marker, &marker).unwrap();
        assert!(unpacker.unpack(&roots).is_err());
        assert_eq!(
            fs::read_to_string(&external_marker).unwrap(),
            "operator data"
        );
        fs::remove_file(&marker).unwrap();

        fs::create_dir_all(&roots.examples_root).unwrap();
        symlink(&outside, roots.examples_root.join("minecraft_maps")).unwrap();
        assert!(unpacker.unpack(&roots).is_err());
        assert!(!outside.join("minecraft_map.example.yaml").exists());
        assert!(!marker.exists());

        fs::write(outside.join("linked.yaml"), b"external metadata").unwrap();
        fs::remove_dir(roots.content_root.join("minecraft_maps")).unwrap();
        symlink(&outside, roots.content_root.join("minecraft_maps")).unwrap();
        let maps = MinecraftMaps::new(&roots.content_root);
        assert!(maps.slugs().is_empty());
        assert!(maps.get_by_slug("linked").is_err());

        let loader = ResourcesLoader::with_order(&roots.content_root, LookupOrder::DiskOnly);
        assert!(loader.list_resources("minecraft_maps").is_empty());
        assert!(loader.load_binary("minecraft_maps/linked.yaml").is_none());

        let archives = roots.shared_root.join("minecraft_maps_zips");
        fs::create_dir_all(&archives).unwrap();
        fs::write(outside.join("linked.zip"), b"external archive").unwrap();
        symlink(outside.join("linked.zip"), archives.join("linked.zip")).unwrap();
        let zips = MinecraftMapsZips::new(&roots.shared_root);
        assert!(zips.get_by_slug("linked").is_none());

        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn restores_examples_at_a_new_root_with_a_current_marker() {
        let base = tempfile::tempdir().unwrap();
        let mut roots = roots(base.path().to_owned());
        let unpacker = ResourcesUnpacker::new(ResourcesLoader::new(base.path()), "version");
        assert!(unpacker.unpack(&roots).unwrap());

        roots.examples_root = base.path().join("restored-examples");
        assert!(unpacker.unpack(&roots).unwrap());
        assert_eq!(
            std::fs::read(
                roots
                    .examples_root
                    .join("minecraft_maps/minecraft_map.example.yaml")
            )
            .unwrap(),
            include_bytes!("../resources_data/examples/minecraft_maps/minecraft_map.example.yaml")
        );
        assert!(!unpacker.unpack(&roots).unwrap());
    }

    #[test]
    fn a_partial_write_can_be_retried_and_publication_preserves_existing_files() {
        use std::io::{self, Write};

        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("example.yaml");
        let first = super::install_file(dir.path(), &target, |file| {
            file.write_all(b"partial")?;
            Err(io::Error::other("simulated write failure"))
        });
        assert!(first.is_err());
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);

        assert!(
            super::install_file(dir.path(), &target, |file| file.write_all(b"complete")).unwrap()
        );
        assert!(
            !super::install_file(dir.path(), &target, |file| file.write_all(b"replacement"))
                .unwrap()
        );
        assert_eq!(std::fs::read(target).unwrap(), b"complete");
    }

    #[test]
    fn unpacks_packaged_example_and_preserves_operator_edits() {
        let base = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/unpacker-test-ok");
        let _ = std::fs::remove_dir_all(&base);
        let roots = roots(base.clone());

        let unpacker = ResourcesUnpacker::new(ResourcesLoader::new(&base), "test-version");
        assert!(unpacker.unpack(&roots).unwrap());

        let example = base.join("examples/minecraft_maps/minecraft_map.example.yaml");
        assert_eq!(
            std::fs::read(&example).unwrap(),
            include_bytes!("../resources_data/examples/minecraft_maps/minecraft_map.example.yaml")
        );
        assert!(roots.content_root.join("minecraft_maps").is_dir());
        assert_eq!(
            std::fs::read_to_string(roots.static_root.join(MARKER_FILE))
                .unwrap()
                .trim(),
            "test-version"
        );

        let operator_yaml = b"# Operator's copy\n";
        std::fs::write(&example, operator_yaml).unwrap();
        assert!(!unpacker.unpack(&roots).unwrap());
        assert_eq!(std::fs::read(&example).unwrap(), operator_yaml);

        let upgraded = ResourcesUnpacker::new(ResourcesLoader::new(&base), "next-version");
        assert!(upgraded.unpack(&roots).unwrap());
        assert_eq!(std::fs::read(&example).unwrap(), operator_yaml);
    }
}
