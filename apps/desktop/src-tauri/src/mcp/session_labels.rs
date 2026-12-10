//! Labels for the local recipient picker, independent of delivery routing.
use super::clients::codex;
use rusqlite::{Connection, OpenFlags, OptionalExtension};
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet},
    fs::File,
    io::{BufRead, BufReader, Read, Seek, SeekFrom},
    path::Path,
};
use uuid::Uuid;

#[derive(Debug, Default)]
struct Labels {
    title: Option<String>,
    cwd: Option<String>,
    project: Option<String>,
    projectless: bool,
}

pub(super) fn apply(listed: &mut Value, directory: &Path) {
    let Some(rows) = listed["sessions"].as_array_mut() else {
        return;
    };
    let wanted: HashSet<_> = rows.iter().filter_map(codex_id).collect();
    let mut names = HashMap::new();
    if !wanted.is_empty() {
        for home in codex::homes() {
            for (id, labels) in read_codex(&home, &wanted) {
                names.entry(id).or_insert(labels);
            }
        }
    }
    let isolated = directory.join("session-workspaces");
    for row in rows {
        let labels = codex_id(row).and_then(|id| names.get(&id));
        if let Some(title) = labels.and_then(|labels| labels.title.as_deref()) {
            row["title"] = title.into();
        }
        let cwd = labels
            .and_then(|labels| labels.cwd.as_deref())
            .or_else(|| row["cwd"].as_str());
        let project = labels.and_then(|labels| labels.project.as_deref());
        let isolated = cwd.is_some_and(|cwd| {
            isolated
                .to_str()
                .is_some_and(|root| path_matches(cwd, root))
        });
        let projectless = isolated || labels.is_some_and(|labels| labels.projectless);
        row["projectName"] = project
            .or_else(|| cwd.filter(|_| !projectless).and_then(folder_name))
            .into();
        row["projectless"] = (project.is_none() && projectless).into();
    }
}

fn codex_id(row: &Value) -> Option<Uuid> {
    if row["client"].as_str() != Some("codex") {
        return None;
    }
    let id = row["id"].as_str()?;
    Uuid::parse_str(id.strip_prefix("codex:").unwrap_or(id)).ok()
}

struct DesktopProjects(Value);

impl DesktopProjects {
    fn from_home(home: &Path) -> Self {
        let state = File::open(home.join(".codex-global-state.json"))
            .ok()
            .and_then(|file| {
                serde_json::from_reader(BufReader::new(file.take(16 * 1024 * 1024))).ok()
            })
            .unwrap_or(Value::Null);
        Self(state)
    }

    fn project(&self, id: &str) -> Option<String> {
        let assignment = &self.0["thread-project-assignments"][id];
        let project = assignment["projectId"].as_str()?;
        (assignment["projectKind"].as_str() == Some("local"))
            .then(|| nonempty(self.0["local-projects"][project]["name"].as_str()))
            .flatten()
    }

    fn projectless(&self, id: &str) -> bool {
        self.0["projectless-thread-ids"]
            .as_array()
            .is_some_and(|ids| ids.iter().any(|item| item.as_str() == Some(id)))
    }

    fn roots(&self) -> impl Iterator<Item = (&str, &str)> {
        self.0["local-projects"]
            .as_object()
            .into_iter()
            .flat_map(|projects| projects.values())
            .filter_map(|project| {
                Some((project["name"].as_str()?, project["rootPaths"].as_array()?))
            })
            .flat_map(|(name, roots)| {
                roots
                    .iter()
                    .filter_map(move |root| Some((name, root.as_str()?)))
            })
    }
}

