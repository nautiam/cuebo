//! The Cuebo project file: model, validation, and reading and writing `.cuebo` files.

mod backup;
mod io;
mod model;
mod names;
mod paths;
mod template;

pub use backup::{backup_name, backup_origin, is_backup, write_backup};
pub use io::{load, save, write_atomic, Loaded, MediaStatus, SCHEMA_VERSION};
pub use model::{
    validate, Cue, CueType, CueTypeVisibility, EndOfTrack, MediaRef, MediaSlot, MediaSlots,
    Project, ProjectError, Track, Trigger, TriggerKind, MAX_SLOT_GAIN_DB, MIN_SLOT_GAIN_DB,
};
pub use names::safe_file_stem;
pub use paths::{relative_to, resolve_media};
pub use template::{
    list_templates, load_template, save_template, TemplateType, MAX_TEMPLATE_TYPES,
    TEMPLATE_EXTENSION,
};
