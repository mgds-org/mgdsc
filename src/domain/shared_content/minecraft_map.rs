use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

/// Metadata of a single Minecraft map stored on disk.
///
/// The structure mirrors the YAML file layout (`camelCase` keys), so it is used
/// both as the deserialization target for `data/content/minecraft_maps/*.yaml`
/// and as the internal domain object. The public HTTP representation lives in
/// [`crate::domain::http::api_v0_shared_minecraft_maps_yaml_res`] and
/// deliberately omits the `published` flag.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MinecraftMap {
    /// Value used to build the download URL. Must be unique.
    slug: String,
    /// Map name shown on the page.
    name: String,
    /// Map authors.
    authors: Vec<String>,
    /// Map description.
    description: String,
    /// Map license.
    license: String,
    /// Minecraft map version.
    map_version: String,
    /// Date when the map was released.
    release_date: NaiveDate,
    /// Minecraft version the map was created for.
    minecraft_version: String,
    /// If `true`, the map is visible on the site and the zip can be downloaded.
    published: bool,
    /// If `true`, the map is visible on the site but the zip cannot be
    /// downloaded.
    preview: bool,
    /// SHA-256 checksum of the map zip (64 hex characters).
    zip_sha256: String,
}

impl MinecraftMap {
    /// Creates a map from its stored metadata.
    #[allow(dead_code)]
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        slug: String,
        name: String,
        authors: Vec<String>,
        description: String,
        license: String,
        map_version: String,
        release_date: NaiveDate,
        minecraft_version: String,
        published: bool,
        preview: bool,
        zip_sha256: String,
    ) -> Self {
        Self {
            slug,
            name,
            authors,
            description,
            license,
            map_version,
            release_date,
            minecraft_version,
            published,
            preview,
            zip_sha256,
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

    pub fn license(&self) -> &str {
        &self.license
    }

    pub fn map_version(&self) -> &str {
        &self.map_version
    }

    pub fn release_date(&self) -> NaiveDate {
        self.release_date
    }

    pub fn minecraft_version(&self) -> &str {
        &self.minecraft_version
    }

    pub fn published(&self) -> bool {
        self.published
    }

    pub fn preview(&self) -> bool {
        self.preview
    }

    pub fn zip_sha256(&self) -> &str {
        &self.zip_sha256
    }
}

impl super::content_item::ContentItem for MinecraftMap {
    fn parse(bytes: &[u8], slug: &str) -> std::io::Result<Self> {
        let item = super::content_item::parse_yaml(bytes, slug, Self::slug)?;
        super::content_item::validate_checksum(item.zip_sha256())?;
        Ok(item)
    }
}
#[cfg(test)]
mod tests {
    use super::MinecraftMap;
    use crate::domain::shared_content::content_store::ContentStore;
    use crate::resources::resources_base_path::ResourcesBasePath;
    use std::fs;
    use std::path::Path;
    use tempfile::TempDir;
    fn write_map(content_root: &Path, slug: &str, published: bool) {
        let yaml = format!(
            r#"slug: "{slug}"
name: "Test map"
authors:
  - "Author"
description: "Description"
license: "CC0"
mapVersion: "1.0.0"
releaseDate: 2026-01-01
minecraftVersion: "1.21.4"
published: {published}
preview: false
zipSha256: "0000000000000000000000000000000000000000000000000000000000000000"
"#
        );
        fs::write(
            content_root
                .join("minecraft_maps")
                .join(format!("{slug}.yaml")),
            yaml,
        )
        .unwrap();
    }

    #[test]
    fn parses_map_yaml() {
        let dir = TempDir::new().unwrap();
        fs::create_dir_all(dir.path().join("minecraft_maps")).unwrap();
        write_map(dir.path(), "example-map", true);

        let maps = ContentStore::<MinecraftMap>::new(
            dir.path(),
            ResourcesBasePath::MinecraftMapMetadata,
            ".yaml",
        );
        let map = maps
            .get_by_slug("example-map")
            .unwrap()
            .expect("map should parse");

        assert_eq!(map.slug(), "example-map");
        assert_eq!(map.name(), "Test map");
        assert_eq!(map.authors(), ["Author".to_owned()]);
        assert_eq!(map.release_date().to_string(), "2026-01-01");
        assert!(map.published());
        assert!(!map.preview());
    }

    #[test]
    fn rejects_mismatched_slug_and_invalid_checksum() {
        let dir = TempDir::new().unwrap();
        fs::create_dir_all(dir.path().join("minecraft_maps")).unwrap();
        write_map(dir.path(), "example", true);
        let path = dir.path().join("minecraft_maps/example.yaml");
        let yaml = fs::read_to_string(&path).unwrap();
        let maps = ContentStore::<MinecraftMap>::new(
            dir.path(),
            ResourcesBasePath::MinecraftMapMetadata,
            ".yaml",
        );
        let checksum = "0".repeat(64);

        for (invalid_yaml, expected_message) in [
            (
                yaml.replace("slug: \"example\"", "slug: \"other\""),
                "must match filename slug",
            ),
            (yaml.replace(&checksum, &"0".repeat(63)), "zipSha256"),
            (yaml.replace(&checksum, &"g".repeat(64)), "zipSha256"),
        ] {
            fs::write(&path, invalid_yaml).unwrap();
            let error = maps.get_by_slug("example").unwrap_err();
            assert_eq!(error.kind(), std::io::ErrorKind::InvalidData);
            let message = error.to_string();
            assert!(message.contains("example.yaml"));
            assert!(message.contains(expected_message));
        }

        fs::write(&path, yaml.replace(&checksum, &"A".repeat(64))).unwrap();
        assert!(maps.get_by_slug("example").unwrap().is_some());
    }

    #[test]
    fn rejects_unknown_and_invalid_slugs() {
        let dir = TempDir::new().unwrap();
        fs::create_dir_all(dir.path().join("minecraft_maps")).unwrap();
        write_map(dir.path(), "known", true);
        let maps = ContentStore::<MinecraftMap>::new(
            dir.path(),
            ResourcesBasePath::MinecraftMapMetadata,
            ".yaml",
        );

        assert!(maps.get_by_slug("").unwrap().is_none());
        assert!(maps.get_by_slug("unknown").unwrap().is_none());
        assert!(maps.get_by_slug("../known").unwrap().is_none());
        assert!(maps.get_by_slug("known/../known").unwrap().is_none());
    }
}
