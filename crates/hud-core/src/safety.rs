use crate::protocol::RiskLevel;
use serde_json::Value;

fn collect_strings(val: &Value, out: &mut Vec<String>) {
    match val {
        Value::String(s) => out.push(s.clone()),
        Value::Array(arr) => {
            for item in arr {
                collect_strings(item, out);
            }
        }
        Value::Object(map) => {
            for v in map.values() {
                collect_strings(v, out);
            }
        }
        _ => {}
    }
}

fn contains_command_token(haystack: &str, token: &str) -> bool {
    haystack.split_whitespace().any(|w| w == token)
}

pub fn assess_risk(tool_name: &str, summary: &str, raw_args: &Value) -> (RiskLevel, Option<String>) {
    let mut parts = vec![tool_name.to_string(), summary.to_string()];
    collect_strings(raw_args, &mut parts);
    let combined = parts.join(" ").to_ascii_lowercase();

    let patterns: &[(&str, &str)] = &[
        ("rm -rf", "高危递归强制删除 (rm -rf)"),
        ("rm -fr", "高危递归强制删除 (rm -fr)"),
        ("del /s", "高危目录递归删除 (del /s)"),
        ("rd /s", "高危目录递归删除 (rd /s)"),
        ("rmdir /s", "高危目录递归删除 (rmdir /s)"),
        ("git push --force", "高危 Git 强推 (git push --force)"),
        ("git push -f", "高危 Git 强推 (git push -f)"),
        ("git reset --hard", "高危 Git 硬重置 (git reset --hard)"),
        ("git clean -fd", "高危 Git 清理未追踪文件 (git clean -fd)"),
        ("git clean -xfd", "高危 Git 清理未追踪文件 (git clean -xfd)"),
        ("drop table", "高危数据库删表操作 (DROP TABLE)"),
        ("drop database", "高危数据库删库操作 (DROP DATABASE)"),
        ("truncate table", "高危数据表清空操作 (TRUNCATE TABLE)"),
        ("taskkill /f", "高危强制结束进程 (taskkill /f)"),
        ("reg delete", "高危注册表删除 (reg delete)"),
        ("| sh", "高危远程脚本管道执行 (| sh)"),
        ("| bash", "高危远程脚本管道执行 (| bash)"),
        ("| iex", "高危 PowerShell 管道执行 (| iex)"),
        ("invoke-expression", "高危动态脚本执行 (Invoke-Expression)"),
        ("sudo ", "高危提权命令 (sudo)"),
    ];

    for (pat, reason) in patterns {
        if combined.contains(pat) {
            return (RiskLevel::High, Some((*reason).to_string()));
        }
    }

    if combined.contains("remove-item")
        && (combined.contains("-recurse") || combined.contains("-force"))
    {
        return (
            RiskLevel::High,
            Some("高危 PowerShell 强制删除 (Remove-Item)".to_string()),
        );
    }

    if contains_command_token(&combined, "format") || contains_command_token(&combined, "format.com")
    {
        return (RiskLevel::High, Some("高危磁盘格式化指令 (format)".to_string()));
    }

    if contains_command_token(&combined, "shutdown") || combined.contains("shutdown ") {
        return (
            RiskLevel::High,
            Some("高危系统关机/重启指令 (shutdown)".to_string()),
        );
    }

    (RiskLevel::Normal, None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn classifies_normal_and_high_risk_commands() {
        let (risk, reason) = assess_risk("Bash", "cargo test --workspace", &json!({"command": "cargo test"}));
        assert_eq!(risk, RiskLevel::Normal);
        assert!(reason.is_none());

        let (risk2, reason2) = assess_risk(
            "Bash",
            "git push --force origin main",
            &json!({"command": "git push --force origin main"}),
        );
        assert_eq!(risk2, RiskLevel::High);
        assert!(reason2.is_some());

        let (risk3, _) = assess_risk(
            "run_command",
            "Remove-Item ./dist -Recurse -Force",
            &json!({}),
        );
        assert_eq!(risk3, RiskLevel::High);

        // "--format" flag should not false-positive as disk format command
        let (risk4, _) = assess_risk("Bash", "cargo fmt --check --format json", &json!({}));
        assert_eq!(risk4, RiskLevel::Normal);
    }
}
