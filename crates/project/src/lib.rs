//! The Cuebo project file: model, validation, and reading and writing `.cuebo` files.

mod io;
mod model;
mod paths;

pub use io::{load, save, Loaded, MediaStatus, SCHEMA_VERSION};
pub use model::{
    validate, Cue, CueType, MediaRef, MediaSlot, MediaSlots, Project, ProjectError, Track,
};
pub use paths::{relative_to, resolve_media};
