use crate::agents::registry;
use crate::hooks_config_snippets::HOOK_SIGNATURE;
pub use crate::hooks_config_snippets::{build_snippet, merge_hook_json, remove_hook_json};
use crate::protocol::{AgentKind, HookConfigStatus};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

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
    if !supports_hook_install(agent) {
        return Err(format!("{} 当前通过本地日志/数据库监听，无需 Hook 安装", agent.label()));
    }
    let home = home_dir().ok_or_else(|| "无法解析 USERPROFILE 目录".to_string())?;
    install_hook_config_at(agent, &default_config_path(agent, &home), hook_exe_path)
}

pub fn uninstall_hook_config(agent: AgentKind, hook_exe_path: &str) -> Result<HookConfigStatus, String> {
    if !supports_hook_install(agent) {
        return Err(format!("{} 未启用 Hook 配置", agent.label()));
    }
    let home = home_dir().ok_or_else(|| "无法解析 USERPROFILE 目录".to_string())?;
    uninstall_hook_config_at(agent, &default_config_path(agent, &home), hook_exe_path)
}

pub fn supports_hook_install(agent: AgentKind) -> bool {
    supports_json_hook_install(agent) || agent == AgentKind::Kimi
}

pub fn supports_json_hook_install(agent: AgentKind) -> bool {
    matches!(
        agent,
        AgentKind::Antigravity | AgentKind::Codex | AgentKind::WorkBuddy | AgentKind::CodeBuddy
        | AgentKind::CodeBuddyCn | AgentKind::ClaudeCode | AgentKind::Cursor | AgentKind::GeminiCli
        | AgentKind::OpenCode | AgentKind::Copilot | AgentKind::Qoder | AgentKind::QoderCn
        | AgentKind::QoderWork | AgentKind::Trae | AgentKind::TraeCn | AgentKind::Qwen
        | AgentKind::ZCode | AgentKind::Devin | AgentKind::Droid | AgentKind::Goose
    )
}

pub fn install_hook_config_at(
    agent: AgentKind,
    path: &Path,
    hook_exe_path: &str,
) -> Result<HookConfigStatus, String> {
    if agent == AgentKind::Kimi {
        crate::hooks_config_toml::install_kimi_toml_at(path, hook_exe_path)?;
        return Ok(inspect_one(agent, path, hook_exe_path));
    }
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
    if agent == AgentKind::Kimi {
        crate::hooks_config_toml::uninstall_kimi_toml_at(path)?;
        return Ok(inspect_one(agent, path, hook_exe_path));
    }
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

    let preview_json = if agent == AgentKind::Kimi {
        crate::hooks_config_toml::kimi_preview_toml(hook_exe_path)
    } else {
        serde_json::to_string_pretty(&build_snippet(agent, hook_exe_path)).unwrap_or_default()
    };

    let note = match agent {
        AgentKind::Antigravity => Some("也可写入工作区 .agents/hooks.json；同时支持本地 RPC 与日志采集。".into()),
        AgentKind::Codex => Some("写入后首次触发按 Codex 提示确认 Hook 信任哈希；同时支持 Codex Desktop 管道审批。".into()),
        AgentKind::WorkBuddy | AgentKind::CodeBuddy | AgentKind::CodeBuddyCn => Some("支持权限与完成 Hook，未启用时自动通过本地会话日志与账号接口观测。".into()),
        AgentKind::ClaudeCode => Some("写入 ~/.claude/settings.json 的 hooks 字段，支持工具审批与用量同步。".into()),
        AgentKind::Cursor => Some("写入 ~/.cursor/hooks.json (version: 1)，拦截 Shell 执行与回合结束。".into()),
        AgentKind::GeminiCli => Some("写入 ~/.gemini/settings.json 的 BeforeTool / AfterTool / AfterAgent / SessionEnd 钩子。".into()),
        AgentKind::OpenCode => Some("同时被动读取 ~/.local/share/opencode 数据库与观测日志。".into()),
        AgentKind::Trae | AgentKind::TraeCn => Some("需在 TRAE 设置 -> Hooks 中开启全局 Hook 后生效。".into()),
        AgentKind::Kimi => Some("写入 ~/.kimi-code/config.toml 的 [[hooks]] 段，支持完成钩子收件与本地日志采集。".into()),
        AgentKind::Hermes => Some("Hermes 使用 YAML 配置 (config.yaml)，当前默认通过本地状态库采集。".into()),
        other if !supports_hook_install(other) => {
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
