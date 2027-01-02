use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use super::disk_path::{absolute_normalize, checked_child, physical_root};
use super::error::ResourcesError;
use super::resources_base_path::ResourcesBasePath;

/// Marker file, relative to the examples root, recording the unpacked version.
pub const MARKER_FILE: &str = ".unpacked";

/// The four independent roots resources are split into, one per
/// [`ResourcesBasePath`].
#[derive(Clone, Debug)]
pub struct ResourceRoots {
    /// Operator-managed metadata that can change without rebuilding the server
    /// (for example, map YAML).
    pub content_root: PathBuf,
    /// Large shared files such as Minecraft map ZIP archives.
    pub shared_root: PathBuf,
    /// Example files copied out for the operator, never served over HTTP.
    pub examples_root: PathBuf,

    /// Uploaded files awaiting moderation.
    pub quarantine_root: PathBuf,
}

impl ResourceRoots {
    /// Creates a set of roots, normalizing each one to an absolute path.
    pub fn new(
        content_root: impl AsRef<Path>,
        shared_root: impl AsRef<Path>,
        examples_root: impl AsRef<Path>,
        quarantine_root: impl AsRef<Path>,
    ) -> Self {
        Self {
            content_root: absolute_normalize(content_root.as_ref()),
            shared_root: absolute_normalize(shared_root.as_ref()),
            examples_root: absolute_normalize(examples_root.as_ref()),
            quarantine_root: absolute_normalize(quarantine_root.as_ref()),
        }
    }

    fn root_for(&self, directory: ResourcesBasePath) -> &Path {
        match directory {
            // content root sub folders
            ResourcesBasePath::MinecraftMapMetadata
            | ResourcesBasePath::MinecraftServerMetadata
            | ResourcesBasePath::MinecraftWorldMetadata
            | ResourcesBasePath::InstructionsMetadata
            | ResourcesBasePath::MinecraftScreenshotMetadata
            | ResourcesBasePath::InstructionsMarkdown => &self.content_root,

            // shared root sub folders
            ResourcesBasePath::MinecraftMapArchives
            | ResourcesBasePath::MinecraftWorldArchives
            | ResourcesBasePath::MinecraftScreenshotFiles
            | ResourcesBasePath::MinecraftMapPreviews
            | ResourcesBasePath::MinecraftServerPreviews
            | ResourcesBasePath::MinecraftWorldPreviews => &self.shared_root,

            // examples root sub folders
            ResourcesBasePath::ExampleMapMetadata
            | ResourcesBasePath::ExampleServerMetadata
            | ResourcesBasePath::ExampleWorldMetadata
            | ResourcesBasePath::ExampleScreenshotMetadata
            | ResourcesBasePath::ExampleInstructionMetadata => &self.examples_root,
        }
    }

