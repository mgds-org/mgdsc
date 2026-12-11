use std::fmt;
use std::io;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResourcesError {
    InvalidResourceName,
    NestedRoots,
    Io(String),
}

impl fmt::Display for ResourcesError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidResourceName => {
                f.write_str("invalid resource name: path traversal is not allowed")
            }
            Self::NestedRoots => {
                f.write_str("configured resource roots must be separate, non-nested directories")
            }
            Self::Io(message) => write!(f, "resource I/O failed: {message}"),
        }
    }
}

impl std::error::Error for ResourcesError {}

impl From<io::Error> for ResourcesError {
    fn from(error: io::Error) -> Self {
        Self::Io(error.to_string())
    }
}
