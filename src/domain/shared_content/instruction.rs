use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

/// Metadata of a single shared instruction stored on disk.
///
/// The structure mirrors the YAML file layout (`camelCase` keys), so it is used
/// both as the deserialization target for `data/content/instructions/*.yaml`
/// and as the internal domain object. The public HTTP representation lives in
/// [`crate::domain::http::api_v0_shared_instructions_yaml_res`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Instruction {
    /// Instruction slug
    slug: String,
    /// Instruction name.
    name: String,
    /// Instruction authors.
    authors: Vec<String>,
    /// Instruction description.
    description: String,
    /// Instruction create date.
    create_date: NaiveDate,
    /// Instruction tags.
    tags: Vec<String>,
}

impl Instruction {
    /// Creates an instruction from its stored metadata.
    #[allow(dead_code)]
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        slug: String,
        name: String,
        authors: Vec<String>,
        description: String,
        create_date: NaiveDate,
        tags: Vec<String>,
    ) -> Self {
        Self {
            slug,
            name,
            authors,
            description,
            create_date,
            tags,
        }
    }

    pub fn slug(&self) -> &str {
        &self.slug
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn authors(&self) -> &[String] {
        &self.authors
    }

    pub fn description(&self) -> &str {
        &self.description
    }

    pub fn create_date(&self) -> NaiveDate {
        self.create_date
    }

    pub fn tags(&self) -> &[String] {
        &self.tags
    }
}

impl super::content_item::ContentItem for Instruction {
    fn parse(bytes: &[u8], slug: &str) -> std::io::Result<Self> {
        super::content_item::parse_yaml(bytes, slug, Self::slug)
    }
}
#[cfg(test)]
mod tests {
    use super::Instruction;
    use crate::domain::shared_content::content_store::ContentStore;
    use crate::resources::resources_base_path::ResourcesBasePath;
    use std::fs;
    use std::path::Path;
    use tempfile::TempDir;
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
    fn packaged_example_parses() {
        let yaml =
            include_bytes!("../../resources_data/examples/instructions/instruction.example.yaml");
        let instruction =
            <Instruction as crate::domain::shared_content::content_item::ContentItem>::parse(
                yaml,
                "example-instruction",
            )
            .expect("example YAML should parse");
        assert_eq!(instruction.slug(), "example-instruction");
    }

    #[test]
    fn parses_instruction_yaml() {
        let dir = TempDir::new().unwrap();
        fs::create_dir_all(dir.path().join("instructions")).unwrap();
        write_instruction(dir.path(), "example-instruction");

        let instructions = ContentStore::<Instruction>::new(
            dir.path(),
            ResourcesBasePath::InstructionsMetadata,
            ".yaml",
        );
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
    fn reads_markdown_body_and_reports_invalid_utf8() {
        let dir = TempDir::new().unwrap();
        fs::create_dir_all(dir.path().join("instructions")).unwrap();
        write_instruction(dir.path(), "example");
        let markdown = dir.path().join("instructions_markdown");
        fs::create_dir_all(&markdown).unwrap();

        let instructions =
            ContentStore::<String>::new(dir.path(), ResourcesBasePath::InstructionsMarkdown, ".md");
        assert_eq!(instructions.get_by_slug("example").unwrap(), None);

        fs::write(markdown.join("example.md"), "# Hello\n").unwrap();
        assert_eq!(
            instructions.get_by_slug("example").unwrap(),
            Some("# Hello\n".to_owned())
        );
        assert_eq!(instructions.get_by_slug("../example").unwrap(), None);

        fs::write(markdown.join("broken.md"), [0xff, 0xfe]).unwrap();
        let error = instructions.get_by_slug("broken").unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::InvalidData);
    }

    #[test]
    fn rejects_mismatched_slug_and_invalid_yaml() {
        let dir = TempDir::new().unwrap();
        fs::create_dir_all(dir.path().join("instructions")).unwrap();
        write_instruction(dir.path(), "example");
        let path = dir.path().join("instructions/example.yaml");
        let yaml = fs::read_to_string(&path).unwrap();
        let instructions = ContentStore::<Instruction>::new(
            dir.path(),
            ResourcesBasePath::InstructionsMetadata,
            ".yaml",
        );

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
        let dir = TempDir::new().unwrap();
        fs::create_dir_all(dir.path().join("instructions")).unwrap();
        write_instruction(dir.path(), "known");
        let instructions = ContentStore::<Instruction>::new(
            dir.path(),
            ResourcesBasePath::InstructionsMetadata,
            ".yaml",
        );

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
