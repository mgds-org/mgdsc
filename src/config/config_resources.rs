use serde::Deserialize;

/// Configured roots for runtime resources.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ConfigResources {
    /// Legacy setting accepted for compatibility with existing configs.
    #[serde(rename = "maxCacheableSize", default)]
    _legacy_max_cacheable_size: u64,

    /// Templates and static assets served by nginx (HTML, CSS, JS, images,
    /// partials).
    pub static_base_path: String,

    /// Operator-managed metadata that can change without rebuilding the server
    /// (for example, map YAML).
    pub content_base_path: String,

    /// Large shared files such as Minecraft map ZIP archives.
    pub shared_base_path: String,

    /// Example files copied out for the operator, never served over HTTP.
    pub examples_base_path: String,
}
