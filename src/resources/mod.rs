//! Runtime resource paths and installation of the bundled example.

pub(crate) mod disk_path;
mod error;
pub(crate) mod resources_base_path;
mod resources_unpacker;

pub use resources_unpacker::{ResourceRoots, ResourcesUnpacker};
