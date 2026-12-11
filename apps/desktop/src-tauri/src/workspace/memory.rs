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
    Ok(root.join(relative))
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
    Preferences { room: String, shared: bool, auto_inject: bool },
    Accept { id: String, #[serde(default)] accept: bool },
}

pub(crate) fn command(store: &super::store::Store, action: Command) -> Result<serde_json::Value, String> {
    match action {
        Command::List { room } => {
            let project = store.project_of_room(&room)?;
            let (shared, auto_inject) = preferences(store, &project)?;
            let core = read(store, &project, "core.md")?;
            Ok(serde_json::json!({ "core": truncate_utf8(&core, 4000), "proposals": store.memory_proposals(&project)?, "shared": shared, "autoInject": auto_inject }))
        }
        Command::Read { room, path } => {
            let text = read(store, &store.project_of_room(&room)?, &path)?;
            Ok(serde_json::json!({ "text": truncate_utf8(&text, 4000) }))
        }
        Command::Propose { room, file, title, content } => {
            memory_file(Path::new(""), &file)?;
            let project = store.project_of_room(&room)?;
            let id = store.propose_memory(&project, &file, &title, &content, None)?;
            Ok(serde_json::json!({ "id": id, "status": "pending" }))
        }
        Command::Preferences { room, shared, auto_inject } => {
            let project = store.project_of_room(&room)?;
            store.connect()?.execute("INSERT INTO project_memory_pref(project,shared,auto_inject) VALUES(?1,?2,?3)
                ON CONFLICT(project) DO UPDATE SET shared=excluded.shared,auto_inject=excluded.auto_inject",
                rusqlite::params![project, shared, auto_inject]).map_err(|error| error.to_string())?;
            Ok(serde_json::json!(true))
        }
        Command::Accept { id, accept } => {
            store.decide_memory(&id, accept, |project, file, content| {
                let (anchor, directory, shared) = location(store, project)?;
                let target = checked_path(&anchor, &memory_file(&directory, file)?)?;
                save_markdown(&target, content, !shared, true)
            })?;
            Ok(serde_json::json!({ "accepted": accept }))
        }
    }
}

fn inject_block(core: &str, source: &str) -> String {
    let body = truncate_utf8(core.trim(), 4000);
    if body.is_empty() {
        return String::new();
    }
    format!("Project memory from {source}. Verify it before treating it as a rule.\n{body}\n")
}

use super::Store;
use rusqlite::OptionalExtension;

fn preferences(store: &Store, project: &str) -> Result<(bool, bool), String> {
    store.connect()?.query_row(
        "SELECT shared,auto_inject FROM project_memory_pref WHERE project=?1",
        [project], |row| Ok((row.get(0)?, row.get(1)?)),
    ).optional().map(|row| row.unwrap_or((true, true))).map_err(|error| error.to_string())
}

fn location(store: &Store, project: &str) -> Result<(PathBuf, PathBuf, bool), String> {
    let project = super::canonical_id(project)?;
    let shared = preferences(store, &project)?.0;
    let anchor = if shared {
        PathBuf::from(store.project_root(&project)?)
    } else {
        store.0.parent().ok_or("Missing workspace data directory.")?.to_owned()
    }.canonicalize().map_err(|error| error.to_string())?;
    let directory = if shared { anchor.join(".agent-hud/memory") } else { anchor.join("project-memory").join(project) };
    Ok((anchor, directory, shared))
}

pub(super) fn checked_path(anchor: &Path, path: &Path) -> Result<PathBuf, String> {
    let relative = path.strip_prefix(anchor).map_err(|_| "The path leaves its directory.")?;
    let mut current = anchor.to_owned();
    for part in relative.components() {
        let std::path::Component::Normal(name) = part else { return Err("Invalid workspace path.".into()); };
        current.push(name);
        match std::fs::symlink_metadata(&current) {
            Ok(_) if current.canonicalize().is_ok_and(|resolved| resolved == current) => {}
            Ok(_) => return Err("The path contains a redirected file or directory.".into()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.to_string()),
        }
    }
    Ok(path.to_owned())
}

