use serde_json::Value;
use std::collections::HashSet;

pub(super) struct ThreadState {
    revision: Option<i64>,
    pub value: Value,
}

impl ThreadState {
    pub fn update(current: Option<Self>, change: &Value) -> Option<Self> {
        let revision = change["revision"].as_i64();
        match change["type"].as_str()? {
            "snapshot" if change["conversationState"].is_object() => Some(Self {
                revision,
                value: change["conversationState"].clone(),
            }),
            "patches" => {
                let mut state = current?;
                let base = change["baseRevision"].as_i64()?;
                if state.revision != Some(base) || revision? <= base {
                    return None;
                }
                apply_patches(&mut state.value, change["patches"].as_array()?)?;
                state.value.as_object()?;
                state.revision = revision;
                Some(state)
            }
            _ => None,
        }
    }
}

pub(super) fn turns(state: &Value) -> Option<Vec<&Value>> {
    let overlay = match state.get("turns") {
        Some(value) => value.as_array()?.as_slice(),
        None => &[],
    };
    if overlay.iter().any(|turn| !turn.is_object()) {
        return None;
    }
    let history = &state["turnHistory"];
    if history["kind"] != "canonical" {
        return Some(overlay.iter().collect());
    }
    let islands = history["history"]["islands"].as_array()?;
    let entities = history["history"]["entitiesByKey"].as_object()?;
    let mut turns = Vec::new();
    for island in islands {
        for entry in island["entries"].as_array()? {
            let turn = entities.get(entry["value"].as_str()?)?;
            turn.as_object()?;
            turns.push(turn);
        }
    }
    let ids = turns
        .iter()
        .filter_map(|turn| turn["turnId"].as_str())
        .collect::<HashSet<_>>();
    if overlay
        .iter()
        .any(|turn| turn["turnId"].as_str().is_some_and(|id| ids.contains(id)))
    {
        return None;
    }
    turns.extend(overlay);
    Some(turns)
}

pub(super) fn completed_reply(state: &Value, observed_turn: &mut Option<String>) -> Option<String> {
    let turns = turns(state)?;
    let turn = turns.last()?;
    let id = turn["turnId"].as_str().filter(|id| !id.is_empty())?;
    if turn["status"] == "inProgress" {
        *observed_turn = Some(id.to_owned());
        return None;
    }
    if observed_turn.as_deref() != Some(id) || turn["status"] != "completed" {
        return None;
    }
    let text = turn["items"]
        .as_array()?
        .iter()
        .rev()
        .filter(|item| {
            item["type"] == "agentMessage"
                && item["phase"] != "commentary"
                && item["questions"].as_array().is_none_or(Vec::is_empty)
        })
        .filter_map(|item| item["text"].as_str())
        .map(str::trim)
        .find(|text| !text.is_empty())?;
    observed_turn.take();
    Some(text.chars().take(2_000).collect())
}

fn apply_patches(state: &mut Value, patches: &[Value]) -> Option<()> {
    for patch in patches {
        let path = patch["path"].as_array()?;
        if path.len() > 128 {
            return None;
        }
        let op = patch["op"].as_str()?;
        let value = &patch["value"];
        if path.is_empty() && op == "replace" {
            *state = value.clone();
            continue;
        }
        apply_at(state, path, op, value)?;
    }
    Some(())
}

fn index(value: &Value) -> Option<usize> {
    value
        .as_u64()
        .and_then(|number| number.try_into().ok())
        .or_else(|| value.as_str()?.parse().ok())
}

fn apply_at(state: &mut Value, path: &[Value], op: &str, value: &Value) -> Option<()> {
    let (key, rest) = path.split_first()?;
    match state {
        Value::Object(fields) => {
            let key = key
                .as_str()
                .map(str::to_owned)
                .or_else(|| index(key).map(|idx| idx.to_string()))?;
            if !rest.is_empty() {
                return apply_at(fields.get_mut(&key)?, rest, op, value);
            }
            match op {
                "add" | "replace" => {
                    fields.insert(key, value.clone());
                }
                "remove" => {
                    fields.remove(&key);
                }
                _ => return None,
            }
        }
        Value::Array(items) => {
            let idx = index(key);
            if !rest.is_empty() {
                return apply_at(items.get_mut(idx?)?, rest, op, value);
            }
            match (op, idx, key.as_str()) {
                ("add", Some(idx), _) if idx <= items.len() => items.insert(idx, value.clone()),
                ("add", None, Some("-")) => items.push(value.clone()),
                ("replace", Some(idx), _) if idx < items.len() => items[idx] = value.clone(),
                ("replace", Some(idx), _) if idx == items.len() => items.push(value.clone()),
                ("replace", None, Some("length")) if index(value)? <= items.len() => {
                    items.truncate(index(value)?)
                }
                ("remove", Some(idx), _) if idx < items.len() => {
                    items.remove(idx);
                }
                _ => return None,
            }
        }
        _ => return None,
    }
    Some(())
}
