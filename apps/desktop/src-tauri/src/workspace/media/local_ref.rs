//! Reference images stay inside the private media folder.
//! The suffix is ignored; only the file magic is trusted.

use std::fs;
use std::path::{Path, PathBuf};

const LIMIT: usize = 8 * 1024 * 1024;

pub fn sniff(bytes: &[u8]) -> Result<&'static str, String> {
    if bytes.len() > LIMIT || bytes.len() < 12 {
        return Err("Reference images must be a PNG, JPEG, or WEBP under 8 MB.".into());
    }
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Ok("image/png")
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Ok("image/jpeg")
    } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        Ok("image/webp")
    } else {
        Err("That file is not a PNG, JPEG, or WEBP image.".into())
    }
}

pub fn store_reference(directory: &Path, bytes: &[u8]) -> Result<(PathBuf, &'static str), String> {
    let mime = sniff(bytes)?;
    let extension = match mime {
        "image/png" => "png",
        "image/jpeg" => "jpg",
        _ => "webp",
    };
    let folder = directory.join("refs");
    fs::create_dir_all(&folder).map_err(|error| error.to_string())?;
    let path = folder.join(format!("{}.{}", uuid::Uuid::new_v4(), extension));
    fs::write(&path, bytes).map_err(|error| error.to_string())?;
    Ok((path, mime))
}

pub fn export_target(root: &Path, relative: &str) -> Result<PathBuf, String> {
    super::super::paths::contained_file(root, relative)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TempDir;

    #[test]
    fn fake_suffixes_and_escaping_exports_are_rejected() {
        assert!(sniff(b"not-an-image-file!!").is_err());
        assert!(sniff(b"\x89PNG\r\n\x1a\nrest-of").is_ok());
        let dir = TempDir::new().unwrap();
        assert!(export_target(dir.path(), "../outside.png").is_err());
        assert!(export_target(dir.path(), ".git/hooks/pre-commit").is_err());
        assert!(export_target(dir.path(), "public/assets/hero.png").is_ok());
    }
}
