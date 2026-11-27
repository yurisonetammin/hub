use super::panel::{Node, Panel, Panels};
use serde::Deserialize;

const MAX_EDITS: usize = 32;

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Edit {
    Insert {
        panel: Panel,
        parent: String,
        index: Option<usize>,
        node: Node,
    },
    Move {
        panel: Panel,
        id: String,
        parent: String,
        index: Option<usize>,
    },
    Replace {
        panel: Panel,
        id: String,
        node: Node,
    },
    Remove {
        panel: Panel,
        id: String,
    },
    Reset {
        panel: Panel,
    },
}

pub(super) fn apply(mut panels: Panels, edits: Vec<Edit>) -> Result<Panels, String> {
    if !(1..=MAX_EDITS).contains(&edits.len()) {
        return Err(format!("Provide between 1 and {MAX_EDITS} edits."));
    }
    for (index, edit) in edits.into_iter().enumerate() {
        edit.apply(&mut panels)
            .map_err(|error| format!("Edit {}: {error}", index + 1))?;
        panels
            .validate()
            .map_err(|error| format!("Edit {}: {error}", index + 1))?;
    }
    Ok(panels)
}

impl Edit {
    fn apply(self, panels: &mut Panels) -> Result<(), String> {
        match self {
            Self::Insert {
                panel,
                parent,
                index,
                node,
            } => insert(panels.node_mut(panel), &parent, index, node),
            Self::Move {
                panel,
                id,
                parent,
                index,
            } => {
                let root = panels.node_mut(panel);
                let child = take(root, &id).ok_or_else(|| missing_child(&id))?;
                insert(root, &parent, index, child)
            }
            Self::Replace { panel, id, node } => {
                *find(panels.node_mut(panel), &id)
                    .ok_or_else(|| format!("Unknown node {id:?}."))? = node;
                Ok(())
            }
            Self::Remove { panel, id } => {
                take(panels.node_mut(panel), &id).ok_or_else(|| missing_child(&id))?;
                Ok(())
            }
            Self::Reset { panel } => {
                panels.reset(panel);
                Ok(())
            }
        }
    }
}

fn missing_child(id: &str) -> String {
    format!("Unknown removable node {id:?}.")
}

fn find<'a>(root: &'a mut Node, id: &str) -> Option<&'a mut Node> {
    if root.id == id {
        Some(root)
    } else {
        root.children.iter_mut().find_map(|child| find(child, id))
    }
}

fn take(root: &mut Node, id: &str) -> Option<Node> {
    if let Some(index) = root.children.iter().position(|child| child.id == id) {
        Some(root.children.remove(index))
    } else {
        root.children.iter_mut().find_map(|child| take(child, id))
    }
}

fn insert(root: &mut Node, parent: &str, index: Option<usize>, node: Node) -> Result<(), String> {
    let parent = find(root, parent).ok_or_else(|| format!("Unknown parent {parent:?}."))?;
    let index = index.unwrap_or(parent.children.len());
    if !parent.kind.is_container() || index > parent.children.len() {
        return Err(format!(
            "Node {:?} cannot accept a child at index {index}.",
            parent.id
        ));
    }
    parent.children.insert(index, node);
    Ok(())
}
