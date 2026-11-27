//! Antigravity JSONL transcript discovery, client-surface classification, and
//! content cleaning (`brain/<id>/.system_generated/logs/transcript.jsonl`).
use super::gemini_roots;
use crate::agents::common::is_recently_modified;
use crate::agents::types::ScanContext;
use serde_json::Value;
use std::path::{Path, PathBuf};

/// Storage folder names for the 3 official Antigravity client surfaces.
pub const SURFACE_DIRS: [&str; 3] = ["antigravity", "antigravity-ide", "antigravity-cli"];

/// Recent-activity window (seconds) for auto-discovered transcript files.
const RECENT_WINDOW_SECS: u64 = 30 * 60;

/// Infers the Antigravity client surface (`Desktop`, `IDE`, or `CLI`) from a
/// storage path (`~/.gemini/antigravity`, `~/.gemini/antigravity-ide`, or
/// `~/.gemini/antigravity-cli`).
pub fn client_from_path(path: &Path) -> Option<String> {
    for part in path.components() {
        let Some(name) = part.as_os_str().to_str() else {
            continue;
        };
        match name.to_ascii_lowercase().as_str() {
            "antigravity-cli" => return Some("CLI".into()),
            "antigravity-ide" => return Some("IDE".into()),
            "antigravity" => return Some("Desktop".into()),
            _ => {}
        }
    }
    None
}

/// Extracts the conversation UUID from an Antigravity `brain/<id>/...` or
/// `conversations/<id>.db` path.
pub fn session_id_from_path(path: &Path) -> Option<String> {
    let mut parts = path.components();
    while let Some(part) = parts.next() {
        if part.as_os_str().eq_ignore_ascii_case("brain") {
            if let Some(id) = parts.next().and_then(|c| c.as_os_str().to_str()) {
                let trimmed = id.trim();
                if !trimmed.is_empty() {
                    return Some(trimmed.to_owned());
                }
            }
        }
    }
    path.file_stem()
        .and_then(|s| s.to_str())
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != "transcript" && *s != "transcript_full")
        .map(str::to_owned)
}

/// Extracts the clean user request text from Antigravity's `<USER_REQUEST>`
/// wrapper and strips `<ADDITIONAL_METADATA>`, `<USER_SETTINGS_CHANGE>`,
/// `<CONTEXT_SUMMARY>`, and `<SYSTEM_MESSAGE>` blocks.
pub fn clean_user_content(raw: &str) -> String {
    if let Some((_, rest)) = raw.split_once("<USER_REQUEST>") {
        if let Some((inside, _)) = rest.split_once("</USER_REQUEST>") {
            return strip_wrapper_tags(inside);
        }
    }
    strip_wrapper_tags(raw)
}

fn strip_wrapper_tags(raw: &str) -> String {
    let mut cleaned = raw.to_owned();
    for (open, close) in [
        ("<ADDITIONAL_METADATA>", "</ADDITIONAL_METADATA>"),
        ("<USER_SETTINGS_CHANGE>", "</USER_SETTINGS_CHANGE>"),
        ("<CONTEXT_SUMMARY>", "</CONTEXT_SUMMARY>"),
        ("<SYSTEM_MESSAGE>", "</SYSTEM_MESSAGE>"),
    ] {
        while let Some(start) = cleaned.find(open) {
            if let Some(end_rel) = cleaned[start..].find(close) {
                let end = start + end_rel + close.len();
                cleaned.replace_range(start..end, "");
            } else {
                cleaned.truncate(start);
                break;
            }
        }
    }
    cleaned.trim().to_owned()
}

/// Returns the non-empty trimmed string value of a JSON node.
pub fn non_empty_text(value: &Value) -> Option<&str> {
    value.as_str().map(str::trim).filter(|s| !s.is_empty())
}

/// Extracts a tool call's name from either `{"name": "..."}` or a bare string.
pub fn tool_name(call: &Value) -> Option<&str> {
    non_empty_text(&call["name"])
        .or_else(|| non_empty_text(&call["tool_name"]))
        .or_else(|| non_empty_text(call))
}

/// Extracts a short single-line title from a user prompt.
pub fn derive_prompt_title(prompt: &str) -> Option<String> {
    let first_line = prompt
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())?;
    let mut chars = first_line.chars();
    let short: String = chars.by_ref().take(72).collect();
    if chars.next().is_some() {
        Some(format!("{short}…"))
    } else {
        Some(short)
    }
}

/// Extracts the last meaningful paragraph from assistant content for activity display.
pub fn last_paragraph(content: &str) -> Option<String> {
    let para = content
        .rsplit("\n\n")
        .map(str::trim)
        .find(|block| !block.is_empty())?;
    let single = para
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let mut chars = single.chars();
    let clipped: String = chars.by_ref().take(120).collect();
    if clipped.is_empty() {
        None
    } else if chars.next().is_some() {
        Some(format!("{clipped}…"))
    } else {
        Some(clipped)
    }
}

/// Discovers recently modified Antigravity `transcript.jsonl` files across all
/// 3 client surfaces (`antigravity`, `antigravity-ide`, `antigravity-cli`).
pub fn discover_transcripts(ctx: &ScanContext) -> Vec<PathBuf> {
    discover_transcripts_with_window(ctx, RECENT_WINDOW_SECS)
}

pub(crate) fn discover_transcripts_with_window(
    ctx: &ScanContext,
    within_secs: u64,
) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for root in gemini_roots(ctx) {
        for surface in SURFACE_DIRS {
            let brain_dir = root.join(surface).join("brain");
            let Ok(entries) = std::fs::read_dir(&brain_dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let conv_dir = entry.path();
                if !conv_dir.is_dir() {
                    continue;
                }
                let transcript = conv_dir
                    .join(".system_generated")
                    .join("logs")
                    .join("transcript.jsonl");
                if transcript.is_file() && is_recently_modified(&transcript, within_secs) {
                    found.push(transcript);
                }
            }
        }
    }
    found.sort();
    found.dedup();
    found
}

#[cfg(test)]
#[path = "transcript_tests.rs"]
mod tests;
