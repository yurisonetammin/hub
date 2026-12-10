//! Tier 3: Fallback reader invoking `agy -p /usage --output-format json`.
use super::os_probe;
use super::quotas::{antigravity_account_id, group_word, status_from_windows, window_from_fraction};
use crate::agents::common::parse_rfc3339_ms;
use crate::agents::types::{AccountQuotaView, QuotaWindow, ScanContext};
use crate::protocol::AgentKind;
use serde_json::Value;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const CLI_TIMEOUT: Duration = Duration::from_secs(12);

/// Parses JSON output from `agy -p /usage --output-format json`.
pub fn parse_cli_usage(scope: &str, body: &Value, now_ms: i64) -> Result<AccountQuotaView, String> {
    if body["status"] == "ERROR" {
        let reason = body["error"].as_str().map(str::trim).unwrap_or("");
        return Err(if reason.is_empty() {
            "agy is running, but its quota could not be read".to_string()
        } else {
            format!("Antigravity quota could not be read: {reason}")
        });
    }
    if body["status"] != "SUCCESS" || body["command"]["name"] != "usage" {
        return Err("agy is running, but its quota could not be read".to_string());
    }
    let groups = body["command"]["data"]["groups"]
        .as_array()
        .ok_or_else(|| "agy returned missing quota groups".to_string())?;

    let mut seen_ids = BTreeSet::new();
    let mut active_groups = BTreeSet::new();
    let mut parsed: Vec<(String, Option<&str>, f64, Option<i64>)> = Vec::new();

    for (index, group) in groups.iter().enumerate() {
        let buckets = group["buckets"]
            .as_array()
            .ok_or_else(|| "agy returned invalid quota buckets".to_string())?;
        let group_name = group["name"].as_str().unwrap_or("");
        for bucket in buckets {
            let key = bucket["id"]
                .as_str()
                .filter(|id| !id.is_empty())
                .ok_or_else(|| "agy returned bucket without id".to_string())?;
            if !seen_ids.insert(key) {
                return Err("agy returned duplicate quota bucket id".to_string());
            }
            active_groups.insert(index);
            let Some(fraction) = bucket["remaining_fraction"]
                .as_f64()
                .filter(|v| v.is_finite() && (0.0..=1.0).contains(v))
            else {
                continue;
            };
            let reset_ms = bucket["reset_time"].as_str().and_then(parse_rfc3339_ms);
            let window_kind = bucket["window"].as_str();
            let word = if group_name.is_empty() {
                bucket["name"].as_str().unwrap_or(key).to_owned()
            } else {
                group_word(group_name)
            };
            parsed.push((word, window_kind, fraction, reset_ms));
        }
    }

    let single_group = active_groups.len() == 1;
    let windows: Vec<QuotaWindow> = parsed
        .into_iter()
        .map(|(word, window_kind, fraction, reset_ms)| {
            let label = match (single_group, window_kind) {
                (true, Some("weekly")) => "Weekly".to_string(),
                (true, Some("5h")) => "5h".to_string(),
                (false, Some("weekly")) => format!("{word} 7d"),
                (false, Some("5h")) => format!("{word} 5h"),
                _ => word,
            };
            window_from_fraction(label, fraction, reset_ms)
        })
        .collect();

    let status = status_from_windows(&windows);
    let note = windows
        .is_empty()
        .then(|| "agy reports no quota percentage.".to_string());

    Ok(AccountQuotaView {
        id: antigravity_account_id(&[scope]),
        agent: AgentKind::Antigravity,
        provider: "antigravity_cli_usage".to_string(),
        account_label: Some("Antigravity CLI".to_string()),
        plan: None,
        status,
        windows,
        balance: None,
        balance_currency: None,
        note,
        updated_at_ms: now_ms, reset_credits: None,
    })
}

/// Locates an `agy` CLI executable from running processes or standard install paths.
pub fn find_agy_executable(ctx: &ScanContext, running_cli: Option<&str>) -> Option<PathBuf> {
    if let Some(exe) = running_cli.map(PathBuf::from).filter(|p| p.is_file()) {
        return Some(exe);
    }
    let mut candidates = Vec::new();
    for home in &ctx.homes {
        candidates.push(home.join(".local").join("bin").join("agy.exe"));
        candidates.push(home.join(".local").join("bin").join("agy"));
        candidates.push(home.join(".gemini").join("antigravity-cli").join("bin").join("agy.exe"));
        candidates.push(home.join(".gemini").join("antigravity-cli").join("bin").join("agy"));
    }
    if let Some(ref local) = ctx.local_appdata {
        candidates.push(local.join("Programs").join("Antigravity").join("bin").join("agy.exe"));
        candidates.push(local.join("Programs").join("antigravity").join("bin").join("agy.exe"));
    }
    for path in candidates {
        if path.is_file() {
            return Some(path);
        }
    }
    find_in_path("agy.exe").or_else(|| find_in_path("agy"))
}

fn find_in_path(bin: &str) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        let candidate = dir.join(bin);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

/// Runs `agy -p /usage --output-format json` with a bounded timeout and hidden console.
pub fn invoke_cli_usage(
    executable: &Path,
    scope: &str,
    now_ms: i64,
) -> Result<AccountQuotaView, String> {
    let mut cmd = Command::new(executable);
    cmd.args(["-p", "/usage", "--output-format", "json"])
        .env("AGY_CLI_DISABLE_AUTO_UPDATE", "true")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    os_probe::configure_hidden_command(&mut cmd);

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("failed to launch agy: {e}"))?;
    let deadline = Instant::now() + CLI_TIMEOUT;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(50));
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("agy /usage timed out".to_string());
            }
        }
    }

    let output = child
        .wait_with_output()
        .map_err(|e| format!("failed reading agy output: {e}"))?;
    let text = String::from_utf8_lossy(&output.stdout);
    let body = extract_json_payload(&text)
        .ok_or_else(|| "agy /usage returned non-JSON output".to_string())?;
    parse_cli_usage(scope, &body, now_ms)
}

fn extract_json_payload(stdout: &str) -> Option<Value> {
    let trimmed = stdout.trim();
    if let Ok(v) = serde_json::from_str::<Value>(trimmed) {
        return Some(v);
    }
    // Some CLI builds emit status lines before the final JSON line.
    for line in trimmed.lines().rev() {
        let l = line.trim();
        if l.starts_with('{') {
            if let Ok(v) = serde_json::from_str::<Value>(l) {
                return Some(v);
            }
        }
    }
    None
}
