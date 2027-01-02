use super::error::ResourcesError;

/// Runtime resource directories shared by startup and map storage.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ResourcesBasePath {
    MinecraftServerMetadata,
    MinecraftServerPreviews,
    ExampleServerMetadata,
    /// Minecraft map ZIP archives shared from the Discord server.
    MinecraftMapArchives,
    /// Minecraft server world ZIP archives.
    MinecraftWorldArchives,
    /// Original Minecraft screenshot files shared from the Discord server.
    MinecraftScreenshotFiles,

    /// Minecraft map and world preview images.
    MinecraftMapPreviews,
    MinecraftWorldPreviews,

    /// Minecraft map YAML holding map metadata.
    MinecraftMapMetadata,

    /// Minecraft world YAML metadata.
    MinecraftWorldMetadata,
    /// Example Minecraft world YAML.
    ExampleWorldMetadata,

    /// Instruction YAML metadata.
    InstructionsMetadata,
    /// Instruction Markdown bodies.
    InstructionsMarkdown,
    MinecraftScreenshotMetadata,
    /// Example Minecraft screenshot YAML.
    ExampleScreenshotMetadata,
    /// Example instruction YAML.
    ExampleInstructionMetadata,

    /// Example Minecraft map YAML, unpacked into the examples root.
    ExampleMapMetadata,
}

impl ResourcesBasePath {
    /// Directories created if missing, including for empty forks.
    pub const ALL: [ResourcesBasePath; 17] = [
        Self::MinecraftServerMetadata,
        Self::MinecraftServerPreviews,
        Self::ExampleServerMetadata,
        ResourcesBasePath::MinecraftMapArchives,
        ResourcesBasePath::MinecraftWorldArchives,
        ResourcesBasePath::MinecraftScreenshotFiles,
        ResourcesBasePath::MinecraftMapPreviews,
        ResourcesBasePath::MinecraftWorldPreviews,
        ResourcesBasePath::MinecraftMapMetadata,
        ResourcesBasePath::MinecraftWorldMetadata,
        ResourcesBasePath::ExampleWorldMetadata,
        ResourcesBasePath::InstructionsMetadata,
        ResourcesBasePath::InstructionsMarkdown,
        ResourcesBasePath::MinecraftScreenshotMetadata,
        ResourcesBasePath::ExampleScreenshotMetadata,
        ResourcesBasePath::ExampleInstructionMetadata,
        ResourcesBasePath::ExampleMapMetadata,
    ];

    /// The destination directory, always ending with `'/'`.
    pub fn base_path(self) -> &'static str {
        match self {
            Self::MinecraftServerMetadata | Self::ExampleServerMetadata => "minecraft_servers/",
            Self::MinecraftServerPreviews => "minecraft_servers_previews/",
            Self::MinecraftMapArchives => "minecraft_maps_zips/",
            Self::MinecraftWorldArchives => "minecraft_worlds_zips/",
            Self::MinecraftScreenshotFiles => "minecraft_screenshots/",
            Self::MinecraftMapPreviews => "minecraft_maps_previews/",
            Self::MinecraftWorldPreviews => "minecraft_worlds_previews/",
            Self::MinecraftMapMetadata | Self::ExampleMapMetadata => "minecraft_maps/",
            Self::MinecraftWorldMetadata | Self::ExampleWorldMetadata => "minecraft_worlds/",
            Self::InstructionsMetadata | Self::ExampleInstructionMetadata => "instructions/",
            Self::MinecraftScreenshotMetadata | Self::ExampleScreenshotMetadata => {
                "minecraft_screenshots/"
            }
            Self::InstructionsMarkdown => "instructions_markdown/",
        }
    }

    /// Resolves the full path for a resource of this type.
    ///
    /// The supplied name is validated before being appended, so path traversal
    /// sequences (`..`, `/`, `\`, `%`) are rejected and a caller can never
    /// address a file outside its own resource directory.
    pub fn resolve(self, name: &str) -> Result<String, ResourcesError> {
        if name.contains("..") || name.contains('/') || name.contains('\\') || name.contains('%') {
            return Err(ResourcesError::InvalidResourceName);
        }
        Ok(format!("{}{}", self.base_path(), name))
    }
}

#[cfg(test)]
mod tests {
    use super::ResourcesBasePath;
    use crate::resources::error::ResourcesError;

    #[test]
    fn resolve_rejects_traversal() {
        for name in ["..", "../x", "a/b", "a\\b", "a%2e%2e"] {
            assert_eq!(
                ResourcesBasePath::MinecraftMapMetadata.resolve(name),
                Err(ResourcesError::InvalidResourceName),
                "name {name:?} should be rejected"
            );
        }
    }
}
