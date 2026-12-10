//! Per-client component state: how what Agent HUD put into each client (its
//! MCP tools, its two-way messaging) stands, decided from evidence — the
//! config entry, the program it points at, the helper or plugin version,
//! session check-ins and process sightings — with the actions that fix each.
//! Tools and messaging are two capabilities with separate states, never one.
use super::entry;
use super::{config_file, Client, CLIENTS, Places};
use crate::mcp::{clients::addons, journal::write_private_json};
use hud_core::AgentKind;
use hud_platform_win::acl::private_file;
use serde_json::{json, Value};
use std::{collections::HashMap, fs, io::Read, path::Path};

/// Agent HUD's Claude Code plugin ships at this version; `claude.rs` writes
/// it into the plugin's `plugin.json`.
const CLAUDE_PLUGIN_VERSION: &str = "1.0.0";
/// A Claude Code plugin check-in stays fresh for this long, as `claude.rs` counts.
const CLAUDE_CHECK_IN_MS: i64 = 20_000;

/// Process sightings for the Codex cut-tool-server diagnosis: after an
/// Agent HUD update on Windows the installer stops the `--mcp --client codex`
/// relays (they hold the file being replaced) and Codex starts them again
/// only for a new session, so Codex runs on with no tool server.
#[derive(Default, Clone, Copy, Debug)]
pub(crate) struct CodexEvidence {
    pub codex_running: bool,
    pub hud_tools_running: bool,
}

const CUT_NOTE: &str = "Agent HUD was updated while Codex was open, so Codex sessions opened since then have no Agent HUD tool server: start a new Codex session, or restart Codex.";

/// Every client's row, with live process and hook evidence.
pub(crate) fn rows(places: &Places) -> Vec<Value> {
    let codex = super::codex_process_evidence(&places.exe);
    let added = added_clients(places);
    let hooks = hook_statuses();
    CLIENTS.iter().map(|client| {
        let tools = tools(client, places, &codex, &added);
        let state = tools["state"].as_str().unwrap_or_default().to_owned();
        let messages = messages(client, places, &codex, hooks.get(client.id).copied(), &state);
        json!({
            "id": client.id, "name": client.name,
            "available": super::available(client, places),
            "installed": state != "not_installed" && state != "removed" && state != "unreadable",
            "state": tools["state"], "reason": tools["reason"], "actions": tools["actions"], "evidence": tools["evidence"],
            "tools": tools, "messages": messages,
        })
    }).collect()
}

/// How Agent HUD's tools stand in one client, from the entry, the program it
/// points at, and the process evidence. `added` is Agent HUD's own record of
/// clients it has installed its tools in, so one taken out by hand since is
/// not silently filled in again.
pub(crate) fn tools(client: &Client, places: &Places, codex: &CodexEvidence, added: &[String]) -> Value {
    let reading = entry::read(client, places);
    if let Some(reason) = reading.unreadable {
        return capability("unreadable", Some(&reason), &[], json!({"config": config_file(client, places)}));
    }
    let Some(item) = reading.entry else {
        return if added.iter().any(|kept| kept == client.id) {
            capability("removed", Some(&format!("Agent HUD's tools were taken out of {}. Agent HUD leaves them out until you add them again.", client.name)), &["install"], json!({"recorded": true}))
        } else {
            capability("not_installed", Some(&format!("Agent HUD's tools are not configured for {}.", client.name)), &["install"], json!({"config": config_file(client, places)}))
        };
    };
    if reading.off {
        return capability("turned_off", Some(&format!("Agent HUD's tools are turned off in {}'s own settings. Agent HUD leaves them off until you turn them on.", client.name)), &["turn_on"], evidence(client, places, &item));
    }
    let look = evidence(client, places, &item);
    let Some(command) = look["command"].as_str() else {
        return capability("configured", Some("Agent HUD's entry has no command Agent HUD can check."), &[], look);
    };
    if !look["commandExists"].as_bool().unwrap_or(false) {
        return capability("path_invalid", Some(&format!("The program Agent HUD's entry points at ({command}) no longer exists. Update it to point at this Agent HUD.")), &["update"], look);
    }
    if !look["commandCurrent"].as_bool().unwrap_or(false) {
        return capability("update_pending", Some("Agent HUD's entry points at another copy of Agent HUD. Update it to point at this one."), &["update"], look);
    }
    if client.id == "codex" {
        if codex.codex_running && !codex.hud_tools_running { return capability("cut", Some(CUT_NOTE), &[], look); }
        if codex.hud_tools_running { return capability("connected", Some("A Codex session is running Agent HUD's tool server."), &[], look); }
    }
    capability("configured", Some(&format!("Waiting for a {} session to connect to Agent HUD's tool server.", client.name)), &[], look)
}

