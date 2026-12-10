//! Import a reference image and copy a finished asset into the project.
//! Video bytes stay on disk; this module never returns them as base64.

use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::{json, Value};
use std::fs;

use super::local_ref;
use super::super::store::Store;

pub fn import(store: &Store, data_base64: Option<&str>, file_path: Option<&str>) -> Result<Value, String> {
    let bytes = if let Some(data) = data_base64.filter(|value| !value.trim().is_empty()) {
        if data.len() > 12 * 1024 * 1024 {
            return Err("Reference images must be a PNG, JPEG, or WEBP under 8 MB.".into());
        }
        STANDARD.decode(data.trim()).map_err(|_| "The reference image encoding is invalid.".to_owned())?
    } else if let Some(path) = file_path.filter(|value| !value.trim().is_empty()) {
        let meta = fs::metadata(path).map_err(|error| error.to_string())?;
        if meta.len() > 8 * 1024 * 1024 {
            return Err("Reference images must be a PNG, JPEG, or WEBP under 8 MB.".into());
        }
        fs::read(path).map_err(|error| error.to_string())?
    } else {
        return Err("Choose a PNG, JPEG, or WEBP image.".into());
    };
    let mime = local_ref::sniff(&bytes)?;
    let (path, _) = local_ref::store_reference(&store.media_directory()?, &bytes)?;
    Ok(json!({ "path": path, "mime": mime }))
}

pub fn export_job(store: &Store, room: &str, job: &str, relative: &str) -> Result<Value, String> {
    let root = std::path::PathBuf::from(store.root(room)?);
    let target = local_ref::export_target(&root, relative)?;
    let (source, _mime) = store.media_asset(job)?;
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    fs::copy(&source, &target).map_err(|error| error.to_string())?;
    store.note_export(job, relative)?;
    Ok(json!({ "path": relative, "copied": true }))
}
