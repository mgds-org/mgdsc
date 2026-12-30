use serde::Deserialize;

/// Configured roots for runtime resources.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ConfigResources {
    /// Legacy setting accepted for compatibility with existing configs.
    #[serde(rename = "maxCacheableSize", default)]
    _legacy_max_cacheable_size: u64,

    /// Operator-managed metadata that can change without rebuilding the server
    /// (for example, map YAML).
    pub content_base_path: String,

    /// Large shared files such as Minecraft map ZIP archives.
    pub shared_base_path: String,

    /// Example files copied out for the operator, never served over HTTP.
    pub examples_base_path: String,

<<<<<<< HEAD
    /// Directory for uploads awaiting validation.
=======
    /// Uploaded content that need to process moderate.
>>>>>>> d1f408d (fix: fix cargo clippy)
    #[serde(default = "default_quarantine_base_path")]
    pub quarantine_base_path: String,
}

fn default_quarantine_base_path() -> String {
    "data/quarantine/".to_owned()
}
