use std::io;
use std::sync::Arc;

use crate::domain::http::api_v0_shared_minecraft_screenshots_yaml_res::ApiV0SharedMinecraftScreenshotsYamlRes;
use crate::domain::shared_content::{
    content_store::ContentStore, minecraft_screenshot::MinecraftScreenshot,
};
use crate::scheduler::rebuild_index::rebuild_index_scheduler::{IndexRebuildable, RebuildFuture};

const REFRESH_SECONDS: u64 = 20;

type PublicScreenshot = ApiV0SharedMinecraftScreenshotsYamlRes;

/// Application-facing access to Minecraft screenshot metadata.
#[derive(Clone)]
pub struct MinecraftScreenshotsService {
    screenshots: Arc<ContentStore<MinecraftScreenshot>>,
}

impl MinecraftScreenshotsService {
    pub fn new(screenshots: Arc<ContentStore<MinecraftScreenshot>>) -> Self {
        screenshots.rebuild_slug_list();
        Self { screenshots }
    }

    pub fn get_screenshots_list(&self) -> Arc<Vec<String>> {
        Arc::new(self.screenshots.slugs())
    }

    pub fn get_screenshot(&self, slug: &str) -> io::Result<Option<Arc<PublicScreenshot>>> {
        self.screenshots
            .get_by_slug(slug)
            .map(|screenshot| screenshot.map(|value| Arc::new(PublicScreenshot::from(&value))))
    }
}

impl IndexRebuildable for MinecraftScreenshotsService {
    fn rebuild_index(&self) -> RebuildFuture<'_> {
        let service = self.clone();
        Box::pin(async move {
            tokio::task::spawn_blocking(move || service.screenshots.rebuild_slug_list()).await?;
            Ok(())
        })
    }

    fn rebuild_index_duration_in_seconds(&self) -> u64 {
        REFRESH_SECONDS
    }
}

#[cfg(test)]
mod tests {
    use super::MinecraftScreenshotsService;
    use crate::domain::shared_content::{
        content_store::ContentStore, minecraft_screenshot::MinecraftScreenshot,
    };
    use crate::resources::resources_base_path::ResourcesBasePath;
    use std::fs;
    use std::sync::Arc;

    fn write_screenshot(root: &std::path::Path, slug: &str, name: &str) {
        fs::write(
            root.join("minecraft_screenshots")
                .join(format!("{slug}.yaml")),
            format!("slug: {slug}\nname: {name}\ntags: [sky]\n"),
        )
        .unwrap();
    }

    fn service(root: &std::path::Path) -> MinecraftScreenshotsService {
        MinecraftScreenshotsService::new(Arc::new(ContentStore::<MinecraftScreenshot>::new(
            root,
            ResourcesBasePath::MinecraftScreenshotMetadata,
            ".yaml",
        )))
    }

    #[test]
    fn public_list_contains_sorted_slugs() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("minecraft_screenshots")).unwrap();
        write_screenshot(dir.path(), "beta", "Beta");
        write_screenshot(dir.path(), "alpha", "Alpha");

        assert_eq!(
            *service(dir.path()).get_screenshots_list(),
            ["alpha", "beta"]
        );
    }

    #[test]
    fn public_screenshot_maps_metadata_fields() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("minecraft_screenshots")).unwrap();
        write_screenshot(dir.path(), "alpha", "Alpha");

        let screenshot = service(dir.path())
            .get_screenshot("alpha")
            .unwrap()
            .expect("screenshot should exist");

        assert_eq!(screenshot.slug, "alpha");
        assert_eq!(screenshot.name, "Alpha");
        assert_eq!(screenshot.tags, ["sky"]);
    }

    #[test]
    fn unknown_and_invalid_slugs_are_not_public() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("minecraft_screenshots")).unwrap();
        write_screenshot(dir.path(), "known", "Known");
        let service = service(dir.path());

        assert!(service.get_screenshot("unknown").unwrap().is_none());
        assert!(service.get_screenshot("../known").unwrap().is_none());
        assert!(service.get_screenshot("").unwrap().is_none());
    }

    #[test]
    fn invalid_metadata_is_reported_as_io_error() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("minecraft_screenshots")).unwrap();
        fs::write(
            dir.path().join("minecraft_screenshots/broken.yaml"),
            "slug: other\nname: Broken\ntags: []\n",
        )
        .unwrap();

        let error = service(dir.path()).get_screenshot("broken").unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::InvalidData);
    }

    #[tokio::test]
    async fn rebuild_index_refreshes_screenshot_list() {
        use crate::scheduler::rebuild_index::rebuild_index_scheduler::IndexRebuildable;

        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("minecraft_screenshots")).unwrap();
        let service = service(dir.path());
        assert!(service.get_screenshots_list().is_empty());

        write_screenshot(dir.path(), "late", "Late");
        service.rebuild_index().await.unwrap();

        assert_eq!(*service.get_screenshots_list(), ["late"]);
        assert_eq!(service.rebuild_index_duration_in_seconds(), 20);
    }
}
