use std::path::Path;
use toml_edit::{ArrayOfTables, DocumentMut, Item, Table};

const HOOK_SIGNATURE: &str = "agent-hud-hook";

fn quote_exe_cmd(hook_exe_path: &str, args: &str) -> String {
    format!("\"{hook_exe_path}\" {args}")
}

fn kimi_hook_entries(hook_exe_path: &str) -> [(&'static str, String, i64); 4] {
    [
        ("SessionStart", quote_exe_cmd(hook_exe_path, "--agent kimi --event SessionStart"), 5),
        ("PreToolUse", quote_exe_cmd(hook_exe_path, "--agent kimi --event PreToolUse"), 5),
        ("PostToolUse", quote_exe_cmd(hook_exe_path, "--agent kimi --event PostToolUse"), 5),
        ("Stop", quote_exe_cmd(hook_exe_path, "--agent kimi --event Stop"), 5),
    ]
}

pub(crate) fn kimi_preview_toml(hook_exe_path: &str) -> String {
    let mut doc = DocumentMut::new();
    let mut list = ArrayOfTables::new();
    for (event, command, timeout) in kimi_hook_entries(hook_exe_path) {
        let mut table = Table::new();
        table.insert("event", toml_edit::value(event));
        table.insert("command", toml_edit::value(command));
        table.insert("timeout", toml_edit::value(timeout));
        list.push(table);
    }
    doc.insert("hooks", Item::ArrayOfTables(list));
    doc.to_string()
}

pub(crate) fn install_kimi_toml_at(path: &Path, hook_exe_path: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("创建目录失败: {e}"))?;
    }
    let raw = if path.exists() {
        let text = std::fs::read_to_string(path).map_err(|e| format!("读取原配置失败: {e}"))?;
        let backup = format!("{}.bak", path.display());
        std::fs::write(&backup, &text).map_err(|e| format!("写入备份失败: {e}"))?;
        text
    } else {
        String::new()
    };
    let mut doc: DocumentMut = if raw.trim().is_empty() {
        DocumentMut::new()
    } else {
        raw.parse().map_err(|e| format!("原 TOML 解析失败: {e}"))?
    };
    let mut kept = ArrayOfTables::new();
    if let Some(existing) = doc.get("hooks").and_then(|item| item.as_array_of_tables()) {
        for table in existing.iter() {
            let cmd = table.get("command").and_then(|v| v.as_str()).unwrap_or("");
            if !cmd.contains(HOOK_SIGNATURE) {
                kept.push(table.clone());
            }
        }
    }
    for (event, command, timeout) in kimi_hook_entries(hook_exe_path) {
        let mut table = Table::new();
        table.insert("event", toml_edit::value(event));
        table.insert("command", toml_edit::value(command));
        table.insert("timeout", toml_edit::value(timeout));
        kept.push(table);
    }
    doc.insert("hooks", Item::ArrayOfTables(kept));
    std::fs::write(path, doc.to_string()).map_err(|e| format!("写入配置失败: {e}"))
}

pub(crate) fn uninstall_kimi_toml_at(path: &Path) -> Result<(), String> {
    if !path.exists() {
        return Ok(());
    }
    let raw = std::fs::read_to_string(path).map_err(|e| format!("读取原配置失败: {e}"))?;
    let backup = format!("{}.bak", path.display());
    std::fs::write(&backup, &raw).map_err(|e| format!("写入备份失败: {e}"))?;
    if raw.trim().is_empty() {
        return Ok(());
    }
    let mut doc: DocumentMut = raw.parse().map_err(|e| format!("原 TOML 解析失败: {e}"))?;
    let mut kept = ArrayOfTables::new();
    if let Some(existing) = doc.get("hooks").and_then(|item| item.as_array_of_tables()) {
        for table in existing.iter() {
            let cmd = table.get("command").and_then(|v| v.as_str()).unwrap_or("");
            if !cmd.contains(HOOK_SIGNATURE) {
                kept.push(table.clone());
            }
        }
    }
    if kept.is_empty() {
        doc.remove("hooks");
    } else {
        doc.insert("hooks", Item::ArrayOfTables(kept));
    }
    std::fs::write(path, doc.to_string()).map_err(|e| format!("写入配置失败: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn kimi_toml_hooks_install_idempotently_and_uninstall_preserving_user_entries() {
        let dir = TempDir::new().unwrap();
        let file = dir.path().join("config.toml");
        let initial = "# Kimi Code config\ndefault_model = \"kimi-k2\"\n\n[[hooks]]\nevent = \"Stop\"\ncommand = \"echo user-hook\"\n";
        std::fs::write(&file, initial).unwrap();

        install_kimi_toml_at(&file, r"C:\bin\agent-hud-hook.exe").unwrap();
        let first = std::fs::read_to_string(&file).unwrap();
        assert!(first.contains("echo user-hook"));
        assert!(first.contains("--agent kimi --event Stop"));
        assert!(first.contains("# Kimi Code config"));

        install_kimi_toml_at(&file, r"C:\bin\agent-hud-hook.exe").unwrap();
        let second = std::fs::read_to_string(&file).unwrap();
        assert_eq!(first, second, "idempotent TOML merge");

        uninstall_kimi_toml_at(&file).unwrap();
        let cleaned = std::fs::read_to_string(&file).unwrap();
        assert!(cleaned.contains("echo user-hook"));
        assert!(!cleaned.contains(HOOK_SIGNATURE));
    }
}
