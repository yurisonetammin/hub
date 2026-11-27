use crate::agents::registry;
use crate::protocol::{AgentKind, HookConfigStatus};
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};

const HOOK_SIGNATURE: &str = "agent-hud-hook";

pub fn default_config_path(agent: AgentKind, home: &Path) -> PathBuf {
    match agent {
        AgentKind::Antigravity => home.join(".gemini/config/hooks.json"),
        AgentKind::Codex => env_or_home("CODEX_HOME", home, ".codex").join("hooks.json"),
        AgentKind::WorkBuddy => home.join(".workbuddy/settings.json"),
        AgentKind::CodeBuddy => env_or_home("CODEBUDDY_CONFIG_DIR", home, ".codebuddy").join("settings.json"),
        AgentKind::CodeBuddyCn => home.join(".codebuddy-cn/settings.json"),
        AgentKind::ClaudeCode => env_or_home("CLAUDE_CONFIG_DIR", home, ".claude").join("settings.json"),
        AgentKind::Cursor => home.join(".cursor/hooks.json"),
        AgentKind::GeminiCli => home.join(".gemini/settings.json"),
        AgentKind::OpenCode => home.join(".config/opencode/agent-hud-hooks.json"),
        AgentKind::Copilot => env_or_home("COPILOT_HOME", home, ".copilot").join("hooks/agent-hud.json"),
        AgentKind::Qoder => env_or_home("QODER_CONFIG_DIR", home, ".qoder").join("settings.json"),
        AgentKind::QoderCn => env_or_home("QODERCN_CONFIG_DIR", home, ".qoder-cn").join("settings.json"),
        AgentKind::QoderWork => home.join(".qoderwork/settings.json"),
        AgentKind::Trae => home.join(".trae/hooks.json"),
        AgentKind::TraeCn => home.join(".trae-cn/hooks.json"),
        AgentKind::Qwen => env_or_home("QWEN_HOME", home, ".qwen").join("settings.json"),
        AgentKind::ZCode => home.join(".zcode/cli/config.json"),
        AgentKind::Devin => home.join(".config/devin/config.json"),
        AgentKind::Droid => home.join(".factory/hooks.json"),
        AgentKind::Kimi => env_or_home("KIMI_CODE_HOME", home, ".kimi-code").join("config.toml"),
        AgentKind::Hermes => env_or_home("HERMES_HOME", home, ".hermes").join("config.yaml"),
        AgentKind::Goose => home.join(".agents/plugins/agent-hud/hooks/hooks.json"),
        other => home.join(registry::descriptor(other).data_dirs.first().copied().unwrap_or(".agent-hud")).join("hooks.json"),
    }
}

fn env_or_home(env_key: &str, home: &Path, fallback_rel: &str) -> PathBuf {
    std::env::var_os(env_key)
        .map(PathBuf::from)
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| home.join(fallback_rel))
}

pub fn inspect_hook_configs(hook_exe_path: &str) -> Vec<HookConfigStatus> {
    let home = home_dir().unwrap_or_else(|| PathBuf::from("."));
    AgentKind::all().iter().copied().map(|a| inspect_one(a, &default_config_path(a, &home), hook_exe_path)).collect()
}

pub fn install_hook_config(agent: AgentKind, hook_exe_path: &str) -> Result<HookConfigStatus, String> {
    if !supports_json_hook_install(agent) {
        return Err(format!("{} 当前通过本地日志/数据库监听，无需 JSON Hook 安装", agent.label()));
    }
    let home = home_dir().ok_or_else(|| "无法解析 USERPROFILE 目录".to_string())?;
    install_hook_config_at(agent, &default_config_path(agent, &home), hook_exe_path)
}

pub fn uninstall_hook_config(agent: AgentKind, hook_exe_path: &str) -> Result<HookConfigStatus, String> {
    if !supports_json_hook_install(agent) {
        return Err(format!("{} 未启用 JSON Hook 配置", agent.label()));
    }
    let home = home_dir().ok_or_else(|| "无法解析 USERPROFILE 目录".to_string())?;
    uninstall_hook_config_at(agent, &default_config_path(agent, &home), hook_exe_path)
}

