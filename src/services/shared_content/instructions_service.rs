use std::io;
use std::sync::Arc;

use crate::domain::http::api_v0_shared_instructions_markdown_res::ApiV0SharedInstructionsMarkdownRes;
use crate::domain::http::api_v0_shared_instructions_yaml_res::ApiV0SharedInstructionsYamlRes;
use crate::domain::shared_content::{content_store::ContentStore, instruction::Instruction};
use crate::scheduler::rebuild_index::rebuild_index_scheduler::{IndexRebuildable, RebuildFuture};

const REFRESH_SECONDS: u64 = 20;

type PublicInstruction = ApiV0SharedInstructionsYamlRes;
type PublicMarkdown = ApiV0SharedInstructionsMarkdownRes;

/// Application-facing access to instruction metadata.
///
/// Kept as a thin boundary over [`ContentStore<Instruction>`] so future filtering,
/// validation or catalog caching can live here without changing HTTP handlers.
#[derive(Clone)]
pub struct InstructionsService {
    instructions: Arc<ContentStore<Instruction>>,
    markdown: Arc<ContentStore<String>>,
}

impl InstructionsService {
    pub fn new(
        instructions: Arc<ContentStore<Instruction>>,
        markdown: Arc<ContentStore<String>>,
    ) -> Self {
        instructions.rebuild_slug_list();
        Self {
            instructions,
            markdown,
        }
    }

    pub fn get_instructions_list(&self) -> Arc<Vec<String>> {
        Arc::new(self.instructions.slugs())
    }

    pub fn get_instruction(&self, slug: &str) -> io::Result<Option<Arc<PublicInstruction>>> {
        self.instructions
            .get_by_slug(slug)
            .map(|instruction| instruction.map(|value| Arc::new(PublicInstruction::from(&value))))
    }

    pub fn get_instruction_markdown(&self, slug: &str) -> io::Result<Option<Arc<PublicMarkdown>>> {
        if self.instructions.get_by_slug(slug)?.is_none() {
            return Ok(None);
        }
        self.markdown
            .get_by_slug(slug)
            .map(|markdown| markdown.map(|value| Arc::new(PublicMarkdown { markdown: value })))
    }
}

impl IndexRebuildable for InstructionsService {
    fn rebuild_index(&self) -> RebuildFuture<'_> {
        let service = self.clone();
        Box::pin(async move {
            tokio::task::spawn_blocking(move || service.instructions.rebuild_slug_list()).await?;
            Ok(())
        })
    }

    fn rebuild_index_duration_in_seconds(&self) -> u64 {
        REFRESH_SECONDS
    }
}

#[cfg(test)]
mod tests {
    use super::InstructionsService;
    use crate::domain::shared_content::{content_store::ContentStore, instruction::Instruction};
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::sync::Arc;

    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> Self {
            let unique = format!(
                "mgdsc-instructions-service-{}-{}",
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

    fn write_instruction(content_root: &Path, slug: &str, name: &str) {
        let yaml = format!(
            r#"slug: "{slug}"
name: "{name}"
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

    fn service(content_root: &Path) -> InstructionsService {
        InstructionsService::new(
            Arc::new(ContentStore::<Instruction>::new(
                content_root,
                crate::resources::resources_base_path::ResourcesBasePath::InstructionsMetadata,
                ".yaml",
            )),
            Arc::new(ContentStore::<String>::new(
                content_root,
                crate::resources::resources_base_path::ResourcesBasePath::InstructionsMarkdown,
                ".md",
            )),
        )
    }

    #[test]
    fn public_list_contains_sorted_slugs() {
        let dir = TempDir::new();
        write_instruction(dir.path(), "beta", "Beta");
        write_instruction(dir.path(), "alpha", "Alpha");

        assert_eq!(
            *service(dir.path()).get_instructions_list(),
            ["alpha", "beta"]
        );
    }

    #[test]
    fn public_instruction_maps_domain_fields() {
        let dir = TempDir::new();
        write_instruction(dir.path(), "alpha", "Alpha");

        let instruction = service(dir.path())
            .get_instruction("alpha")
            .unwrap()
            .expect("instruction should exist");

        assert_eq!(instruction.slug, "alpha");
        assert_eq!(instruction.name, "Alpha");
        assert_eq!(instruction.authors, ["Author"]);
        assert_eq!(instruction.description, "Description");
        assert_eq!(instruction.create_date.to_string(), "2026-01-01");
        assert_eq!(instruction.tags, ["tag"]);
    }

    #[test]
    fn markdown_requires_metadata_and_matches_public_payload() {
        let dir = TempDir::new();
        write_instruction(dir.path(), "alpha", "Alpha");
        fs::create_dir_all(dir.path().join("instructions_markdown")).unwrap();
        fs::write(
            dir.path().join("instructions_markdown/alpha.md"),
            "# Alpha\n\nSteps.",
        )
        .unwrap();
        fs::write(
            dir.path().join("instructions_markdown/orphan.md"),
            "# Orphan",
        )
        .unwrap();
        let service = service(dir.path());

        let markdown = service
            .get_instruction_markdown("alpha")
            .unwrap()
            .expect("markdown should exist");
        assert_eq!(markdown.markdown, "# Alpha\n\nSteps.");
        assert!(
            service
                .get_instruction_markdown("orphan")
                .unwrap()
                .is_none()
        );
        assert!(service.get_instruction_markdown("alpha").is_ok());
        assert!(
            service
                .get_instruction_markdown("../alpha")
                .unwrap()
                .is_none()
        );
        assert!(service.get_instruction_markdown("").unwrap().is_none());
    }

    #[test]
    fn unknown_and_invalid_slugs_are_not_public() {
        let dir = TempDir::new();
        write_instruction(dir.path(), "known", "Known");
        let service = service(dir.path());

        assert!(service.get_instruction("unknown").unwrap().is_none());
        assert!(service.get_instruction("../known").unwrap().is_none());
        assert!(service.get_instruction("").unwrap().is_none());
    }

    #[test]
    fn invalid_metadata_is_reported_as_io_error() {
        let dir = TempDir::new();
        write_instruction(dir.path(), "broken", "Broken");
        let path = dir.path().join("instructions/broken.yaml");
        let yaml = fs::read_to_string(&path).unwrap();
        fs::write(&path, yaml.replace("slug: \"broken\"", "slug: \"other\"")).unwrap();

        let error = service(dir.path()).get_instruction("broken").unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::InvalidData);
    }

    #[tokio::test]
    async fn rebuild_index_refreshes_instruction_list() {
        use crate::scheduler::rebuild_index::rebuild_index_scheduler::IndexRebuildable;

        let dir = TempDir::new();
        let service = service(dir.path());
        assert!(service.get_instructions_list().is_empty());

        write_instruction(dir.path(), "late", "Late");
        service.rebuild_index().await.unwrap();

        assert_eq!(*service.get_instructions_list(), ["late"]);
        assert_eq!(service.rebuild_index_duration_in_seconds(), 20);
    }
}
