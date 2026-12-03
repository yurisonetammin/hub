//! One-click MCP server and skill setup for the clients Agent HUD can reach.
use serde_json::{json, Value};
use std::{fs, path::{Path, PathBuf}};

const MARK: &str = "managed-by: agent-hud";
const SERVER: &str = "agent-hud";

pub(crate) struct Places {
    pub home: PathBuf,
    pub app_data: PathBuf,
    pub exe: PathBuf,
}

impl Places {
    pub(crate) fn current() -> Option<Self> {
        let home = super::clients::user_home()?;
        let app_data = std::env::var_os("APPDATA").map(PathBuf::from)?;
        let exe = std::env::current_exe().ok()?;
        Some(Self { home, app_data, exe })
    }
}

#[derive(Clone, Copy)]
struct Client {
    id: &'static str,
    name: &'static str,
}

const CLIENTS: &[Client] = &[
    Client { id: "claude", name: "Claude Code" },
    Client { id: "codex", name: "Codex" },
    Client { id: "cursor", name: "Cursor" },
    Client { id: "trae", name: "TRAE" },
    Client { id: "workbuddy", name: "WorkBuddy" },
    Client { id: "opencode", name: "OpenCode" },
    Client { id: "pi", name: "Pi" },
];

pub(crate) fn status(places: &Places) -> Value {
    json!({
        "exe": places.exe,
        "clients": CLIENTS.iter().map(|client| json!({
            "id": client.id,
            "name": client.name,
            "available": available(client, places),
            "installed": listed(client, places),
        })).collect::<Vec<_>>(),
    })
}

pub(crate) fn apply(places: &Places, id: &str, install: bool) -> Result<Value, String> {
    let client = CLIENTS.iter().find(|client| client.id == id).ok_or("Unknown MCP client.")?;
    if install {
        write_server(client, places)?;
        write_skill(client, places, true)?;
    } else {
        let _ = write_skill(client, places, false);
        remove_server(client, places)?;
    }
    Ok(status(places))
}

/// Points an already installed server at this executable. Never adds one.
pub(crate) fn repair(places: &Places) {
    for client in CLIENTS {
        if listed(client, places) {
            let _ = write_server(client, places);
            let _ = write_skill(client, places, true);
        }
    }
}

fn available(client: &Client, places: &Places) -> bool {
    match client.id {
        "claude" => places.home.join(".claude").is_dir() || super::clients::claude::executable().is_some(),
        "codex" => places.home.join(".codex").is_dir() || super::clients::codex::executable().is_some(),
        "cursor" => places.home.join(".cursor").is_dir(),
        "trae" => places.home.join(".trae").is_dir() || places.app_data.join("Trae").is_dir(),
        "workbuddy" => places.home.join(".workbuddy").is_dir(),
        "opencode" => places.home.join(".config").join("opencode").is_dir(),
        "pi" => places.home.join(".pi").is_dir(),
        _ => false,
    }
}

fn config_file(client: &Client, places: &Places) -> PathBuf {
    match client.id {
        "claude" => places.home.join(".claude.json"),
        "codex" => places.home.join(".codex").join("config.toml"),
        "cursor" => places.home.join(".cursor").join("mcp.json"),
        "trae" => places.app_data.join("Trae").join("User").join("mcp.json"),
        "workbuddy" => places.home.join(".workbuddy").join("mcp.json"),
        "opencode" => places.home.join(".config").join("opencode").join("opencode.json"),
        "pi" => places.home.join(".pi").join("agent").join("mcp.json"),
        _ => places.home.join("mcp.json"),
    }
}

fn skill_dir(client: &Client, places: &Places) -> PathBuf {
    let root = match client.id {
        "claude" => places.home.join(".claude").join("skills"),
        "cursor" => places.home.join(".cursor").join("skills"),
        "trae" => places.home.join(".trae").join("skills"),
        "workbuddy" => places.home.join(".workbuddy").join("skills"),
        _ => places.home.join(".agents").join("skills"),
    };
    root.join("agent-hud-messaging")
}

fn args(client: &Client) -> Vec<String> {
    vec!["--mcp".into(), "--client".into(), client.id.into()]
}

fn listed(client: &Client, places: &Places) -> bool {
    let path = config_file(client, places);
    let Ok(text) = fs::read_to_string(&path) else { return false };
    if client.id == "codex" {
        return text.contains("[mcp_servers.agent-hud]") || text.contains("[mcp_servers.\"agent-hud\"]");
    }
    let Ok(value) = serde_json::from_str::<Value>(&text) else { return false };
    if client.id == "opencode" {
        return value["mcp"][SERVER].is_object();
    }
    value["mcpServers"][SERVER].is_object()
}

