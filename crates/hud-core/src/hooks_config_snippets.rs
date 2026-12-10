use crate::protocol::AgentKind;
use serde_json::{json, Map, Value};

pub(crate) const HOOK_SIGNATURE: &str = "agent-hud-hook";

fn quote_exe_cmd(hook_exe_path: &str, args: &str) -> String {
    format!("\"{hook_exe_path}\" {args}")
}

fn standard_group_hooks(cli: &str, exe: &str, with_permission: bool, timeout_unit_ms: bool) -> Value {
    let short_t = if timeout_unit_ms { 5000 } else { 5 };
    let approve_t = if timeout_unit_ms { 65000 } else { 65 };
    let mut map = Map::new();
    let events = ["SessionStart", "PreToolUse", "PostToolUse", "Stop"];
    let kickoff = ["claude_code", "codex"].contains(&cli).then_some("UserPromptSubmit");
    for ev in events.into_iter().chain(kickoff) {
        map.insert(
            ev.to_string(),
            json!([{ "matcher": "*", "hooks": [{ "type": "command", "command": quote_exe_cmd(exe, &format!("--agent {cli} --event {ev}")), "timeout": short_t }] }]),
        );
    }
    if with_permission {
        map.insert(
            "PermissionRequest".to_string(),
            json!([{ "matcher": "*", "hooks": [{ "type": "command", "command": quote_exe_cmd(exe, &format!("--agent {cli} --event PermissionRequest --mode approve")), "timeout": approve_t }] }]),
        );
    }
    json!({ "hooks": Value::Object(map) })
}

pub fn build_snippet(agent: AgentKind, hook_exe_path: &str) -> Value {
    let cli = agent.cli_arg();
    match agent {
        AgentKind::Antigravity => json!({
            "agent-hud": {
                "enabled": true,
                "SessionStart": [{ "type": "command", "command": quote_exe_cmd(hook_exe_path, "--agent antigravity --event SessionStart"), "timeout": 5 }],
                "PreInvocation": [{ "type": "command", "command": quote_exe_cmd(hook_exe_path, "--agent antigravity --event PreInvocation"), "timeout": 5 }],
                "PreToolUse": [{ "matcher": "*", "hooks": [{ "type": "command", "command": quote_exe_cmd(hook_exe_path, "--agent antigravity --event PreToolUse --mode approve"), "timeout": 65 }] }],
                "PostToolUse": [{ "matcher": "*", "hooks": [{ "type": "command", "command": quote_exe_cmd(hook_exe_path, "--agent antigravity --event PostToolUse"), "timeout": 5 }] }],
                "PostInvocation": [{ "type": "command", "command": quote_exe_cmd(hook_exe_path, "--agent antigravity --event PostInvocation"), "timeout": 5 }],
                "Stop": [{ "type": "command", "command": quote_exe_cmd(hook_exe_path, "--agent antigravity --event Stop"), "timeout": 5 }]
            }
        }),
        AgentKind::Cursor => json!({
            "version": 1,
            "hooks": {
                "beforeShellExecution": [{ "command": quote_exe_cmd(hook_exe_path, "--agent cursor --event PreToolUse --mode approve") }],
                "afterShellExecution": [{ "command": quote_exe_cmd(hook_exe_path, "--agent cursor --event PostToolUse") }],
                "stop": [{ "command": quote_exe_cmd(hook_exe_path, "--agent cursor --event Stop") }]
            }
        }),
        AgentKind::GeminiCli => json!({
            "hooks": {
                "SessionStart": [{ "matcher": "*", "hooks": [{ "type": "command", "command": quote_exe_cmd(hook_exe_path, "--agent gemini_cli --event SessionStart"), "timeout": 5000 }] }],
                "BeforeTool": [{ "matcher": "*", "hooks": [{ "type": "command", "command": quote_exe_cmd(hook_exe_path, "--agent gemini_cli --event PreToolUse --mode approve"), "timeout": 65000 }] }],
                "AfterTool": [{ "matcher": "*", "hooks": [{ "type": "command", "command": quote_exe_cmd(hook_exe_path, "--agent gemini_cli --event PostToolUse"), "timeout": 5000 }] }],
                "AfterAgent": [{ "matcher": "*", "hooks": [{ "type": "command", "command": quote_exe_cmd(hook_exe_path, "--agent gemini_cli --event Stop"), "timeout": 5000 }] }],
                "SessionEnd": [{ "matcher": "*", "hooks": [{ "type": "command", "command": quote_exe_cmd(hook_exe_path, "--agent gemini_cli --event SessionEnd"), "timeout": 5000 }] }]
            }
        }),
        AgentKind::Copilot => json!({
            "version": 1,
            "hooks": {
                "permissionRequest": [{ "type": "command", "command": quote_exe_cmd(hook_exe_path, "--agent copilot --event PermissionRequest --mode approve"), "bash": quote_exe_cmd(hook_exe_path, "--agent copilot --event PermissionRequest --mode approve"), "powershell": quote_exe_cmd(hook_exe_path, "--agent copilot --event PermissionRequest --mode approve"), "timeoutSec": 65 }],
                "agentStop": [{ "type": "command", "command": quote_exe_cmd(hook_exe_path, "--agent copilot --event Stop"), "bash": quote_exe_cmd(hook_exe_path, "--agent copilot --event Stop"), "powershell": quote_exe_cmd(hook_exe_path, "--agent copilot --event Stop"), "timeoutSec": 5 }]
            }
        }),
        AgentKind::Droid => json!({
            "PreToolUse": [{ "matcher": "Create|Edit|ApplyPatch|Execute|WebSearch|FetchUrl", "hooks": [{ "type": "command", "command": quote_exe_cmd(hook_exe_path, "--agent droid --event PreToolUse --mode approve"), "timeout": 65 }] }],
            "PostToolUse": [{ "matcher": "*", "hooks": [{ "type": "command", "command": quote_exe_cmd(hook_exe_path, "--agent droid --event PostToolUse"), "timeout": 5 }] }],
            "Stop": [{ "matcher": "*", "hooks": [{ "type": "command", "command": quote_exe_cmd(hook_exe_path, "--agent droid --event Stop"), "timeout": 5 }] }]
        }),
        AgentKind::Qwen => standard_group_hooks(cli, hook_exe_path, true, true),
        AgentKind::Trae | AgentKind::TraeCn | AgentKind::Goose => {
            standard_group_hooks(cli, hook_exe_path, false, false)
        }
        other if crate::hooks_config::supports_json_hook_install(other) => {
            standard_group_hooks(cli, hook_exe_path, true, false)
        }
        _ => json!({}),
    }
}

