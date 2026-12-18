use super::error::ResourcesError;

/// Runtime resource directories shared by startup and map storage.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ResourcesBasePath {
    /// Minecraft map ZIP archives shared from the Discord server.
    MapArchives,
    /// Minecraft server world ZIP archives.
    WorldArchives,

    /// Minecraft map and world preview images.
    MapPreviews,
    WorldPreviews,

    /// Minecraft map YAML holding map metadata.
    MapMetadata,

    /// Minecraft world YAML metadata.
    WorldMetadata,
    /// Example Minecraft world YAML.
    ExampleWorldMetadata,

    /// Example Minecraft map YAML, unpacked into the examples root.
    ExampleMapMetadata,
}

impl ResourcesBasePath {
    /// Every directory that must exist on disk (for empty forks).
    pub const ALL: [ResourcesBasePath; 8] = [
        ResourcesBasePath::MapArchives,
        ResourcesBasePath::WorldArchives,
        ResourcesBasePath::MapPreviews,
        ResourcesBasePath::WorldPreviews,
        ResourcesBasePath::MapMetadata,
        ResourcesBasePath::WorldMetadata,
        ResourcesBasePath::ExampleWorldMetadata,
        ResourcesBasePath::ExampleMapMetadata,
    ];

    /// The destination directory, always ending with `'/'`.
    pub fn base_path(self) -> &'static str {
        match self {
            Self::MapArchives => "minecraft_maps_zips/",
            Self::WorldArchives => "minecraft_worlds_zips/",
            Self::MapPreviews => "minecraft_maps_previews/",
            Self::WorldPreviews => "minecraft_worlds_previews/",
            Self::MapMetadata | Self::ExampleMapMetadata => "minecraft_maps/",
            Self::WorldMetadata | Self::ExampleWorldMetadata => "minecraft_worlds/",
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
                ResourcesBasePath::MapMetadata.resolve(name),
                Err(ResourcesError::InvalidResourceName),
                "name {name:?} should be rejected"
            );
        }
    }
}