fn write_server(client: &Client, places: &Places) -> Result<(), String> {
    if client.id == "codex" {
        return write_codex(places);
    }
    let path = config_file(client, places);
    let original = fs::read_to_string(&path).unwrap_or_default();
    let mut value = if original.trim().is_empty() {
        json!({})
    } else {
        serde_json::from_str(&original).map_err(|_| format!("{} MCP settings are not plain JSON, so Agent HUD left them alone.", client.name))?
    };
    let command = if client.id == "trae" {
        json!(format!("\"{}\"", places.exe.display()))
    } else {
        json!(places.exe)
    };
    let arguments = json!(args(client));
    if client.id == "opencode" {
        let mut command = vec![json!(places.exe)];
        command.extend(args(client).into_iter().map(|arg| json!(arg)));
        value["mcp"][SERVER] = json!({"type":"local","command":command,"enabled":true});
    } else {
        let entry = value["mcpServers"][SERVER].as_object().cloned();
        value["mcpServers"][SERVER] = json!({"command": command, "args": arguments});
        if let Some(entry) = entry {
            if let Some(env) = entry.get("env") {
                value["mcpServers"][SERVER]["env"] = env.clone();
            }
        }
    }
    write_text(&path, &serde_json::to_string_pretty(&value).map_err(|error| error.to_string())?)
}

fn remove_server(client: &Client, places: &Places) -> Result<(), String> {
    let path = config_file(client, places);
    if client.id == "codex" {
        let text = fs::read_to_string(&path).unwrap_or_default();
        return write_text(&path, &remove_codex_section(&text));
    }
    if !path.is_file() { return Ok(()); }
    let original = fs::read_to_string(&path).map_err(|error| error.to_string())?;
    let mut value: Value = serde_json::from_str(&original).map_err(|_| format!("{} MCP settings are not plain JSON.", client.name))?;
    if client.id == "opencode" {
        if let Some(mcp) = value["mcp"].as_object_mut() { mcp.remove(SERVER); }
    } else if let Some(servers) = value["mcpServers"].as_object_mut() {
        servers.remove(SERVER);
    }
    write_text(&path, &serde_json::to_string_pretty(&value).map_err(|error| error.to_string())?)
}

fn write_codex(places: &Places) -> Result<(), String> {
    let path = places.home.join(".codex").join("config.toml");
    let text = fs::read_to_string(&path).unwrap_or_default();
    let command = format!(
        "command = \"{}\"",
        places.exe.display().to_string().replace('\\', "\\\\").replace('"', "\\\"")
    );
    let args = "args = [\"--mcp\", \"--client\", \"codex\"]";
    let updated = if text.contains("[mcp_servers.agent-hud]") || text.contains("[mcp_servers.\"agent-hud\"]") {
        repoint_codex(&text, &command, args)
    } else if text.trim().is_empty() {
        format!("[mcp_servers.agent-hud]\n{command}\n{args}\n")
    } else {
        format!("{}\n[mcp_servers.agent-hud]\n{command}\n{args}\n", text.trim_end())
    };
    write_text(&path, &updated)
}

/// Replaces only `command` and `args` inside the agent-hud table. Other keys
/// the person set there, such as env, stay.
fn repoint_codex(text: &str, command: &str, args: &str) -> String {
    let mut out = String::new();
    let mut inside = false;
    let mut saw_command = false;
    let mut saw_args = false;
    let header = |line: &str| line.contains("mcp_servers.agent-hud") || line.contains("mcp_servers.\"agent-hud\"");
    for line in text.lines() {
        if line.trim_start().starts_with('[') {
            if inside {
                if !saw_command { out.push_str(command); out.push('\n'); }
                if !saw_args { out.push_str(args); out.push('\n'); }
            }
            inside = header(line);
            saw_command = false;
            saw_args = false;
            out.push_str(line);
            out.push('\n');
            continue;
        }
        if inside {
            let key = line.split('=').next().unwrap_or("").trim();
            if key == "command" { out.push_str(command); out.push('\n'); saw_command = true; continue; }
            if key == "args" { out.push_str(args); out.push('\n'); saw_args = true; continue; }
        }
        out.push_str(line);
        out.push('\n');
    }
    if inside {
        if !saw_command { out.push_str(command); out.push('\n'); }
        if !saw_args { out.push_str(args); out.push('\n'); }
    }
    out
}

fn replace_codex_section(text: &str, body: &str) -> String {
    let mut out = String::new();
    let mut skipping = false;
    let mut wrote = false;
    for line in text.lines() {
        let header = line.trim_start().starts_with('[');
        if header {
            if skipping && !wrote { out.push_str(body); wrote = true; }
            skipping = line.contains("mcp_servers.agent-hud") || line.contains("mcp_servers.\"agent-hud\"");
            if skipping { continue; }
        } else if skipping {
            continue;
        }
        out.push_str(line);
        out.push('\n');
    }
    if !wrote { out.push_str(body); }
    out
}

