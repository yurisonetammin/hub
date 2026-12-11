//! Discover SKILL.md files already on disk. The workbench does not copy them
//! until a person saves a distilled draft.

use std::fs;
use std::path::{Path, PathBuf};

use super::memory::frontmatter;

#[derive(Clone, Debug)]
pub struct Skill {
    pub id: String,
    pub name: String,
    pub description: String,
    pub path: PathBuf,
}

pub fn discover(roots: &[PathBuf]) -> Vec<Skill> {
    let mut found = Vec::new();
    for root in roots {
        for relative in [".agents/skills", ".claude/skills"] {
            if let Ok(anchor) = root.canonicalize() {
                if let Ok(directory) = super::memory::checked_path(&anchor, &anchor.join(relative)) {
                    walk(&directory, &mut found);
                }
            }
        }
    }
    found.sort_by(|left, right| left.name.cmp(&right.name));
    found
}

fn walk(directory: &Path, found: &mut Vec<Skill>) {
    let Ok(entries) = fs::read_dir(directory) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            let skill = path.join("SKILL.md");
            if skill.is_file() {
                if let Ok(skill) = super::memory::checked_path(directory, &skill) {
                    let Ok(text) = fs::read_to_string(&skill) else { continue };
                    let (name, description) = frontmatter(&text);
                    let id = path.file_name().and_then(|name| name.to_str()).unwrap_or("skill").to_owned();
                    found.push(Skill {
                        name: if name.is_empty() { id.clone() } else { name },
                        description,
                        id,
                        path: skill,
                    });
                }
            }
        }
    }
}

#[derive(serde::Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum Command {
    List { room: String },
    SetEnabled { room: String, id: String, enabled: bool },
    Read { room: String, id: String },
    Save { room: String, name: String, markdown: String },
    DistillTask { room: String, task: String, name: String },
    Distill { name: String, goal: String, steps: String },
}

pub(crate) fn command(store: &super::store::Store, action: Command) -> Result<serde_json::Value, String> {
    match action {
        Command::List { room } => {
            let project = store.project_of_room(&room)?;
            let mut rows = Vec::new();
            for skill in available(store, &room)? {
                rows.push(serde_json::json!({"id": skill.id, "name": skill.name, "description": skill.description,
                    "enabled": enabled(store, &project, &skill.id)?}));
            }
            Ok(serde_json::json!(rows))
        }
        Command::SetEnabled { room, id, enabled } => {
            let project = store.project_of_room(&room)?;
            find(store, &room, &id)?;
            store.connect()?.execute("INSERT INTO project_skill_pref(project,skill_id,enabled) VALUES(?1,?2,?3)
                ON CONFLICT(project,skill_id) DO UPDATE SET enabled=excluded.enabled",
                rusqlite::params![project, id, enabled]).map_err(|error| error.to_string())?;
            Ok(serde_json::json!(true))
        }
        Command::Read { room, id } => {
            let skill = find(store, &room, &id)?;
            let text = fs::read_to_string(&skill.path).map_err(|error| error.to_string())?;
            Ok(serde_json::json!({"markdown": super::memory::truncate_utf8(&text, 12000)}))
        }
        Command::Save { room, name, markdown } => {
            let name = super::memory::slug(&name)?;
            let text = super::bounded(&markdown, 24000)?;
            let (title, description) = frontmatter(text);
            if title.is_empty() || description.is_empty() { return Err("Include name and description in the skill frontmatter.".into()); }
            let root = PathBuf::from(store.root(&room)?).canonicalize().map_err(|error| error.to_string())?;
            let relative = format!(".agents/skills/{name}/SKILL.md");
            let target = super::memory::checked_path(&root, &root.join(&relative))?;
            super::memory::save_markdown(&target, text, false, false)?;
            Ok(serde_json::json!({"path": relative}))
        }
        Command::DistillTask { room, task, name } => {
            let name = super::memory::slug(&name)?;
            let (goal, steps): (String, String) = store.connect()?.query_row(
                "SELECT prompt,COALESCE(result,'') FROM task WHERE room=?1 AND id=?2 AND status='completed'",
                [&room,&task], |row| Ok((row.get(0)?,row.get(1)?)),
            ).map_err(super::store::error)?;
            Ok(serde_json::json!({"markdown":draft(&name,super::memory::truncate_utf8(&goal,6000),super::memory::truncate_utf8(&steps,12000))}))
        }
        Command::Distill { name, goal, steps } => Ok(serde_json::json!({ "markdown": draft(&name, &goal, &steps) })),
    }
}

fn available(store: &super::Store, room: &str) -> Result<Vec<Skill>, String> {
    let root = PathBuf::from(store.root(room)?).canonicalize().map_err(|error| error.to_string())?;
    let mut roots = vec![root];
    if let Some(home) = std::env::home_dir().and_then(|path| path.canonicalize().ok()) {
        roots.push(home);
    }
    let mut seen = std::collections::HashSet::new();
    Ok(discover(&roots).into_iter().filter(|skill| seen.insert(skill.id.clone())).collect())
}

fn find(store: &super::Store, room: &str, id: &str) -> Result<Skill, String> {
    available(store, room)?.into_iter().find(|skill| skill.id == id).ok_or_else(|| "Skill unavailable.".into())
}

fn enabled(store: &super::Store, project: &str, id: &str) -> Result<bool, String> {
    use rusqlite::OptionalExtension;
    store.connect()?.query_row(
        "SELECT enabled FROM project_skill_pref WHERE project=?1 AND skill_id=?2",
        [project, id], |row| row.get(0),
    ).optional().map(|row| row.unwrap_or(true)).map_err(|error| error.to_string())
}

pub fn draft(name: &str, goal: &str, steps: &str) -> String {
    format!("---\nname: {name}\ndescription: Distilled from a completed workbench task.\n---\n\n# {name}\n\n## Goal\n{goal}\n\n## Steps\n{steps}\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TempDir;

    #[test]
    fn reads_quoted_and_missing_frontmatter() {
        let dir = TempDir::new().unwrap();
        let skill = dir.path().join(".agents").join("skills").join("review");
        std::fs::create_dir_all(&skill).unwrap();
        std::fs::write(skill.join("SKILL.md"), "---\nname: 'Review'\ndescription: Look carefully\n---\n").unwrap();
        let found = discover(&[dir.path().to_path_buf()]);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].name, "Review");
        assert_eq!(found[0].description, "Look carefully");
        assert!(draft("ship", "Fix the parser", "1. Add a test").contains("Fix the parser"));
    }
}
