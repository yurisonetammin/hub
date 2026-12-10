//! Pasted images land in a private folder. The composer keeps the path, not the bytes.

use super::store::Store;
use base64::{engine::general_purpose::STANDARD, Engine};
use std::path::{Path, PathBuf};

pub fn merge(store: &Store, text: &str, attachments: &[String]) -> Result<String, String> {
    if attachments.is_empty() {
        return Ok(text.to_owned());
    }
    if attachments.len() > 4 {
        return Err("Attach at most 4 images.".into());
    }
    let dir = store.0.parent().ok_or("The workbench data folder is unavailable.")?.join("workspace-attachments");
    hud_platform_win::acl::private_directory(&dir)?;
    let mut text = text.to_owned();
    for (index, raw) in attachments.iter().enumerate() {
        let path = save(&dir, index, raw)?;
        text.push_str("\n[[image:");
        text.push_str(&path.to_string_lossy());
        text.push_str("]]");
    }
    Ok(text)
}

pub fn claude_content(text: &str) -> serde_json::Value {
    let mut blocks = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find("[[image:") {
        let (before, after) = rest.split_at(start);
        if !before.is_empty() {
            blocks.push(serde_json::json!({"type":"text","text":before}));
        }
        let after = &after["[[image:".len()..];
        let Some(end) = after.find("]]") else { break };
        let path = &after[..end];
        if let Some(data) = std::fs::read(path).ok().filter(|bytes| bytes.len() <= 1_500_000 && bytes.starts_with(b"\x89PNG")) {
            blocks.push(serde_json::json!({"type":"image","source":{"type":"base64","media_type":"image/png","data":STANDARD.encode(data)}}));
        } else {
            blocks.push(serde_json::json!({"type":"text","text":format!("[[image:{path}]]")}));
        }
        rest = &after[end + 2..];
    }
    if !rest.is_empty() || blocks.is_empty() {
        blocks.push(serde_json::json!({"type":"text","text":rest}));
    }
    serde_json::Value::Array(blocks)
}

fn save(dir: &Path, index: usize, raw: &str) -> Result<PathBuf, String> {
    let data = raw.split_once(',').map(|(_, data)| data).unwrap_or(raw);
    if raw.contains("image/") && !raw.contains("image/png") && !raw.contains("image/jpeg") && !raw.contains("image/webp") {
        return Err("Only PNG, JPEG, and WebP images can be attached.".into());
    }
    let bytes = STANDARD.decode(data.trim()).map_err(|_| "The attached image could not be read.".to_owned())?;
    if bytes.len() > 1_500_000 || bytes.is_empty() {
        return Err("The attached image is empty or larger than 1.5 MB.".into());
    }
    let path = dir.join(format!("{}-{index}.png", uuid::Uuid::new_v4()));
    std::fs::write(&path, bytes).map_err(|error| error.to_string())?;
    Ok(path)
}
