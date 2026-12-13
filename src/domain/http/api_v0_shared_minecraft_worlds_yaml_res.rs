use crate::domain::shared_content::minecraft_world::MinecraftWorld;
use chrono::NaiveDate;
use serde::Serialize;

/// Public world metadata, excluding the publication flag.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ApiV0SharedMinecraftWorldsYamlRes {
    pub slug: String,
    pub name: String,
    pub description: String,
    pub minecraft_version: String,
    pub release_date: NaiveDate,
    pub zip_sha256: String,
}
impl From<&MinecraftWorld> for ApiV0SharedMinecraftWorldsYamlRes {
    fn from(world: &MinecraftWorld) -> Self {
        Self {
            slug: world.slug().to_owned(),
            name: world.name().to_owned(),
            description: world.description().to_owned(),
            minecraft_version: world.minecraft_version().to_owned(),
            release_date: world.release_date(),
            zip_sha256: world.zip_sha256().to_owned(),
        }
    }
}