    /// Rejects equal or nested roots, so content, shared data and examples
    /// never live inside each other.
    fn physical_roots(&self) -> Result<Self, ResourcesError> {
        let physical = Self {
            content_root: physical_root(&self.content_root)?,
            shared_root: physical_root(&self.shared_root)?,
            examples_root: physical_root(&self.examples_root)?,
            quarantine_root: physical_root(&self.quarantine_root)?,
        };
        let roots = [
            &physical.content_root,
            &physical.shared_root,
            &physical.examples_root,
            &physical.quarantine_root,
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

/// Prepares runtime directories and restores the bundled map example.
pub struct ResourcesUnpacker {
    version: String,
}

impl ResourcesUnpacker {
    pub fn new(version: impl Into<String>) -> Self {
        Self {
            version: version.into(),
        }
    }

    /// Ensures the roots exist and restores missing packaged templates.
    ///
    /// Returns whether a template was installed or the marker was updated.
    pub fn unpack(&self, roots: &ResourceRoots) -> Result<bool, ResourcesError> {
        let roots = roots.physical_roots()?;

        let marker = checked_child(&roots.examples_root, Path::new(MARKER_FILE))?;
        let unpacked_version = if marker.is_file() {
            fs::read_to_string(&marker)
                .map(|contents| contents.trim().to_owned())
                .unwrap_or_default()
        } else {
            String::new()
        };
        let current = !unpacked_version.is_empty() && self.version == unpacked_version;

        // create all dirs that need for runtime
        for root in [
            &roots.content_root,
            &roots.shared_root,
            &roots.examples_root,
            &roots.quarantine_root,
        ] {
            fs::create_dir_all(root)?;
        }

        for dir in ResourcesBasePath::ALL {
            let target = checked_child(roots.root_for(dir), Path::new(dir.base_path()))?;
            fs::create_dir_all(target)?;
        }

        let relative =
            ResourcesBasePath::ExampleMapMetadata.resolve("minecraft_map.example.yaml")?;
        let target = checked_child(&roots.examples_root, Path::new(&relative))?;
        let installed = if target.is_file() {
            false
        } else {
            let parent = target.parent().expect("example has a parent directory");
            install_file(parent, &target, |file| {
                file.write_all(include_bytes!(
                    "../resources_data/examples/minecraft_maps/minecraft_map.example.yaml"
                ))
            })?
        };
        let relative =
            ResourcesBasePath::ExampleServerMetadata.resolve("minecraft_server.example.yaml")?;
        let target = checked_child(&roots.examples_root, Path::new(&relative))?;
        let server_installed = if target.is_file() {
            false
        } else {
            install_file(target.parent().unwrap(), &target, |file| {
                file.write_all(include_bytes!(
                    "../resources_data/examples/minecraft_servers/minecraft_server.example.yaml"
                ))
            })?
        };
        let relative =
            ResourcesBasePath::ExampleWorldMetadata.resolve("minecraft_world.example.yaml")?;
        let target = checked_child(&roots.examples_root, Path::new(&relative))?;
        let world_installed = if target.is_file() {
            false
        } else {
            install_file(
                target.parent().expect("example has a parent directory"),
                &target,
                |file| {
                    file.write_all(include_bytes!(
                        "../resources_data/examples/minecraft_worlds/minecraft_world.example.yaml"
                    ))
                },
            )?
        };
        let relative =
            ResourcesBasePath::ExampleInstructionMetadata.resolve("instruction.example.yaml")?;
        let target = checked_child(&roots.examples_root, Path::new(&relative))?;
        let instruction_installed = if target.is_file() {
            false
        } else {
            install_file(
                target.parent().expect("example has a parent directory"),
                &target,
                |file| {
                    file.write_all(include_bytes!(
                        "../resources_data/examples/instructions/instruction.example.yaml"
                    ))
                },
            )?
        };
        let relative = ResourcesBasePath::ExampleScreenshotMetadata
            .resolve("minecraft_screenshot.example.yaml")?;
        let target = checked_child(&roots.examples_root, Path::new(&relative))?;
        let screenshot_installed = if target.is_file() {
            false
        } else {
            install_file(
                target.parent().expect("example has a parent directory"),
                &target,
                |file| {
                    file.write_all(include_bytes!(
                        "../resources_data/examples/minecraft_screenshots/minecraft_screenshot.example.yaml"
                    ))
                },
            )?
        };
        if !current {
            let marker = checked_child(&roots.examples_root, Path::new(MARKER_FILE))?;
            fs::write(marker, format!("{}\n", self.version))?;
        }

        Ok(installed
            || server_installed
            || world_installed
            || screenshot_installed
            || instruction_installed
            || !current)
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

    fn roots(base: PathBuf) -> ResourceRoots {
        ResourceRoots::new(
            base.join("content"),
            base.join("shared"),
            base.join("examples"),
            base.join("quarantine"),
        )
    }

    #[test]
    fn rejects_nested_roots() {
        let base = PathBuf::from("target/unpacker-test");
        let nested = ResourceRoots::new(
            base.join("content"),
            base.join("content/shared"),
            base.join("examples"),
            base.join("quarantine"),
        );
        assert_eq!(
            ResourcesUnpacker::new("v").unpack(&nested).unwrap_err(),
            ResourcesError::NestedRoots
        );
    }

    #[cfg(unix)]
    #[test]
    fn rejects_linked_resource_paths_and_aliased_roots() {
        use std::fs;
        use std::os::unix::fs::symlink;

        use crate::domain::shared_content::{
            content_store::ContentStore, minecraft_map::MinecraftMap,
        };

        let base = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/unpacker-test-links");
        let _ = fs::remove_dir_all(&base);
        let roots = roots(base.clone());
        let outside = base.join("outside");
        fs::create_dir_all(&outside).unwrap();
        fs::create_dir_all(&roots.content_root).unwrap();
        fs::create_dir_all(&roots.examples_root).unwrap();
        let unpacker = ResourcesUnpacker::new("version");

        symlink(&roots.content_root, &roots.shared_root).unwrap();
        assert_eq!(unpacker.unpack(&roots), Err(ResourcesError::NestedRoots));
        fs::remove_file(&roots.shared_root).unwrap();

        let marker = roots.examples_root.join(MARKER_FILE);
        let external_marker = outside.join("marker");
        fs::write(&external_marker, "operator data").unwrap();
        symlink(&external_marker, &marker).unwrap();
        assert!(unpacker.unpack(&roots).is_err());
        assert_eq!(
            fs::read_to_string(&external_marker).unwrap(),
            "operator data"
        );
        fs::remove_file(&marker).unwrap();

        symlink(&outside, roots.examples_root.join("minecraft_maps")).unwrap();
        assert!(unpacker.unpack(&roots).is_err());
        assert!(!outside.join("minecraft_map.example.yaml").exists());
        assert!(!marker.exists());

        fs::write(outside.join("linked.yaml"), b"external metadata").unwrap();
        fs::remove_dir(roots.content_root.join("minecraft_maps")).unwrap();
        symlink(&outside, roots.content_root.join("minecraft_maps")).unwrap();
        let maps = ContentStore::<MinecraftMap>::new(
            &roots.content_root,
            crate::resources::resources_base_path::ResourcesBasePath::MinecraftMapMetadata,
            ".yaml",
        );
        assert!(maps.slugs().is_empty());
        assert!(maps.get_by_slug("linked").is_err());

        let archives = roots.shared_root.join("minecraft_maps_zips");
        fs::create_dir_all(&archives).unwrap();
        fs::write(outside.join("linked.zip"), b"external archive").unwrap();
        symlink(outside.join("linked.zip"), archives.join("linked.zip")).unwrap();
        let zips = ContentStore::<PathBuf>::new(
            &roots.shared_root,
            crate::resources::resources_base_path::ResourcesBasePath::MinecraftMapArchives,
            ".zip",
        );
        assert!(zips.path_by_slug("linked").is_err());

        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn restores_examples_at_a_new_root_with_a_current_marker() {
        let base = tempfile::tempdir().unwrap();
        let mut roots = roots(base.path().to_owned());
        let unpacker = ResourcesUnpacker::new("version");
        assert!(unpacker.unpack(&roots).unwrap());
        assert!(roots.quarantine_root.is_dir());
        assert!(roots.shared_root.join("minecraft_maps_previews").is_dir());
        assert!(roots.content_root.join("minecraft_servers").is_dir());
        assert!(
            roots
                .shared_root
                .join("minecraft_servers_previews")
                .is_dir()
        );
        assert!(
            roots
                .examples_root
                .join("minecraft_servers/minecraft_server.example.yaml")
                .is_file()
        );
        assert!(roots.shared_root.join("minecraft_worlds_previews").is_dir());
        assert!(roots.shared_root.join("minecraft_screenshots").is_dir());
        assert!(roots.content_root.join("instructions").is_dir());
        assert!(roots.quarantine_root.is_dir());
        assert!(roots.content_root.join("instructions_markdown").is_dir());
        assert!(roots.examples_root.join("instructions").is_dir());
        assert!(roots.examples_root.join("minecraft_screenshots").is_dir());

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
        assert_eq!(
            std::fs::read(
                roots
                    .examples_root
                    .join("instructions/instruction.example.yaml")
            )
            .unwrap(),
            include_bytes!("../resources_data/examples/instructions/instruction.example.yaml")
        );
        assert_eq!(
            std::fs::read(
                roots
                    .examples_root
                    .join("minecraft_screenshots/minecraft_screenshot.example.yaml")
            )
            .unwrap(),
            include_bytes!(
                "../resources_data/examples/minecraft_screenshots/minecraft_screenshot.example.yaml"
            )
        );
        assert!(!unpacker.unpack(&roots).unwrap());
        assert!(roots.quarantine_root.is_dir());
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

        let unpacker = ResourcesUnpacker::new("test-version");
        assert!(unpacker.unpack(&roots).unwrap());

        let example = base.join("examples/minecraft_maps/minecraft_map.example.yaml");
        assert_eq!(
            std::fs::read(&example).unwrap(),
            include_bytes!("../resources_data/examples/minecraft_maps/minecraft_map.example.yaml")
        );
        assert_eq!(
            std::fs::read(base.join("examples/instructions/instruction.example.yaml")).unwrap(),
            include_bytes!("../resources_data/examples/instructions/instruction.example.yaml")
        );
        assert!(roots.content_root.join("minecraft_maps").is_dir());
        assert_eq!(
            std::fs::read_to_string(roots.examples_root.join(MARKER_FILE))
                .unwrap()
                .trim(),
            "test-version"
        );

        let operator_yaml = b"# Operator's copy\n";
        std::fs::write(&example, operator_yaml).unwrap();
        assert!(!unpacker.unpack(&roots).unwrap());
        assert_eq!(std::fs::read(&example).unwrap(), operator_yaml);

        let upgraded = ResourcesUnpacker::new("next-version");
        assert!(upgraded.unpack(&roots).unwrap());
        assert_eq!(std::fs::read(&example).unwrap(), operator_yaml);
    }
}
