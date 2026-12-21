use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::io::{write_atomic, write_error};
use crate::model::{check_color, fits_cell};
use crate::names::safe_file_stem;
use crate::ProjectError;

pub const TEMPLATE_EXTENSION: &str = "cuebo-template";
pub const MAX_TEMPLATE_TYPES: usize = 200;

const FORMAT: &str = "cuebo-template";
const SCHEMA_VERSION: u64 = 2;
const MAX_TEMPLATE_BYTES: u64 = 1024 * 1024;
const MAX_TYPE_NAME_CHARS: usize = 40;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TemplateType {
    pub name: String,
    pub color: String,
    /// Version 1 templates have none.
    #[serde(default)]
    pub osc: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct FileOut<'a> {
    format: &'a str,
    schema_version: u64,
    cue_types: &'a [TemplateType],
}

fn io_error(error: std::io::Error) -> ProjectError {
    ProjectError::Io(error.to_string())
}

fn file_in(dir: &Path, stem: &str) -> PathBuf {
    dir.join(format!("{stem}.{TEMPLATE_EXTENSION}"))
}

/// The types with their names trimmed, or `NotATemplate` when any rule is broken.
fn checked(types: &[TemplateType]) -> Result<Vec<TemplateType>, ProjectError> {
    if types.len() > MAX_TEMPLATE_TYPES {
        return Err(ProjectError::NotATemplate);
    }
    types
        .iter()
        .map(|cue_type| {
            let name = cue_type.name.trim();
            if name.is_empty()
                || name.chars().count() > MAX_TYPE_NAME_CHARS
                || check_color(&cue_type.color).is_err()
                || !fits_cell(&cue_type.osc)
            {
                return Err(ProjectError::NotATemplate);
            }
            Ok(TemplateType {
                name: name.to_string(),
                color: cue_type.color.clone(),
                osc: cue_type.osc.clone(),
            })
        })
        .collect()
}

/// Names of the templates in `dir`, without the extension, sorted ignoring case.
pub fn list_templates(dir: &Path) -> Vec<String> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
        .filter_map(|entry| {
            let path = entry.path();
            if path.extension()?.to_str()? != TEMPLATE_EXTENSION {
                return None;
            }
            safe_file_stem(path.file_stem()?.to_str()?).ok()
        })
        .collect();
    names.sort_by_cached_key(|name| (name.to_lowercase(), name.clone()));
    names
}

pub fn load_template(dir: &Path, name: &str) -> Result<Vec<TemplateType>, ProjectError> {
    let path = file_in(dir, &safe_file_stem(name)?);
    let metadata = fs::metadata(&path).map_err(io_error)?;
    if !metadata.is_file() || metadata.len() > MAX_TEMPLATE_BYTES {
        return Err(ProjectError::NotATemplate);
    }
    // The file may have grown since: never take more than the limit and one byte.
    let mut bytes = Vec::new();
    File::open(&path)
        .and_then(|file| file.take(MAX_TEMPLATE_BYTES + 1).read_to_end(&mut bytes))
        .map_err(io_error)?;
    if bytes.len() as u64 > MAX_TEMPLATE_BYTES {
        return Err(ProjectError::NotATemplate);
    }

    let value: Value = serde_json::from_slice(&bytes).map_err(|_| ProjectError::NotATemplate)?;
    if value.get("format").and_then(Value::as_str) != Some(FORMAT)
        || !value
            .get("schemaVersion")
            .and_then(Value::as_u64)
            .is_some_and(|version| (1..=SCHEMA_VERSION).contains(&version))
    {
        return Err(ProjectError::NotATemplate);
    }
    let types: Vec<TemplateType> = value
        .get("cueTypes")
        .cloned()
        .and_then(|types| serde_json::from_value(types).ok())
        .ok_or(ProjectError::NotATemplate)?;
    checked(&types)
}

pub fn save_template(
    dir: &Path,
    name: &str,
    types: &[TemplateType],
    create_new: bool,
) -> Result<(), ProjectError> {
    let path = file_in(dir, &safe_file_stem(name)?);
    let types = checked(types)?;
    let file = FileOut {
        format: FORMAT,
        schema_version: SCHEMA_VERSION,
        cue_types: &types,
    };
    let mut text = serde_json::to_string_pretty(&file)
        .map_err(|error| ProjectError::Invalid(error.to_string()))?;
    text.push('\n');
    fs::create_dir_all(dir).map_err(io_error)?;
    write_atomic(&path, text.as_bytes(), create_new, true).map_err(write_error)
}