fn read_codex(home: &Path, wanted: &HashSet<Uuid>) -> HashMap<Uuid, Labels> {
    let db = Connection::open_with_flags(
        home.join("state_5.sqlite"),
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .ok();
    if let Some(db) = &db {
        let _ = db.busy_timeout(std::time::Duration::from_millis(20));
    }
    let mut threads = db
        .as_ref()
        .and_then(|db| db.prepare("SELECT * FROM threads WHERE id = ?1").ok());
    let projects = DesktopProjects::from_home(home);
    let roots = db.as_ref().map(sqlite_roots).unwrap_or_default();
    let mut index = read_index(home, wanted);
    wanted
        .iter()
        .filter_map(|id| {
            let key = id.to_string();
            let indexed = index.remove(id);
            let saved = threads.as_mut().and_then(|stmt| {
                stmt.query_row([&key], |row| {
                    let get = |field| row.get::<_, Option<String>>(field).ok().flatten();
                    Ok((get("name"), get("title"), get("cwd"), get("project_id")))
                })
                .optional()
                .ok()
                .flatten()
            });
            let found = saved.is_some();
            let (name, title, cwd, project_id) = saved.unwrap_or_default();
            let title = nonempty(name.as_deref()).or(indexed).or_else(|| {
                title
                    .as_deref()
                    .and_then(|title| hud_core::agents::title_clean::sanitize_title(title, 80))
            });
            let explicit = projects.project(&key);
            let projectless =
                projects.projectless(&key) && explicit.is_none() && project_id.is_none();
            let project = project_id
                .as_deref()
                .and_then(|id| db.as_ref().and_then(|db| sqlite_project(db, id)))
                .or(explicit)
                .or_else(|| {
                    let cwd = cwd.as_deref().filter(|_| !projectless)?;
                    best_project(
                        cwd,
                        roots
                            .iter()
                            .map(|(name, root)| (name.as_str(), root.as_str()))
                            .chain(projects.roots()),
                    )
                });
            if !found && title.is_none() && project.is_none() && !projectless {
                return None;
            }
            Some((
                *id,
                Labels {
                    title,
                    cwd: nonempty(cwd.as_deref()),
                    project,
                    projectless,
                },
            ))
        })
        .collect()
}

fn sqlite_project(db: &Connection, id: &str) -> Option<String> {
    let name: Option<String> = db
        .query_row("SELECT name FROM projects WHERE id = ?1", [id], |row| {
            row.get(0)
        })
        .ok()
        .flatten();
    nonempty(name.as_deref())
}

fn sqlite_roots(db: &Connection) -> Vec<(String, String)> {
    let Ok(mut query) = db.prepare("SELECT projects.name, project_roots.path FROM project_roots JOIN projects ON projects.id = project_roots.project_id WHERE projects.name IS NOT NULL") else { return Vec::new() };
    let Ok(rows) = query.query_map([], |row| Ok((row.get(0)?, row.get(1)?))) else {
        return Vec::new();
    };
    rows.filter_map(Result::ok).collect()
}

fn read_index(home: &Path, wanted: &HashSet<Uuid>) -> HashMap<Uuid, String> {
    // The append-only index can outlive the app's current state database.
    const MAX_BYTES: u64 = 8 * 1024 * 1024;
    let Ok(mut file) = File::open(home.join("session_index.jsonl")) else {
        return HashMap::new();
    };
    let Ok(meta) = file.metadata() else {
        return HashMap::new();
    };
    let start = meta.len().saturating_sub(MAX_BYTES);
    if file.seek(SeekFrom::Start(start)).is_err() {
        return HashMap::new();
    }
    BufReader::new(file.take(MAX_BYTES))
        .lines()
        .skip(usize::from(start != 0))
        .filter_map(|line| {
            let line = line.ok()?;
            let row: Value = serde_json::from_str(line.trim_start_matches('\u{feff}')).ok()?;
            let id = Uuid::parse_str(row["id"].as_str()?).ok()?;
            if !wanted.contains(&id) {
                return None;
            }
            Some((id, nonempty(row["thread_name"].as_str())?))
        })
        .collect()
}

fn nonempty(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
}

fn folder_name(path: &str) -> Option<&str> {
    path.trim()
        .trim_end_matches(['/', '\\'])
        .rsplit(['/', '\\'])
        .next()
        .filter(|name| !name.is_empty() && !name.ends_with(':'))
}

fn normalized_path(path: &str) -> String {
    let path = path.trim().replace('\\', "/");
    let normalized = if let Some(unc) = path.strip_prefix("//?/UNC/") {
        format!("//{unc}")
    } else {
        path.strip_prefix("//?/").unwrap_or(&path).to_owned()
    };
    let normalized = normalized.trim_end_matches('/');
    if normalized.as_bytes().get(1) == Some(&b':') || normalized.starts_with("//") {
        normalized.to_lowercase()
    } else {
        normalized.to_owned()
    }
}

fn path_matches(cwd: &str, root: &str) -> bool {
    let root = normalized_path(root);
    let cwd = normalized_path(cwd);
    !root.is_empty()
        && (cwd == root
            || cwd
                .strip_prefix(&root)
                .is_some_and(|tail| tail.starts_with('/')))
}

fn best_project<'a>(cwd: &str, roots: impl Iterator<Item = (&'a str, &'a str)>) -> Option<String> {
    let mut best = (0, None);
    for (name, root) in
        roots.filter(|(name, root)| !name.trim().is_empty() && path_matches(cwd, root))
    {
        let depth = normalized_path(root).len();
        if depth > best.0 {
            best = (depth, Some(name));
        } else if depth == best.0 && best.1 != Some(name) {
            best.1 = None;
        }
    }
    nonempty(best.1)
}

#[cfg(test)]
mod tests;
