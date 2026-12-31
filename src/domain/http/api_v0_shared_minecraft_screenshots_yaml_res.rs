use crate::domain::shared_content::minecraft_screenshot::MinecraftScreenshot;
use serde::Serialize;

/// Public Minecraft screenshot metadata.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ApiV0SharedMinecraftScreenshotsYamlRes {
    pub slug: String,
    pub name: String,
    pub tags: Vec<String>,
}

impl From<&MinecraftScreenshot> for ApiV0SharedMinecraftScreenshotsYamlRes {
    fn from(screenshot: &MinecraftScreenshot) -> Self {
        Self {
            slug: screenshot.slug().to_owned(),
            name: screenshot.name().to_owned(),
            tags: screenshot.tags().to_vec(),
        }
    }
}
