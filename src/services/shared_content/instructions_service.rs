use std::collections::HashMap;
use std::io;
use std::sync::{Arc, Mutex, RwLock};

use crate::domain::http::api_v0_shared_instructions_markdown_res::ApiV0SharedInstructionsMarkdownRes;
use crate::domain::http::api_v0_shared_instructions_yaml_res::ApiV0SharedInstructionsYamlRes;
use crate::domain::shared_content::{content_store::ContentStore, instruction::Instruction};
use crate::scheduler::rebuild_index::rebuild_index_scheduler::{IndexRebuildable, RebuildFuture};

const REFRESH_SECONDS: u64 = 20;

type PublicInstruction = ApiV0SharedInstructionsYamlRes;
type PublicMarkdown = ApiV0SharedInstructionsMarkdownRes;

struct Catalog {
    slugs: Arc<Vec<String>>,
    instructions: HashMap<String, io::Result<Option<Arc<PublicInstruction>>>>,
    markdown: HashMap<String, io::Result<Option<Arc<PublicMarkdown>>>>,
}

/// Application-facing access to instruction metadata and Markdown bodies.
///
/// Publishes one in-memory snapshot of the instructions so list, metadata and
/// Markdown requests do not touch the disk. The snapshot is rebuilt by the
/// index scheduler.
#[derive(Clone)]
pub struct InstructionsService {
    instructions: Arc<ContentStore<Instruction>>,
    instructions_markdown: Arc<ContentStore<String>>,
    catalog: Arc<RwLock<Arc<Catalog>>>,
    rebuild_lock: Arc<Mutex<()>>,
}

impl InstructionsService {
    pub fn new(
        instructions: Arc<ContentStore<Instruction>>,
        instructions_markdown: Arc<ContentStore<String>>,
    ) -> Self {
        let catalog = Self::scan(&instructions, &instructions_markdown, true);
        Self {
            instructions,
            instructions_markdown,
            catalog: Arc::new(RwLock::new(Arc::new(catalog))),
            rebuild_lock: Arc::new(Mutex::new(())),
        }
    }

    fn scan(
        instructions: &ContentStore<Instruction>,
        markdown: &ContentStore<String>,
        rescan: bool,
    ) -> Catalog {
        if rescan {
            instructions.rebuild_slug_list();
        }
        let slugs = instructions.slugs();
        let mut instructions_map = HashMap::new();
        let mut markdown_map = HashMap::new();
        for slug in &slugs {
            let instruction = instructions.get_by_slug(slug).map(|instruction| {
                instruction.map(|value| Arc::new(PublicInstruction::from(&value)))
            });
            let markdown_entry = match &instruction {
                Ok(None) => Ok(None),
                Ok(Some(_)) => markdown.get_by_slug(slug).map(|markdown| {
                    markdown.map(|value| Arc::new(PublicMarkdown { markdown: value }))
                }),
                Err(error) => Err(io::Error::new(error.kind(), error.to_string())),
            };
            instructions_map.insert(slug.clone(), instruction);
            markdown_map.insert(slug.clone(), markdown_entry);
        }
        Catalog {
            slugs: Arc::new(slugs),
            instructions: instructions_map,
            markdown: markdown_map,
        }
    }

    fn rebuild_catalog(&self) {
        let _guard = self.rebuild_lock.lock().unwrap_or_else(|e| e.into_inner());
        let catalog = Arc::new(Self::scan(
            &self.instructions,
            &self.instructions_markdown,
            true,
        ));
        let previous = {
            let mut current = self.catalog.write().unwrap_or_else(|e| e.into_inner());
            std::mem::replace(&mut *current, catalog)
        };
        drop(previous);
    }

    fn snapshot(&self) -> Arc<Catalog> {
        Arc::clone(&self.catalog.read().unwrap_or_else(|e| e.into_inner()))
    }

    pub fn get_instructions_list(&self) -> Arc<Vec<String>> {
        Arc::clone(&self.snapshot().slugs)
    }

    pub fn get_instruction(&self, slug: &str) -> io::Result<Option<Arc<PublicInstruction>>> {
        match self.snapshot().instructions.get(slug) {
            Some(Ok(Some(instruction))) => Ok(Some(Arc::clone(instruction))),
            Some(Ok(None)) | None => Ok(None),
            Some(Err(error)) => Err(io::Error::new(error.kind(), error.to_string())),
        }
    }

    pub fn get_instruction_markdown(&self, slug: &str) -> io::Result<Option<Arc<PublicMarkdown>>> {
        match self.snapshot().markdown.get(slug) {
            Some(Ok(Some(markdown))) => Ok(Some(Arc::clone(markdown))),
            Some(Ok(None)) => Ok(None),
            Some(Err(error)) => Err(io::Error::new(error.kind(), error.to_string())),
            None => Ok(None),
        }
    }
}

impl IndexRebuildable for InstructionsService {
    fn rebuild_index(&self) -> RebuildFuture<'_> {
        let service = self.clone();
        Box::pin(async move {
            tokio::task::spawn_blocking(move || service.rebuild_catalog()).await?;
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

    #[tokio::test]
    async fn markdown_is_served_from_cache_until_next_rebuild() {
        use crate::scheduler::rebuild_index::rebuild_index_scheduler::IndexRebuildable;

        let dir = TempDir::new();
        write_instruction(dir.path(), "alpha", "Alpha");
        let markdown_dir = dir.path().join("instructions_markdown");
        fs::create_dir_all(&markdown_dir).unwrap();
        fs::write(markdown_dir.join("alpha.md"), "# Old").unwrap();
        let service = service(dir.path());

        fs::write(markdown_dir.join("alpha.md"), "# New").unwrap();
        write_instruction(dir.path(), "beta", "Beta");
        fs::write(markdown_dir.join("beta.md"), "# Beta").unwrap();

        assert_eq!(
            service
                .get_instruction_markdown("alpha")
                .unwrap()
                .unwrap()
                .markdown,
            "# Old"
        );
        assert!(service.get_instruction("beta").unwrap().is_none());

        service.rebuild_index().await.unwrap();

        assert_eq!(
            service
                .get_instruction_markdown("alpha")
                .unwrap()
                .unwrap()
                .markdown,
            "# New"
        );
        assert_eq!(
            service
                .get_instruction_markdown("beta")
                .unwrap()
                .unwrap()
                .markdown,
            "# Beta"
        );
    }
}
