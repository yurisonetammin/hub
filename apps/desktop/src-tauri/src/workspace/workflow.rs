//! Small DAG runner. Templates are rejected when they contain a cycle.
//! A human gate holds every downstream node until someone releases it.

use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Debug)]
struct Node {
    id: String,
    kind: String,
    needs: Vec<String>,
    role: String,
}

pub fn validate(spec: &Value) -> Result<(), String> {
    let nodes = nodes(spec)?;
    let mut indegree: HashMap<&str, usize> = nodes.iter().map(|node| (node.id.as_str(), node.needs.len())).collect();
    let mut ready: Vec<&str> = indegree.iter().filter(|(_, degree)| **degree == 0).map(|(id, _)| *id).collect();
    let mut seen = 0usize;
    while let Some(id) = ready.pop() {
        seen += 1;
        for node in &nodes {
            if node.needs.iter().any(|need| need == id) {
                let degree = indegree.get_mut(node.id.as_str()).ok_or("Missing workflow node.")?;
                *degree = degree.saturating_sub(1);
                if *degree == 0 {
                    ready.push(node.id.as_str());
                }
            }
        }
    }
    if seen != nodes.len() {
        return Err("The workflow contains a cycle.".into());
    }
    Ok(())
}

pub fn start(spec: &Value) -> Result<Value, String> {
    validate(spec)?;
    let mut state = json!({ "nodes": {}, "status": "running" });
    for node in nodes(spec)? {
        let status = if node.needs.is_empty() {
            if node.kind == "human_gate" { "waiting_gate" } else { "ready" }
        } else {
            "blocked"
        };
        state["nodes"][node.id] = json!({ "status": status, "kind": node.kind, "role": node.role, "summary": "" });
    }
    Ok(state)
}

pub fn release_gate(spec: &Value, state: &mut Value, gate: &str, summary: &str) -> Result<(), String> {
    let nodes = nodes(spec)?;
    if state["nodes"][gate]["kind"] != "human_gate" || state["nodes"][gate]["status"] != "waiting_gate" {
        return Err("That step is not waiting for a person.".into());
    }
    state["nodes"][gate]["status"] = json!("completed");
    state["nodes"][gate]["summary"] = json!(summary);
    let done: HashSet<String> = state["nodes"].as_object().into_iter().flatten()
        .filter(|(_, node)| node["status"] == "completed").map(|(id, _)| id.clone()).collect();
    for node in &nodes {
        if state["nodes"][&node.id]["status"] == "blocked" && node.needs.iter().all(|need| done.contains(need)) {
            let previous = node.needs.iter().filter_map(|need| state["nodes"][need]["summary"].as_str()).collect::<Vec<_>>().join("\n");
            let status = if node.kind == "human_gate" { "waiting_gate" } else { "ready" };
            state["nodes"][&node.id]["status"] = json!(status);
            state["nodes"][&node.id]["prompt"] = json!(format!("Previous step:\n{previous}"));
        }
    }
    if nodes.iter().all(|node| state["nodes"][&node.id]["status"] == "completed") {
        state["status"] = json!("completed");
    } else if nodes.iter().any(|node| state["nodes"][&node.id]["status"] == "waiting_gate") {
        state["status"] = json!("waiting_gate");
    }
    Ok(())
}

#[derive(serde::Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum Command {
    Validate { spec: Value },
    Start { spec: Value },
    Release { spec: Value, state: Value, gate: String, summary: String },
}

pub(crate) fn command(_store: &super::store::Store, action: Command) -> Result<Value, String> {
    match action {
        Command::Validate { spec } => { validate(&spec)?; Ok(json!(true)) }
        Command::Start { spec } => start(&spec),
        Command::Release { spec, mut state, gate, summary } => { release_gate(&spec, &mut state, &gate, &summary)?; Ok(state) }
    }
}

fn nodes(spec: &Value) -> Result<Vec<Node>, String> {
    let Some(rows) = spec["nodes"].as_array() else {
        return Err("A workflow needs a nodes array.".into());
    };
    rows.iter().map(|row| {
        let id = row["id"].as_str().ok_or("Each node needs an id.")?.to_owned();
        let kind = row["type"].as_str().unwrap_or("agent_task").to_owned();
        let needs = row["needs"].as_array().map(|items| items.iter().filter_map(|item| item.as_str().map(str::to_owned)).collect()).unwrap_or_default();
        let role = row["role"].as_str().unwrap_or("").to_owned();
        Ok(Node { id, kind, needs, role })
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(cycle: bool) -> Value {
        let needs = if cycle { json!(["code"]) } else { json!([]) };
        json!({ "nodes": [
            { "id": "plan", "type": "agent_task", "role": "Architect", "needs": needs },
            { "id": "gate", "type": "human_gate", "needs": ["plan"] },
            { "id": "code", "type": "agent_task", "role": "Coder", "needs": ["gate"] }
        ]})
    }

    #[test]
    fn cycles_are_rejected_and_a_gate_blocks_the_coder() {
        assert!(validate(&sample(true)).is_err());
        let spec = sample(false);
        let mut state = start(&spec).unwrap();
        assert_eq!(state["nodes"]["code"]["status"], "blocked");
        assert_eq!(state["nodes"]["gate"]["status"], "blocked");
        state["nodes"]["plan"]["status"] = json!("completed");
        state["nodes"]["plan"]["summary"] = json!("Use the parser.");
        state["nodes"]["gate"]["status"] = json!("waiting_gate");
        release_gate(&spec, &mut state, "gate", "Approved").unwrap();
        assert_eq!(state["nodes"]["code"]["status"], "ready");
        assert!(state["nodes"]["code"]["prompt"].as_str().unwrap().contains("Approved") || state["nodes"]["code"]["prompt"].as_str().unwrap().contains("parser"));
    }
}