pub fn merge_hook_json(agent: AgentKind, mut existing: Value, hook_exe_path: &str) -> Value {
    let snippet = build_snippet(agent, hook_exe_path);
    let Some(root_obj) = existing.as_object_mut() else {
        return snippet;
    };
    match agent {
        AgentKind::Antigravity => {
            if let Some(hud_val) = snippet.get("agent-hud") {
                root_obj.insert("agent-hud".to_string(), hud_val.clone());
            }
        }
        AgentKind::Droid => {
            if let Some(snip_obj) = snippet.as_object() {
                merge_event_map(root_obj, snip_obj);
            }
        }
        other if crate::hooks_config::supports_json_hook_install(other) => {
            if matches!(other, AgentKind::Cursor | AgentKind::Copilot)
                && !root_obj.contains_key("version")
            {
                root_obj.insert("version".to_string(), json!(1));
            }
            let hooks_entry = root_obj
                .entry("hooks".to_string())
                .or_insert_with(|| Value::Object(Map::new()));
            if !hooks_entry.is_object() {
                *hooks_entry = Value::Object(Map::new());
            }
            if let (Some(hooks_obj), Some(snippet_hooks)) = (
                hooks_entry.as_object_mut(),
                snippet.get("hooks").and_then(|v| v.as_object()),
            ) {
                merge_event_map(hooks_obj, snippet_hooks);
            }
        }
        _ => {}
    }
    existing
}

fn merge_event_map(target: &mut Map<String, Value>, snippet_events: &Map<String, Value>) {
    for (event_name, new_groups_val) in snippet_events {
        let event_arr = target
            .entry(event_name.clone())
            .or_insert_with(|| Value::Array(Vec::new()));
        if !event_arr.is_array() {
            *event_arr = Value::Array(Vec::new());
        }
        let arr = event_arr.as_array_mut().expect("must be array");
        arr.retain(|item| !item.to_string().contains(HOOK_SIGNATURE));
        if let Some(new_groups) = new_groups_val.as_array() {
            arr.extend(new_groups.iter().cloned());
        }
    }
}

pub fn remove_hook_json(agent: AgentKind, mut existing: Value) -> Value {
    let Some(root_obj) = existing.as_object_mut() else {
        return existing;
    };
    match agent {
        AgentKind::Antigravity => {
            root_obj.remove("agent-hud");
        }
        AgentKind::Droid => clean_event_map(root_obj),
        other if crate::hooks_config::supports_json_hook_install(other) => {
            if let Some(hooks_obj) = root_obj.get_mut("hooks").and_then(|v| v.as_object_mut()) {
                clean_event_map(hooks_obj);
            }
        }
        _ => {}
    }
    existing
}

fn clean_event_map(events: &mut Map<String, Value>) {
    let mut empty_keys = Vec::new();
    for (event_name, event_val) in events.iter_mut() {
        if let Some(arr) = event_val.as_array_mut() {
            arr.retain(|item| !item.to_string().contains(HOOK_SIGNATURE));
            if arr.is_empty() {
                empty_keys.push(event_name.clone());
            }
        }
    }
    for key in empty_keys {
        events.remove(&key);
    }
}
