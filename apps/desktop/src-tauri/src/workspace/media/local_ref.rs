//! Reference images stay inside the private media folder.
//! The suffix is ignored; only the file magic is trusted.

use std::{fs, io::{Read, Write}};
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
    hud_platform_win::acl::private_directory(&folder)?;
    let path = folder.join(format!("{}.{}", uuid::Uuid::new_v4(), extension));
    hud_platform_win::acl::private_file(&path, true).and_then(|mut file| file.write_all(bytes)).map_err(|error| error.to_string())?;
    Ok((path, mime))
}

pub(super) fn read_reference(store: &super::Store, path: &str) -> Result<(Vec<u8>, &'static str), String> {
    let directory = store.media_directory()?.join("refs");
    let path = Path::new(path);
    let name = path.strip_prefix(&directory).ok().and_then(|path| path.file_name())
        .ok_or("Choose an imported reference image.")?;
    if path != directory.join(name) { return Err("Invalid reference image path.".into()); }
    let anchor = directory.parent().and_then(|parent| parent.parent()).ok_or("Missing media data directory.")?
        .canonicalize().map_err(|error| error.to_string())?;
    let file = super::super::memory::checked_path(&anchor, &anchor.join("workspace-media/refs").join(name))?;
    let mut bytes = Vec::new();
    fs::File::open(file).and_then(|file| file.take(LIMIT as u64 + 1).read_to_end(&mut bytes)).map_err(|error| error.to_string())?;
    let mime = sniff(&bytes)?;
    Ok((bytes,mime))
}

pub fn export_target(root: &Path, relative: &str) -> Result<PathBuf, String> {
    if relative.split(['/', '\\']).any(|part| {
        let part = part.trim_end_matches(['.', ' ']).to_ascii_lowercase();
        part == ".git" || part.starts_with(".env") || part.contains(':')
    }) { return Err("That path is not available for export.".into()); }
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
