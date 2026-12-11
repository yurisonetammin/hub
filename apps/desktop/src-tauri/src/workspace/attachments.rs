//! Pasted images land in a private folder. The composer keeps the path, not the bytes.

use super::store::Store;
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

pub fn merge(store: &Store, text: &str, attachments: &[String]) -> Result<String, String> {
    if attachments.is_empty() {
        return Ok(text.to_owned());
    }
    if attachments.len() > 4 {
        return Err("Attach at most 4 images.".into());
    }
    let dir = store.0.parent().ok_or("The workbench data folder is unavailable.")?.join("workspace-attachments");
    hud_platform_win::acl::private_directory(&dir)?;
    prune(&dir);
    let mut text = text.to_owned();
    for (index, raw) in attachments.iter().enumerate() {
        let path = save(&dir, index, raw)?;
        text.push_str("\n[[image:");
        text.push_str(&path.to_string_lossy());
        text.push_str("]]");
    }
    Ok(text)
}

pub fn claude_content(text: &str) -> Value {
    let mut blocks = Vec::new();
    walk_images(text, &mut |before, image| {
        if !before.is_empty() {
            blocks.push(json!({"type":"text","text":before}));
        }
        if let Some((data, media)) = image {
            blocks.push(json!({"type":"image","source":{"type":"base64","media_type":media,"data":STANDARD.encode(data)}}));
        }
    });
    if blocks.is_empty() {
        blocks.push(json!({"type":"text","text":text}));
    }
    Value::Array(blocks)
}

pub fn codex_input(text: &str) -> Value {
    let mut items = Vec::new();
    walk_images(text, &mut |before, image| {
        if !before.is_empty() {
            items.push(json!({"type":"text","text":before,"text_elements":[]}));
        }
        if let Some((data, media)) = image {
            items.push(json!({"type":"image","image_url":format!("data:{media};base64,{}", STANDARD.encode(data))}));
        }
    });
    if items.is_empty() {
        items.push(json!({"type":"text","text":text,"text_elements":[]}));
    }
    Value::Array(items)
}

fn walk_images(text: &str, visit: &mut dyn FnMut(&str, Option<(Vec<u8>, &'static str)>)) {
    let mut rest = text;
    let mut tail = false;
    while let Some(start) = rest.find("[[image:") {
        tail = true;
        let (before, after) = rest.split_at(start);
        let after = &after["[[image:".len()..];
        let Some(end) = after.find("]]") else { break };
        let path = &after[..end];
        visit(before, read_image(path));
        rest = &after[end + 2..];
    }
    if !tail || !rest.is_empty() {
        visit(rest, None);
    }
}

fn read_image(path: &str) -> Option<(Vec<u8>, &'static str)> {
    let bytes = std::fs::read(path).ok().filter(|bytes| bytes.len() <= 1_500_000 && !bytes.is_empty())?;
    kind_of(&bytes).map(|(_ext, media)| (bytes, media))
}

fn kind_of(bytes: &[u8]) -> Option<(&'static str, &'static str)> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some(("png", "image/png"))
    } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        Some(("jpg", "image/jpeg"))
    } else if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some(("webp", "image/webp"))
    } else {
        None
    }
}

fn save(dir: &Path, index: usize, raw: &str) -> Result<PathBuf, String> {
    let data = raw.split_once(',').map(|(_, data)| data).unwrap_or(raw);
    let bytes = STANDARD.decode(data.trim()).map_err(|_| "The attached image could not be read.".to_owned())?;
    if bytes.len() > 1_500_000 || bytes.is_empty() {
        return Err("The attached image is empty or larger than 1.5 MB.".into());
    }
    let (ext, _media) = kind_of(&bytes).ok_or("Only PNG, JPEG, and WebP images can be attached.")?;
    let path = dir.join(format!("{}-{index}.{ext}", uuid::Uuid::new_v4()));
    std::fs::write(&path, bytes).map_err(|error| error.to_string())?;
    Ok(path)
}

pub fn prune(dir: &Path) {
    let cutoff = SystemTime::now().checked_sub(Duration::from_secs(7 * 24 * 60 * 60)).unwrap_or(SystemTime::UNIX_EPOCH);
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        if entry.metadata().and_then(|meta| meta.modified()).is_ok_and(|time| time < cutoff) {
            let _ = std::fs::remove_file(path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jpeg_and_webp_keep_their_bytes_for_claude_and_codex() {
        let dir = crate::test_support::TempDir::new().unwrap();
        let jpeg = dir.path().join("a.jpg");
        let webp = dir.path().join("b.webp");
        std::fs::write(&jpeg, [0xff, 0xd8, 0xff, 0x00]).unwrap();
        let mut webp_bytes = b"RIFF".to_vec();
        webp_bytes.extend_from_slice(&12u32.to_le_bytes());
        webp_bytes.extend_from_slice(b"WEBP");
        std::fs::write(&webp, &webp_bytes).unwrap();
        let text = format!("see\n[[image:{}]]\n[[image:{}]]", jpeg.display(), webp.display());
        let claude = claude_content(&text);
        let claude_images: Vec<_> = claude.as_array().unwrap().iter().filter(|block| block["type"] == "image").collect();
        assert_eq!(claude_images[0]["source"]["media_type"], "image/jpeg");
        assert_eq!(claude_images[1]["source"]["media_type"], "image/webp");
        assert!(claude_images[0]["source"]["data"].as_str().unwrap().len() > 4);
        let codex = codex_input(&text);
        let codex_images: Vec<_> = codex.as_array().unwrap().iter().filter(|item| item["type"] == "image").collect();
        assert!(codex_images[0]["image_url"].as_str().unwrap().starts_with("data:image/jpeg;base64,"));
        assert!(codex_images[1]["image_url"].as_str().unwrap().starts_with("data:image/webp;base64,"));
        assert!(!codex.to_string().contains("[[image:"));
    }

    #[test]
    fn old_attachments_are_removed_after_seven_days() {
        let dir = crate::test_support::TempDir::new().unwrap();
        let old = dir.path().join("old.png");
        let fresh = dir.path().join("fresh.png");
        std::fs::write(&old, b"\x89PNG").unwrap();
        std::fs::write(&fresh, b"\x89PNG").unwrap();
        let file = std::fs::File::options().write(true).open(&old).unwrap();
        file.set_modified(SystemTime::now() - Duration::from_secs(8 * 24 * 60 * 60)).unwrap();
        prune(dir.path());
        assert!(!old.exists());
        assert!(fresh.exists());
    }
}