pub fn supports_json_hook_install(agent: AgentKind) -> bool {
    matches!(
        agent,
        AgentKind::Antigravity | AgentKind::Codex | AgentKind::WorkBuddy | AgentKind::CodeBuddy
        | AgentKind::ClaudeCode | AgentKind::Cursor | AgentKind::GeminiCli | AgentKind::OpenCode
        | AgentKind::Copilot | AgentKind::Qoder | AgentKind::QoderCn | AgentKind::QoderWork
        | AgentKind::Trae | AgentKind::TraeCn | AgentKind::Qwen | AgentKind::ZCode
        | AgentKind::Devin | AgentKind::Droid | AgentKind::Goose
    )
}

pub fn install_hook_config_at(
    agent: AgentKind,
    path: &Path,
    hook_exe_path: &str,
) -> Result<HookConfigStatus, String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("创建目录失败: {e}"))?;
    }
    let existing: Value = if path.exists() {
        let raw = std::fs::read_to_string(path).map_err(|e| format!("读取原配置失败: {e}"))?;
        let backup_path = PathBuf::from(format!("{}.bak", path.display()));
        std::fs::write(&backup_path, &raw).map_err(|e| format!("写入备份失败: {e}"))?;
        if raw.trim().is_empty() {
            json!({})
        } else {
            serde_json::from_str(&raw).map_err(|e| format!("原 JSON 解析失败: {e}"))?
        }
    } else {
        json!({})
    };

    let merged = merge_hook_json(agent, existing, hook_exe_path);
    let formatted =
        serde_json::to_string_pretty(&merged).map_err(|e| format!("序列化失败: {e}"))?;
    std::fs::write(path, formatted).map_err(|e| format!("写入配置失败: {e}"))?;
    Ok(inspect_one(agent, path, hook_exe_path))
}

pub fn uninstall_hook_config_at(
    agent: AgentKind,
    path: &Path,
    hook_exe_path: &str,
) -> Result<HookConfigStatus, String> {
    if !path.exists() {
        return Ok(inspect_one(agent, path, hook_exe_path));
    }
    let raw = std::fs::read_to_string(path).map_err(|e| format!("读取原配置失败: {e}"))?;
    let backup_path = PathBuf::from(format!("{}.bak", path.display()));
    std::fs::write(&backup_path, &raw).map_err(|e| format!("写入备份失败: {e}"))?;
    if raw.trim().is_empty() {
        return Ok(inspect_one(agent, path, hook_exe_path));
    }
    let existing: Value =
        serde_json::from_str(&raw).map_err(|e| format!("原 JSON 解析失败: {e}"))?;
    let cleaned = remove_hook_json(agent, existing);
    let formatted =
        serde_json::to_string_pretty(&cleaned).map_err(|e| format!("序列化失败: {e}"))?;
    std::fs::write(path, formatted).map_err(|e| format!("写入配置失败: {e}"))?;
    Ok(inspect_one(agent, path, hook_exe_path))
}