/// How two-way messaging stands in one client; a separate capability from
/// the tools, with its own evidence.
pub(crate) fn messages(client: &Client, places: &Places, codex: &CodexEvidence, hook_installed: Option<bool>, tools_state: &str) -> Value {
    match client.id {
        "claude" => claude_messages(places),
        "codex" => codex_messages(codex, tools_state),
        "deepseek" | "pi" | "oh-my-pi" | "step-code" | "opencode" | "kilo" | "mimo-code"
        | "cline" | "roo-code" => addon_messages(client, places, tools_state),
        // These answer on the session's next completion, through Agent HUD's
        // Windows completion hook (with ACP/CLI native routes where supported).
        "cursor" | "trae" | "trae-cn" | "workbuddy" | "codebuddy" | "codebuddy-cn"
        | "kimi" | "zcode" | "qoder" | "qoder-cn" | "qoder-work"
        | "gemini-cli" | "qwen" | "copilot" | "droid" | "devin" | "goose" => match hook_installed {
            Some(true) => capability("configured", Some("Messages enter on the session's next completion through Agent HUD's Windows completion hook."), &[], json!({"hook": true})),
            Some(false) => capability("not_installed", Some("Agent HUD's completion hook is not installed for this client, so messages cannot enter its sessions."), &[], json!({"hook": false})),
            None => capability("unknown", Some("Agent HUD did not check this client's completion hook."), &[], json!({})),
        },
        "antigravity" | "antigravity-ide" | "antigravity-cli" => {
            capability("configured", Some("Supports experimental ACP / local RPC delivery when enabled in Agent HUD settings."), &[], crate::mcp::clients::acp::antigravity_probe_summary())
        }
        "muse-code" | "prime-agent" | "grok-cli" | "hermes" | "openclaw" | "command-code" | "minimax-code" => {
            capability("configured", Some("Supports ACP or native CLI gateway/resume delivery when sessions are active."), &[], json!({"route": "cli-native"}))
        }
        _ => capability("unknown", Some("Half-duplex MCP sending and reply polling (get_replies) are supported; no active push route is registered."), &[], json!({})),
    }
}

fn codex_messages(codex: &CodexEvidence, tools_state: &str) -> Value {
    if tools_state == "not_installed" || tools_state == "removed" {
        capability("not_installed", Some("Configure Agent HUD's tools in Codex first; its sessions answer through them."), &["install"], json!({}))
    } else if codex.hud_tools_running {
        capability("connected", Some("A Codex session is running Agent HUD's tool server."), &[], json!({"process": true}))
    } else if codex.codex_running {
        capability("cut", Some(CUT_NOTE), &[], json!({"process": false}))
    } else {
        capability("configured", Some("Waiting for a Codex session to connect to Agent HUD's tool server."), &[], json!({}))
    }
}

fn addon_messages(client: &Client, places: &Places, tools_state: &str) -> Value {
    let agent = match client.id {
        "deepseek" => AgentKind::DeepSeek,
        "pi" => AgentKind::Pi,
        "oh-my-pi" => AgentKind::OhMyPi,
        "step-code" => AgentKind::StepCode,
        "kilo" => AgentKind::Kilo,
        "mimo-code" => AgentKind::MimoCode,
        "cline" => AgentKind::Cline,
        "roo-code" => AgentKind::RooCode,
        _ => AgentKind::OpenCode,
    };
    let sessions: Vec<String> = addons::observed(&places.data).iter()
        .filter(|seen| seen.agent == agent).map(|seen| seen.id.clone()).collect();
    let evidence = json!({"sessions": sessions});
    // The delivery add-on is a file in the client's own folders, and taking
    // Agent HUD's tools out of the client's settings does not take it out:
    // it keeps checking in and keeps taking prompts, which is all `send`
    // asks for. So messaging stands on the check-in, and reads connected for
    // as long as one is fresh — it falls to not_installed only once the last
    // check-in goes stale and there are no tools to install from.
    if !sessions.is_empty() {
        let reason = if tools_state == "not_installed" || tools_state == "removed" {
            format!("A session is still checking in with its Agent HUD delivery add-on, so messages still reach it, although Agent HUD's tools were taken out of {}.", client.name)
        } else {
            "A session checked in with its Agent HUD delivery add-on.".to_owned()
        };
        return capability("connected", Some(&reason), &[], evidence);
    }
    if tools_state == "not_installed" || tools_state == "removed" {
        capability("not_installed", Some("Configure Agent HUD's tools first, then prepare the delivery add-on."), &["install"], evidence)
    } else {
        capability("configured", Some("Waiting for a session to check in with its Agent HUD delivery add-on."), &[], evidence)
    }
}

/// Agent HUD's Claude Code plugin: whether it is prepared, its version
/// against the bundled one, and which sessions checked in with it.
pub(crate) fn claude_messages(places: &Places) -> Value {
    let root = places.data.join("claude-plugin");
    let manifest = read_json(&root.join(".claude-plugin").join("plugin.json"));
    let prepared = manifest.is_some() && root.join("hooks").join("register.ts").is_file();
    let version = manifest.as_ref().and_then(|row| row["version"].as_str()).map(str::to_owned);
    let sessions = checked_in_sessions(&places.data.join("claude-channel").join("sessions"));
    let behind = prepared && version.as_deref() != Some(CLAUDE_PLUGIN_VERSION);
    let (state, reason, actions) = if !prepared {
        ("not_installed", Some("Agent HUD's Claude Code plugin is not prepared yet, so Claude Code sessions cannot answer."), vec!["prepare"])
    } else if behind {
        ("update_pending", Some("Claude Code runs an older Agent HUD plugin than this version's. Prepare it again to bring it up to date."), vec!["prepare"])
    } else if !sessions.is_empty() {
        ("connected", None, vec![])
    } else {
        ("configured", Some("The plugin is prepared; waiting for a session to check in with it."), vec![])
    };
    capability(state, reason, &actions, json!({"version": version, "shipped": CLAUDE_PLUGIN_VERSION, "sessions": sessions}))
}

