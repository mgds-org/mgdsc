use crate::resources::disk_path::checked_child;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::RwLock;

use tracing::{error, warn};

use crate::domain::shared_content::instruction::Instruction;
use crate::resources::resources_base_path::ResourcesBasePath;

const YAML_EXTENSION: &str = ".yaml";

/// Access to the instruction metadata stored on disk.
///
/// Owns the content-side concerns: it reads instruction YAML files from the
/// operator-managed content root, keeps the list of available slugs and parses
/// raw YAML bytes into [`Instruction`] values. It deliberately contains no
/// public API or business rules; those belong to
/// [`crate::services::shared_content::instructions_service::InstructionsService`].
pub struct Instructions {
    /// Configured content root.
    root: PathBuf,
    /// Slugs currently known to the store, sorted alphabetically.
    slugs: RwLock<Vec<String>>,
}

#[allow(dead_code)]
impl Instructions {
    /// Creates an instruction store that reads instruction YAML from
    /// `content_root/instructions/` and immediately scans it for slugs.
    ///
    /// The scan cost grows with the number of files, but parsing happens only
    /// when a specific instruction is requested.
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

    /// All instruction slugs available in the content root, sorted
    /// alphabetically.
    ///
    /// The returned slugs are file names without the `.yaml` extension.
    pub fn slugs(&self) -> Vec<String> {
        self.slugs.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Reads and validates the instruction metadata for a slug.
    ///
    /// Missing files and invalid lookup slugs return `Ok(None)`.
    pub fn get_by_slug(&self, slug: &str) -> io::Result<Option<Instruction>> {
        if slug.is_empty() {
            return Ok(None);
        }
        let Ok(relative) =
            ResourcesBasePath::InstructionsMetadata.resolve(&format!("{slug}{YAML_EXTENSION}"))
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
        let instruction =
            Self::parse(&bytes).map_err(|error| invalid(&format!("invalid YAML: {error}")))?;
        if instruction.slug() != slug {
            return Err(invalid(&format!(
                "slug {:?} must match filename slug {slug:?}",
                instruction.slug()
            )));
        }
        Ok(Some(instruction))
    }

    /// Reads the Markdown body stored for a slug.
    ///
    /// The body lives in `instructions_markdown/<slug>.md`. Missing files and
    /// invalid lookup slugs return `Ok(None)`.
    pub fn get_markdown_by_slug(&self, slug: &str) -> io::Result<Option<String>> {
        if slug.is_empty() {
            return Ok(None);
        }
        let Ok(relative) = ResourcesBasePath::InstructionsMarkdown.resolve(&format!("{slug}.md"))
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
        String::from_utf8(bytes)
            .map(Some)
            .map_err(|_| invalid("markdown must be valid UTF-8"))
    }

    /// Parses raw YAML bytes into an [`Instruction`].
    pub fn parse(yaml_bytes: &[u8]) -> Result<Instruction, serde_yaml::Error> {
        serde_yaml::from_slice(yaml_bytes)
    }

    /// Lists `*.yaml` file names under `root` and strips the extension.
    ///
    /// A missing or unreadable directory yields an empty list: an instruction
    /// store without content is valid.
    fn scan_slugs(root: &Path) -> Vec<String> {
        let Ok(root) = checked_child(
            root,
            Path::new(ResourcesBasePath::InstructionsMetadata.base_path()),
        ) else {
            return Vec::new();
        };
        if !root.is_dir() {
            warn!("Instructions directory does not exist: {}", root.display());
            return Vec::new();
        }

        let entries = match fs::read_dir(&root) {
            Ok(entries) => entries,
            Err(error) => {
                error!("Failed to list instructions in {}: {error}", root.display());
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

#[cfg(test)]
mod tests {
    use super::Instructions;
    use std::fs;
    use std::path::{Path, PathBuf};

    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> Self {
            let unique = format!(
                "mgdsc-instructions-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            );
            let path = std::env::temp_dir().join(unique);
            fs::create_dir_all(path.join("instructions")).unwrap();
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

    fn write_instruction(content_root: &Path, slug: &str) {
        let yaml = format!(
            r#"slug: "{slug}"
name: "Test instruction"
authors:
  - "Author"
description: "Description"
createDate: 2026-01-01
tags:
  - "tag"
"#
        );
        fs::write(
            content_root
                .join("instructions")
                .join(format!("{slug}.yaml")),
            yaml,
        )
        .unwrap();
    }

    #[test]
    fn lists_yaml_files_as_sorted_slugs() {
        let dir = TempDir::new();
        write_instruction(dir.path(), "zeta");
        write_instruction(dir.path(), "alpha");
        fs::write(dir.path().join("instructions").join("notes.txt"), "x").unwrap();

        let instructions = Instructions::new(dir.path());
        assert_eq!(
            instructions.slugs(),
            vec!["alpha".to_owned(), "zeta".to_owned()]
        );
    }

    #[test]
    fn packaged_example_parses() {
        let yaml =
            include_bytes!("../../resources_data/examples/instructions/instruction.example.yaml");
        let instruction = Instructions::parse(yaml).expect("example YAML should parse");
        assert_eq!(instruction.slug(), "example-instruction");
    }

    #[test]
    fn missing_directory_yields_empty_store() {
        let dir = TempDir::new();
        let instructions = Instructions::new(dir.path().join("does-not-exist"));
        assert!(instructions.slugs().is_empty());
        assert!(instructions.get_by_slug("anything").unwrap().is_none());
    }

    #[test]
    fn parses_instruction_yaml() {
        let dir = TempDir::new();
        write_instruction(dir.path(), "example-instruction");

        let instructions = Instructions::new(dir.path());
        let instruction = instructions
            .get_by_slug("example-instruction")
            .unwrap()
            .expect("instruction should parse");

        assert_eq!(instruction.slug(), "example-instruction");
        assert_eq!(instruction.name(), "Test instruction");
        assert_eq!(instruction.authors(), ["Author".to_owned()]);
        assert_eq!(instruction.description(), "Description");
        assert_eq!(instruction.create_date().to_string(), "2026-01-01");
        assert_eq!(instruction.tags(), ["tag".to_owned()]);
    }

    #[test]
    fn rebuild_picks_up_new_files() {
        let dir = TempDir::new();
        let instructions = Instructions::new(dir.path());
        assert!(instructions.slugs().is_empty());

        write_instruction(dir.path(), "late");
        instructions.rebuild_slug_list();

        assert_eq!(instructions.slugs(), vec!["late".to_owned()]);
    }

    #[test]
    fn reads_markdown_body_and_reports_invalid_utf8() {
        let dir = TempDir::new();
        write_instruction(dir.path(), "example");
        let markdown = dir.path().join("instructions_markdown");
        fs::create_dir_all(&markdown).unwrap();

        let instructions = Instructions::new(dir.path());
        assert_eq!(instructions.get_markdown_by_slug("example").unwrap(), None);

        fs::write(markdown.join("example.md"), "# Hello\n").unwrap();
        assert_eq!(
            instructions.get_markdown_by_slug("example").unwrap(),
            Some("# Hello\n".to_owned())
        );
        assert_eq!(
            instructions.get_markdown_by_slug("../example").unwrap(),
            None
        );

        fs::write(markdown.join("broken.md"), [0xff, 0xfe]).unwrap();
        let error = instructions.get_markdown_by_slug("broken").unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::InvalidData);
    }

    #[test]
    fn rejects_mismatched_slug_and_invalid_yaml() {
        let dir = TempDir::new();
        write_instruction(dir.path(), "example");
        let path = dir.path().join("instructions/example.yaml");
        let yaml = fs::read_to_string(&path).unwrap();
        let instructions = Instructions::new(dir.path());

        for (invalid_yaml, expected_message) in [
            (
                yaml.replace("slug: \"example\"", "slug: \"other\""),
                "must match filename slug",
            ),
            ("slug: [".to_owned(), "invalid YAML"),
        ] {
            fs::write(&path, invalid_yaml).unwrap();
            let error = instructions.get_by_slug("example").unwrap_err();
            assert_eq!(error.kind(), std::io::ErrorKind::InvalidData);
            let message = error.to_string();
            assert!(message.contains("example.yaml"));
            assert!(message.contains(expected_message));
        }
    }

    #[test]
    fn rejects_unknown_and_invalid_slugs() {
        let dir = TempDir::new();
        write_instruction(dir.path(), "known");
        let instructions = Instructions::new(dir.path());

        assert!(instructions.get_by_slug("").unwrap().is_none());
        assert!(instructions.get_by_slug("unknown").unwrap().is_none());
        assert!(instructions.get_by_slug("../known").unwrap().is_none());
        assert!(
            instructions
                .get_by_slug("known/../known")
                .unwrap()
                .is_none()
        );
    }
}
