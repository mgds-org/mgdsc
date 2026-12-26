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
pub struct Instruction {
    /// Instruction slug
    slug: String,
    /// Instruction name.
    name: String,
    /// Instruction authors.
    authors: Vec<String>,
    /// Instruction description.
    description: String,
    /// Instruction create date.
    create_date: NaiveDate,
    /// Instruction tags.
    tags: Vec<String>
}

impl Instruction {
    /// Creates a map from its stored metadata.
    #[allow(dead_code)]
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        slug: String,
        name: String,
        authors: Vec<String>,
        description: String,
        create_date: NaiveDate,
        tags: Vec<String>,
    ) -> Self {
        Self {
            slug,
            name,
            authors,
            description,
            create_date,
            tags,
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

    pub fn create_date(&self) -> NaiveDate {
        self.create_date
    }

    pub fn tags(&self) -> &[String] {
        &self.tags
    }

}