fn remove_codex_section(text: &str) -> String {
    replace_codex_section(text, "")
}

fn write_skill(client: &Client, places: &Places, install: bool) -> Result<(), String> {
    let dir = skill_dir(client, places);
    let file = dir.join("SKILL.md");
    if !install {
        if file.is_file() && fs::read_to_string(&file).unwrap_or_default().contains(MARK) {
            let _ = fs::remove_file(&file);
            let _ = fs::remove_dir(&dir);
        }
        return Ok(());
    }
    if file.is_file() && !fs::read_to_string(&file).unwrap_or_default().contains(MARK) {
        return Err(format!("{} already has a skill named agent-hud-messaging that Agent HUD did not write.", client.name));
    }
    fs::create_dir_all(&dir).map_err(|error| error.to_string())?;
    write_text(&file, &skill_text())
}

fn skill_text() -> String {
    format!(r#"---
name: agent-hud-messaging
description: Message another agent session on this computer through Agent HUD's MCP server.
metadata:
  {MARK}
---

# Agent HUD messages

The server is named `agent-hud`. Your client may prefix the tool, for example `mcp__agent-hud__send_message` or `mcp__agent_hud__send_message`.

- `list_sessions` shows the sessions you can message, including `model`, `steerable`, `steerReason`, `passLimit` and `sendsAs`. `startFolders` lists `folders`, `withoutFolder` and `app`.
- `send_message` sends one complete message. Queue it unless the user asked you to steer, or they turned on steering on your own.
- `start_session` opens a new Claude Code, Codex or DeepSeek Harness session in a folder from `startFolders`.
- `list_models` lists models. Leave `model` and `reasoningEffort` out unless the user asked, and never pass them when `atStart` or `reasoningEffortAtStart` is false.
- `list_sent_messages` is how you check a delivery that did not return. Do not send the same text again.

When a message asks you to reply, call `send_message` with `reply_to` set to its id when you finish, even if the reply is only that you are done.
"#)
}

fn write_text(path: &Path, text: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    let tmp = path.with_extension("agent-hud-tmp");
    fs::write(&tmp, text).map_err(|error| format!("Could not write {}: {error}", path.display()))?;
    if path.exists() {
        let bak = path.with_extension("agent-hud-bak");
        let _ = fs::remove_file(&bak);
        if let Err(error) = fs::rename(path, &bak) {
            let _ = fs::remove_file(&tmp);
            return Err(format!("Could not replace {}: {error}", path.display()));
        }
        if let Err(error) = fs::rename(&tmp, path) {
            let _ = fs::rename(&bak, path);
            let _ = fs::remove_file(&tmp);
            return Err(format!("Could not replace {}: {error}", path.display()));
        }
        let _ = fs::remove_file(&bak);
    } else if let Err(error) = fs::rename(&tmp, path) {
        let _ = fs::remove_file(&tmp);
        return Err(format!("Could not write {}: {error}", path.display()));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trae_quotes_the_command_and_a_moved_exe_is_repaired() {
        let root = crate::test_support::TempDir::new().unwrap();
        let places = Places {
            home: root.path().join("home"),
            app_data: root.path().join("app"),
            exe: root.path().join("Agent HUD").join("agent-hud.exe"),
        };
        fs::create_dir_all(places.home.join(".cursor")).unwrap();
        apply(&places, "cursor", true).unwrap();
        apply(&places, "trae", true).unwrap();
        let trae: Value = serde_json::from_str(&fs::read_to_string(config_file(&Client { id: "trae", name: "TRAE" }, &places)).unwrap()).unwrap();
        assert!(trae["mcpServers"]["agent-hud"]["command"].as_str().unwrap().starts_with('"'));
        assert!(skill_dir(&Client { id: "cursor", name: "Cursor" }, &places).join("SKILL.md").is_file());
        let moved = Places { exe: root.path().join("next.exe"), ..places };
        repair(&moved);
        let cursor: Value = serde_json::from_str(&fs::read_to_string(moved.home.join(".cursor/mcp.json")).unwrap()).unwrap();
        assert_eq!(cursor["mcpServers"]["agent-hud"]["command"], json!(moved.exe));
        apply(&moved, "cursor", false).unwrap();
        let cursor: Value = serde_json::from_str(&fs::read_to_string(moved.home.join(".cursor/mcp.json")).unwrap()).unwrap();
        assert!(cursor["mcpServers"].get("agent-hud").is_none());
    }
}
