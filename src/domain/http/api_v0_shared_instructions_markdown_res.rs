use serde::Serialize;

/// Public Markdown body of an instruction.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ApiV0SharedInstructionsMarkdownRes {
    pub markdown: String,
}