pub(super) fn save_markdown(path: &Path, content: &str, private: bool, replace: bool) -> Result<(), String> {
    use std::io::Write;
    let parent = path.parent().ok_or("Missing file directory.")?;
    if private {
        hud_platform_win::acl::private_directory(parent)?;
    } else {
        std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    let mut output = tempfile::NamedTempFile::new_in(parent).map_err(|error| error.to_string())?;
    if private { hud_platform_win::acl::private_file(output.path(), false).map_err(|error| error.to_string())?; }
    output.write_all(content.as_bytes()).map_err(|error| error.to_string())?;
    if replace { output.persist(path) } else { output.persist_noclobber(path) }
        .map(|_| ()).map_err(|error| error.to_string())
}

pub(super) fn read(store: &Store, project: &str, path: &str) -> Result<String, String> {
    use std::io::Read;
    let (anchor, directory, _) = location(store, project)?;
    let path = checked_path(&anchor, &memory_file(&directory, path)?)?;
    match std::fs::File::open(path) {
        Ok(file) => {
            let mut bytes = Vec::new();
            file.take(64 * 1024).read_to_end(&mut bytes).map_err(|error| error.to_string())?;
            Ok(String::from_utf8_lossy(&bytes).into_owned())
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        Err(error) => Err(error.to_string()),
    }
}

pub(super) fn search(store: &Store, project: &str, query: &str) -> Result<Vec<serde_json::Value>, String> {
    let query = super::bounded(query, 200)?.to_lowercase();
    let (anchor, directory, _) = location(store, project)?;
    let mut files = vec!["core.md".to_owned()];
    if let Ok(entries) = std::fs::read_dir(checked_path(&anchor, &directory.join("topics"))?) {
        files.extend(entries.flatten().filter_map(|entry| {
            let relative = format!("topics/{}", entry.file_name().to_str()?);
            memory_file(&directory, &relative).ok().map(|_| relative)
        }));
    }
    files.sort();
    let mut matches = Vec::new();
    for path in files {
        let text = read(store, project, &path)?;
        let title = text.lines().find_map(|line| line.strip_prefix("# ")).unwrap_or(&path);
        let snippet = text.lines().find(|line| line.to_lowercase().contains(&query));
        if snippet.is_some() || title.to_lowercase().contains(&query) || path.to_lowercase().contains(&query) {
            matches.push(serde_json::json!({"path": path, "title": truncate_utf8(title, 240), "snippet": truncate_utf8(snippet.unwrap_or(title), 600)}));
            if matches.len() == 20 { break; }
        }
    }
    Ok(matches)
}

pub(super) fn context(store: &Store, room: &str) -> Result<String, String> {
    let project = store.project_of_room(room)?;
    let (shared, auto_inject) = preferences(store, &project)?;
    if !auto_inject { return Ok(String::new()); }
    let (_, directory, _) = location(store, &project)?;
    let source = if shared { ".agent-hud/memory/core.md".into() } else { directory.join("core.md").display().to_string() };
    Ok(inject_block(&read(store, &project, "core.md")?, &source))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn searches_topics_and_injects_only_the_selected_memory_location() {
        let dir = crate::test_support::TempDir::new().unwrap();
        let project = dir.path().join("project");
        std::fs::create_dir(&project).unwrap();
        let store = Store::initialize(dir.path().join("workspace.sqlite")).unwrap();
        let room = store.open_project(&project,"Main").unwrap();
        let project_id = store.project_of_room(&room).unwrap();
        let core = store.propose_memory(&project_id,"core.md","Core","Shared instructions",None).unwrap();
        command(&store,Command::Accept {id:core,accept:true}).unwrap();
        assert!(context(&store,&room).unwrap().contains("Shared instructions"));
        command(&store,Command::Preferences {room:room.clone(),shared:false,auto_inject:true}).unwrap();
        assert!(context(&store,&room).unwrap().is_empty());
        let topic = store.propose_memory(&project_id,"topics/api.md","API","\x23 Request limits\nRetry for sixty seconds.",None).unwrap();
        command(&store,Command::Accept {id:topic,accept:true}).unwrap();
        assert_eq!(search(&store,&project_id,"REQUEST LIMITS").unwrap()[0]["path"],"topics/api.md");
        assert_eq!(search(&store,&project_id,"retry").unwrap()[0]["snippet"],"Retry for sixty seconds.");
        command(&store,Command::Preferences {room:room.clone(),shared:true,auto_inject:false}).unwrap();
        assert!(search(&store,&project_id,"retry").unwrap().is_empty());
        assert!(context(&store,&room).unwrap().is_empty());
    }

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