fn capability(state: &str, reason: Option<&str>, actions: &[&str], evidence: Value) -> Value {
    json!({"state": state, "reason": reason, "actions": actions, "evidence": evidence})
}

fn evidence(client: &Client, places: &Places, item: &Value) -> Value {
    let command = match client.id {
        "opencode" | "kilo" | "mimo-code" | "teleagent" => item["command"][0].as_str().map(str::to_owned),
        _ => item["command"].as_str().map(str::to_owned).map(|text| text.trim_matches('"').to_owned()),
    };
    json!({
        "config": config_file(client, places),
        "entry": item,
        "command": command,
        "commandCurrent": command.as_deref().is_some_and(|text| same_program(text, &places.exe)),
        "commandExists": command.as_deref().is_some_and(|text| Path::new(text).exists()),
    })
}

/// The configured program is this one: the same path, compared without
/// Windows's case distinction, or the same file once canonicalized.
fn same_program(text: &str, exe: &Path) -> bool {
    if text.trim_matches('"').eq_ignore_ascii_case(&exe.to_string_lossy()) { return true; }
    match (Path::new(text).canonicalize(), exe.canonicalize()) {
        (Ok(left), Ok(right)) => left == right,
        _ => false,
    }
}

/// Sessions that checked in with the Claude Code plugin recently.
fn checked_in_sessions(channel: &Path) -> Vec<String> {
    let now = chrono::Utc::now().timestamp_millis();
    fs::read_dir(channel).into_iter().flatten().flatten().take(256).filter_map(|entry| {
        let id = entry.path().file_stem()?.to_str()?.to_owned();
        let row = read_json(&entry.path())?;
        let fresh = row["channelVersion"].as_u64().is_some_and(|version| version >= 1)
            && row["at"].as_i64().is_some_and(|at| (0..=CLAUDE_CHECK_IN_MS).contains(&(now - at)));
        fresh.then_some(id)
    }).collect()
}

fn read_json(path: &Path) -> Option<Value> {
    if !path.is_file() { return None; }
    let mut bytes = Vec::new();
    private_file(path, false).ok()?.read_to_end(&mut bytes).ok()?;
    serde_json::from_slice(&bytes).ok()
}

// Agent HUD's own record of the clients it has installed its tools in, so a
// server that disappears without Agent HUD removing it reads as taken out by
// the person. Small, private, atomic; never inside the client's settings.
const RECORD: &str = "hud-tools-added.json";

pub(crate) fn added_clients(places: &Places) -> Vec<String> {
    read_json(&places.data.join(RECORD))
        .and_then(|row| serde_json::from_value::<Vec<String>>(row).ok())
        .unwrap_or_default()
}

pub(crate) fn note_added(places: &Places, id: &str) {
    let mut added = added_clients(places);
    if added.iter().any(|kept| kept == id) { return; }
    added.push(id.to_owned());
    let _ = write_private_json(&places.data, RECORD, &added);
}

pub(crate) fn clear_added(places: &Places, id: &str) {
    if !added_clients(places).iter().any(|kept| kept == id) { return; }
    let added: Vec<String> = added_clients(places).into_iter().filter(|kept| kept != id).collect();
    let _ = write_private_json(&places.data, RECORD, &added);
}

/// Whether Agent HUD's completion hook is installed for each client that
/// answers through it, read once from the clients' own hook settings.
fn hook_statuses() -> HashMap<&'static str, bool> {
    let hook = hud_core::clients::resolve_hook_exe().to_string_lossy().into_owned();
    hud_core::hooks_config::inspect_hook_configs(&hook).into_iter().filter_map(|row| {
        let id = match row.agent {
            AgentKind::Cursor => "cursor",
            AgentKind::Trae => "trae",
            AgentKind::TraeCn => "trae-cn",
            AgentKind::WorkBuddy => "workbuddy",
            AgentKind::CodeBuddy => "codebuddy",
            AgentKind::CodeBuddyCn => "codebuddy-cn",
            AgentKind::Kimi => "kimi",
            AgentKind::ZCode => "zcode",
            AgentKind::Qoder => "qoder",
            AgentKind::QoderCn => "qoder-cn",
            AgentKind::QoderWork => "qoder-work",
            AgentKind::GeminiCli => "gemini-cli",
            AgentKind::Qwen => "qwen",
            AgentKind::Copilot => "copilot",
            AgentKind::Droid => "droid",
            AgentKind::Devin => "devin",
            AgentKind::Goose => "goose",
            _ => return None,
        };
        Some((id, row.installed))
    }).collect()
}
