use crate::domain::shared_content::instruction::Instruction;
use chrono::NaiveDate;
use serde::Serialize;

/// Public instruction metadata.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ApiV0SharedInstructionsYamlRes {
    pub slug: String,
    pub name: String,
    pub authors: Vec<String>,
    pub description: String,
    pub create_date: NaiveDate,
    pub tags: Vec<String>,
}

impl From<&Instruction> for ApiV0SharedInstructionsYamlRes {
    fn from(instruction: &Instruction) -> Self {
        Self {
            slug: instruction.slug().to_owned(),
            name: instruction.name().to_owned(),
            authors: instruction.authors().to_vec(),
            description: instruction.description().to_owned(),
            create_date: instruction.create_date(),
            tags: instruction.tags().to_vec(),
        }
    }
}
