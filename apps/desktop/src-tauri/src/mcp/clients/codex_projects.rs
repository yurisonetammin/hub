use super::codex_rpc::Rpc;
use serde_json::{json, Value};
use std::{collections::HashSet, path::Path};

pub(super) fn for_folder(server: &mut Rpc, folder: &Path) -> Result<Option<String>, String> {
    let folder = folder.canonicalize()
        .map_err(|error| format!("Could not resolve the Codex project folder: {error}"))?;
    find_project(&folder, |cursor| {
        server.request("project/list", json!({"cursor": cursor, "limit": 100}))
            .map_err(|error| format!("Could not list Codex Desktop projects: {error}"))
    })
}

fn find_project(
    folder: &Path,
    mut read: impl FnMut(Option<&str>) -> Result<Value, String>,
) -> Result<Option<String>, String> {
    let mut cursor = None;
    let mut cursors = HashSet::new();
    let mut winning_depth = 0;
    let mut winners = HashSet::new();
    for _ in 0..5 {
        let page = read(cursor.as_deref())?;
        let projects = page["data"].as_array().ok_or("Codex returned an invalid project list.")?;
        for project in projects {
            let id = project["id"].as_str().filter(|id| !id.is_empty()).ok_or("Codex returned a project without an identity.")?;
            let roots = project["roots"].as_array().ok_or("Codex returned a project without roots.")?;
            for root in roots {
                let raw = root["path"].as_str().map(Path::new).filter(|path| path.is_absolute())
                    .ok_or("Codex returned a project root without an absolute path.")?;
                let Ok(root) = raw.canonicalize() else { continue; };
                if !folder.starts_with(&root) { continue; }
                let depth = root.components().count();
                if depth > winning_depth {
                    winning_depth = depth;
                    winners.clear();
                }
                if depth == winning_depth {
                    winners.insert(id.to_owned());
                }
            }
        }
        match &page["nextCursor"] {
            Value::Null => return match winners.len() {
                0 | 1 => Ok(winners.into_iter().next()),
                _ => Err("More than one Codex Desktop project covers this folder at the same depth. Choose another folder or remove the duplicate project.".into()),
            },
            Value::String(next) if !next.is_empty() && cursors.insert(next.clone()) => {
                cursor = Some(next.clone());
            }
            _ => return Err("Codex returned an invalid project list cursor.".into()),
        }
    }
    Err("Codex Desktop's project list exceeded the page limit. No session was created.".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TempDir;
    use std::fs;

    #[test]
    fn project_selection_checks_all_pages_and_uses_the_deepest_root() {
        let temp = TempDir::new().unwrap();
        let inner = temp.path().join("子 项目");
        fs::create_dir_all(&inner).unwrap();
        let selected = find_project(&inner.canonicalize().unwrap(), |cursor| {
            Ok(match cursor {
                None => json!({"data": [{"id": "outer", "roots": [{"path": temp.path()}]}], "nextCursor": "next"}),
                Some("next") => json!({"data": [{"id": "inner", "roots": [{"path": inner}]}]}),
                _ => panic!("unexpected cursor"),
            })
        }).unwrap();
        assert_eq!(selected.as_deref(), Some("inner"));
        assert_eq!(find_project(temp.path(), |_| Ok(json!({"data": []}))).unwrap(), None);
    }

    #[test]
    fn project_selection_refuses_ties_and_partial_catalogs() {
        let temp = TempDir::new().unwrap();
        let path = temp.path().canonicalize().unwrap();
        let tied = find_project(&path, |_| Ok(json!({"data": [
            {"id": "one", "roots": [{"path": path}]},
            {"id": "two", "roots": [{"path": path}]}
        ]})));
        assert!(tied.unwrap_err().contains("same depth"));
        let partial = find_project(&path, |cursor| {
            let cursor = cursor.and_then(|value| value.parse::<u8>().ok()).unwrap_or(0);
            Ok(json!({"data": [], "nextCursor": (cursor + 1).to_string()}))
        });
        assert!(partial.unwrap_err().contains("page limit"));
    }
}