fn inspect_one(agent: AgentKind, path: &Path, hook_exe_path: &str) -> HookConfigStatus {
    let file_exists = path.exists();
    let content = if file_exists { std::fs::read_to_string(path).ok() } else { None };
    let installed = content.as_deref().is_some_and(|s| s.contains(HOOK_SIGNATURE));
    let escaped_exe = hook_exe_path.replace('\\', "\\\\");
    let stale_path = installed
        && !content
            .as_deref()
            .is_some_and(|s| s.contains(hook_exe_path) || s.contains(&escaped_exe));

    let preview_json =
        serde_json::to_string_pretty(&build_snippet(agent, hook_exe_path)).unwrap_or_default();

    let note = match agent {
        AgentKind::Antigravity => Some("也可写入工作区 .agents/hooks.json；同时支持本地 RPC 与日志采集。".into()),
        AgentKind::Codex => Some("写入后首次触发按 Codex 提示确认 Hook 信任哈希；同时支持 Codex Desktop 管道审批。".into()),
        AgentKind::WorkBuddy | AgentKind::CodeBuddy => Some("支持权限与完成 Hook，未启用时自动通过本地会话日志与账号接口观测。".into()),
        AgentKind::ClaudeCode => Some("写入 ~/.claude/settings.json 的 hooks 字段，支持工具审批与用量同步。".into()),
        AgentKind::Cursor => Some("写入 ~/.cursor/hooks.json (version: 1)，拦截 Shell 执行与回合结束。".into()),
        AgentKind::GeminiCli => Some("写入 ~/.gemini/settings.json 的 BeforeTool / AfterTool / SessionEnd 钩子。".into()),
        AgentKind::OpenCode => Some("同时被动读取 ~/.local/share/opencode 数据库与观测日志。".into()),
        AgentKind::Trae | AgentKind::TraeCn => Some("需在 TRAE 设置 -> Hooks 中开启全局 Hook 后生效。".into()),
        AgentKind::Kimi => Some("Kimi Code 使用 TOML 配置 (config.toml)，当前默认通过本地日志采集。".into()),
        AgentKind::Hermes => Some("Hermes 使用 YAML 配置 (config.yaml)，当前默认通过本地状态库采集。".into()),
        other if !supports_json_hook_install(other) => {
            Some("该客户端无需安装 Hook，Agent HUD 自动读取本地会话与账号数据。".into())
        }
        _ => Some("支持标准生命周期与权限 Hook，同时配合本地日志监听。".into()),
    };

    HookConfigStatus {
        agent,
        config_path: path.to_string_lossy().to_string(),
        installed,
        file_exists,
        stale_path,
        preview_json,
        note,
    }
}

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
                "SessionEnd": [{ "matcher": "*", "hooks": [{ "type": "command", "command": quote_exe_cmd(hook_exe_path, "--agent gemini_cli --event Stop"), "timeout": 5000 }] }]
            }
        }),
        AgentKind::Copilot => json!({
            "version": 1,
            "hooks": {
                "permissionRequest": [{ "type": "command", "bash": quote_exe_cmd(hook_exe_path, "--agent copilot --event PermissionRequest --mode approve"), "timeoutSec": 65 }],
                "agentStop": [{ "type": "command", "bash": quote_exe_cmd(hook_exe_path, "--agent copilot --event Stop"), "timeoutSec": 5 }]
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
        other if supports_json_hook_install(other) => {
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
        other if supports_json_hook_install(other) => {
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
        other if supports_json_hook_install(other) => {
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

fn home_dir() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn antigravity_merge_and_uninstall_preserves_other_hooks() {
        let existing = json!({
            "user-linter": {
                "PostToolUse": [{"matcher": "run_command", "hooks": [{"type": "command", "command": "echo lint"}]}]
            }
        });
        let merged = merge_hook_json(AgentKind::Antigravity, existing, r"C:\bin\agent-hud-hook.exe");
        assert!(merged.get("user-linter").is_some());
        assert!(merged.get("agent-hud").is_some());
        assert_eq!(
            merged,
            merge_hook_json(AgentKind::Antigravity, merged.clone(), r"C:\bin\agent-hud-hook.exe")
        );
        let cleaned = remove_hook_json(AgentKind::Antigravity, merged);
        assert!(cleaned.get("user-linter").is_some());
        assert!(cleaned.get("agent-hud").is_none());
    }

    #[test]
    fn all_json_hook_agents_merge_idempotently_and_uninstall_cleanly() {
        let dir = TempDir::new().unwrap();
        for &agent in AgentKind::all() {
            if !supports_json_hook_install(agent) || agent == AgentKind::Antigravity {
                continue;
            }
            let file = dir.path().join(format!("{}.json", agent.cli_arg()));
            let custom_event = match agent {
                AgentKind::Cursor => "beforeShellExecution",
                AgentKind::GeminiCli => "BeforeTool",
                AgentKind::Copilot => "permissionRequest",
                _ => "PreToolUse",
            };
            let initial = if agent == AgentKind::Droid {
                format!(r#"{{"{custom_event}":[{{"matcher":"Custom","hooks":[{{"type":"command","command":"echo custom"}}]}}]}}"#)
            } else {
                format!(r#"{{"hooks":{{"{custom_event}":[{{"matcher":"Custom","hooks":[{{"type":"command","command":"echo custom"}}]}}]}}}}"#)
            };
            std::fs::write(&file, initial).unwrap();

            let status =
                install_hook_config_at(agent, &file, r"C:\bin\agent-hud-hook.exe").unwrap();
            assert!(status.installed, "{agent}");
            assert!(!status.stale_path, "{agent}");

            let _ = install_hook_config_at(agent, &file, r"C:\bin\agent-hud-hook.exe").unwrap();
            let after =
                uninstall_hook_config_at(agent, &file, r"C:\bin\agent-hud-hook.exe").unwrap();
            assert!(!after.installed, "{agent}");
        }
    }
}
