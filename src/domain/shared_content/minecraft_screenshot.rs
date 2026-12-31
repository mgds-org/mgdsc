use serde::{Deserialize, Serialize};

/// Metadata of a single shared Minecraft screenshot.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MinecraftScreenshot {
    /// Screenshot slug.
    slug: String,
    /// Screenshot name.
    name: String,
    /// Screenshot tags.
    tags: Vec<String>,
}

impl MinecraftScreenshot {
    /// Creates a screenshot from its metadata.
    #[allow(dead_code)]
    pub fn new(slug: String, name: String, tags: Vec<String>) -> Self {
        Self { slug, name, tags }
    }

    pub fn slug(&self) -> &str {
        &self.slug
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn tags(&self) -> &[String] {
        &self.tags
    }
}

impl super::content_item::ContentItem for MinecraftScreenshot {
    fn parse(bytes: &[u8], slug: &str) -> std::io::Result<Self> {
        super::content_item::parse_yaml(bytes, slug, Self::slug)
    }
}

#[cfg(test)]
mod tests {
    use super::MinecraftScreenshot;
    use crate::domain::shared_content::content_store::ContentStore;
    use crate::resources::resources_base_path::ResourcesBasePath;

    #[test]
    fn loads_screenshot_metadata_by_slug() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("minecraft_screenshots");
        std::fs::create_dir(&dir).unwrap();
        std::fs::write(
            dir.join("sunset.yaml"),
            "slug: sunset\nname: Sunset\ntags: [sky]",
        )
        .unwrap();
        let store = ContentStore::<MinecraftScreenshot>::new(
            root.path(),
            ResourcesBasePath::MinecraftScreenshotMetadata,
            ".yaml",
        );
        let item = store.get_by_slug("sunset").unwrap().unwrap();
        assert_eq!(item.name(), "Sunset");
        assert_eq!(item.tags(), ["sky"]);
    }
}
