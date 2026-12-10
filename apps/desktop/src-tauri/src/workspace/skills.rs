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
    #[allow(dead_code)]
    pub path: PathBuf,
}

pub fn discover(roots: &[PathBuf]) -> Vec<Skill> {
    let mut found = Vec::new();
    for root in roots {
        for relative in [".agents/skills", ".claude/skills"] {
            walk(&root.join(relative), &mut found);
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
                if let Ok(text) = fs::read_to_string(&skill) {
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
    Distill { name: String, goal: String, steps: String },
}

pub(crate) fn command(store: &super::store::Store, action: Command) -> Result<serde_json::Value, String> {
    match action {
        Command::List { room } => {
            let root = std::path::PathBuf::from(store.root(&room)?);
            let skills = discover(&[root]);
            Ok(serde_json::json!(skills.iter().map(|skill| serde_json::json!({"id": skill.id, "name": skill.name, "description": skill.description})).collect::<Vec<_>>()))
        }
        Command::Distill { name, goal, steps } => Ok(serde_json::json!({ "markdown": draft(&name, &goal, &steps) })),
    }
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
