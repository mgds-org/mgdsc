use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

/// Minecraft worlds that existed on the MGDS Minecraft servers.
/// These are worlds where people simply played, rather than maps for
/// completing challenges or hosting events such as hide-and-seek.
#[allow(dead_code)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MinecraftWorld {
    /// Value used to build the download URL. Must be unique.
    slug: String,

    /// World name shown on the page.
    name: String,

    /// World description.
    description: String,

    /// Minecraft version the world was created for.
    minecraft_version: String,

    /// Date when the world was released.
    release_date: NaiveDate,

    /// Whether the world is published.
    published: bool,

    /// SHA-256 checksum of the world zip (64 hex characters).
    zip_sha256: String,
}

#[allow(dead_code)]
impl MinecraftWorld {
    /// Creates a world from its stored metadata.
    pub fn new(
        slug: String,
        name: String,
        description: String,
        minecraft_version: String,
        release_date: NaiveDate,
        published: bool,
        zip_sha256: String,
    ) -> Self {
        Self {
            slug,
            name,
            description,
            minecraft_version,
            release_date,
            published,
            zip_sha256,
        }
    }

    pub fn slug(&self) -> &str {
        &self.slug
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn description(&self) -> &str {
        &self.description
    }

    pub fn minecraft_version(&self) -> &str {
        &self.minecraft_version
    }

    pub fn release_date(&self) -> NaiveDate {
        self.release_date
    }

    pub fn published(&self) -> bool {
        self.published
    }

    pub fn zip_sha256(&self) -> &str {
        &self.zip_sha256
    }
}

impl super::content_item::ContentItem for MinecraftWorld {
    fn parse(bytes: &[u8], slug: &str) -> std::io::Result<Self> {
        let item = super::content_item::parse_yaml(bytes, slug, Self::slug)?;
        super::content_item::validate_checksum(item.zip_sha256())?;
        Ok(item)
    }
}
