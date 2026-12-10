//! Project memory is a few markdown files plus an approval queue.
//! Agents propose changes; a person accepts them before they are injected.

use std::path::{Path, PathBuf};

pub fn slug(name: &str) -> Result<String, String> {
    let slug = name.trim().to_ascii_lowercase().replace(' ', "-");
    if slug.is_empty() || slug.contains("..") || !slug.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == '-') {
        return Err("Use a short memory file name without a path.".into());
    }
    Ok(slug)
}

pub fn memory_file(root: &Path, relative: &str) -> Result<PathBuf, String> {
    let relative = relative.trim().trim_start_matches("./");
    if relative.contains("..") || relative.contains('\\') || relative.starts_with('/') {
        return Err("That memory path leaves the memory folder.".into());
    }
    let ok = relative == "core.md" || relative.strip_prefix("topics/").is_some_and(|name| name.ends_with(".md") && slug(name.trim_end_matches(".md")).is_ok());
    if !ok {
        return Err("Memory files are core.md or topics/<name>.md.".into());
    }
    Ok(root.join(".agent-hud").join("memory").join(relative))
}

pub fn truncate_utf8(text: &str, max_bytes: usize) -> &str {
    if text.len() <= max_bytes {
        return text;
    }
    let mut end = max_bytes;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

pub fn frontmatter(text: &str) -> (String, String) {
    let Some(rest) = text.strip_prefix("---\n").or_else(|| text.strip_prefix("---\r\n")) else {
        return (String::new(), String::new());
    };
    let Some((head, _)) = rest.split_once("\n---") else {
        return (String::new(), String::new());
    };
    let mut name = String::new();
    let mut description = String::new();
    let mut multiline = false;
    for line in head.lines() {
        if multiline {
            if line.starts_with(' ') || line.starts_with('\t') {
                if !description.is_empty() { description.push('\n'); }
                description.push_str(line.trim());
                continue;
            }
            multiline = false;
        }
        if let Some(value) = line.strip_prefix("name:") {
            name = unquote(value.trim());
        } else if let Some(value) = line.strip_prefix("description:") {
            let value = value.trim();
            if value == "|" || value == ">" {
                multiline = true;
            } else {
                description = unquote(value);
            }
        }
    }
    (name, description)
}

fn unquote(value: &str) -> String {
    value.trim_matches(|ch| ch == '"' || ch == '\'').to_owned()
}

#[derive(serde::Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum Command {
    List { room: String },
    Read { room: String, path: String },
    Propose { room: String, file: String, title: String, content: String },
    Accept { id: String, #[serde(default)] accept: bool },
}

pub(crate) fn command(store: &super::store::Store, action: Command) -> Result<serde_json::Value, String> {
    match action {
        Command::List { room } => {
            let root = std::path::PathBuf::from(store.root(&room)?);
            let project = store.project_of_room(&room)?;
            let core = std::fs::read_to_string(memory_file(&root, "core.md")?).unwrap_or_default();
            Ok(serde_json::json!({ "core": truncate_utf8(&core, 4000), "proposals": store.memory_proposals(&project)? }))
        }
        Command::Read { room, path } => {
            let file = memory_file(Path::new(&store.root(&room)?), &path)?;
            let text = std::fs::read_to_string(file).unwrap_or_default();
            Ok(serde_json::json!({ "text": truncate_utf8(&text, 4000) }))
        }
        Command::Propose { room, file, title, content } => {
            let root = store.root(&room)?;
            memory_file(Path::new(&root), &file)?;
            let project = store.project_of_room(&room)?;
            let id = store.propose_memory(&project, &file, &title, &content, None)?;
            Ok(serde_json::json!({ "id": id, "status": "pending" }))
        }
        Command::Accept { id, accept } => {
            let (project, file, content) = store.decide_memory(&id, accept)?;
            if accept {
                let root = store.project_root(&project)?;
                let path = memory_file(Path::new(&root), &file)?;
                if let Some(parent) = path.parent() {
                    std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
                }
                std::fs::write(&path, content).map_err(|error| error.to_string())?;
            }
            Ok(serde_json::json!({ "accepted": accept }))
        }
    }
}

#[allow(dead_code)]
pub fn inject_block(core: &str) -> String {
    let body = truncate_utf8(core.trim(), 4000);
    if body.is_empty() {
        return String::new();
    }
    format!("Project memory from .agent-hud/memory/core.md. Verify it before treating it as a rule.\n{body}\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_traversal_and_keeps_utf8_boundaries() {
        let root = Path::new("E:/project");
        assert!(memory_file(root, "../secret.md").is_err());
        assert!(memory_file(root, "topics/../../core.md").is_err());
        assert!(memory_file(root, "topics/api.md").is_ok());
        let text = "你好世界";
        let cut = truncate_utf8(text, 5);
        assert!(cut.is_char_boundary(cut.len()));
        assert!(text.starts_with(cut));
        let (name, description) = frontmatter("---\nname: \"review\"\ndescription: |\n  Line one\n  Line two\n---\nbody");
        assert_eq!(name, "review");
        assert!(description.contains("Line one") && description.contains("Line two"));
        let (missing, _) = frontmatter("no frontmatter");
        assert!(missing.is_empty());
    }
}
