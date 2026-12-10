//! One-click MCP server and skill setup for the clients Agent HUD can reach.
//! How each one stands, and what repairs it, lives in `state` and `entry`.
use serde_json::{json, Value};
use std::{fs, path::{Path, PathBuf}};

mod entry;
mod registry;
mod state;

#[cfg(windows)]
mod probe_windows;
#[cfg(not(windows))]
mod probe_other;
#[cfg(windows)]
use probe_windows::codex_process_evidence;
#[cfg(not(windows))]
use probe_other::codex_process_evidence;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod state_tests;

pub(crate) use registry::{available, config_file, mcp_id_for_card, skill_dir, Client, Format, CLIENTS};

const MARK: &str = "managed-by: agent-hud";
const SERVER: &str = "agent-hud";

pub(crate) struct Places {
    pub home: PathBuf,
    pub app_data: PathBuf,
    pub local_app_data: PathBuf,
    pub exe: PathBuf,
    /// Agent HUD's own data folder for MCP state (the install record, the
    /// Claude Code plugin and channel, the delivery add-ons).
    pub data: PathBuf,
    /// Whether config/skill path resolution honors process environment overrides.
    pub use_env: bool,
}

impl Places {
    pub(crate) fn current() -> Option<Self> {
        let home = super::clients::user_home()?;
        let app_data = std::env::var_os("APPDATA").map(PathBuf::from)?;
        let local_app_data = std::env::var_os("LOCALAPPDATA").map(PathBuf::from)
            .unwrap_or_else(|| home.join("AppData").join("Local"));
        let exe = std::env::current_exe().ok()?;
        Some(Self {
            home,
            app_data,
            local_app_data,
            exe,
            data: hud_platform_win::ipc::default_data_dir().join("mcp"),
            use_env: true,
        })
    }
}

pub(crate) fn status(places: &Places) -> Value {
    json!({"exe": places.exe, "clients": state::rows(places)})
}

pub(crate) fn apply(places: &Places, id: &str, install: bool) -> Result<(), String> {
    let client = CLIENTS.iter().find(|client| client.id == id).ok_or("Unknown MCP client.")?;
    if install {
        // Never turns a server the person turned off back on: the entry's
        // fields are updated, its explicit off stays, and the state says so.
        entry::write(client, places, false)?;
        write_skill(client, places, true)?;
        state::note_added(places, client.id);
    } else {
        let _ = write_skill(client, places, false);
        entry::remove(client, places)?;
        state::clear_added(places, client.id);
    }
    Ok(())
}

/// Turns a server the person turned off on again, as they asked, pointing it
/// at this Agent HUD.
pub(crate) fn turn_on(places: &Places, id: &str) -> Result<(), String> {
    let client = CLIENTS.iter().find(|client| client.id == id).ok_or("Unknown MCP client.")?;
    entry::turn_on(client, places)?;
    write_skill(client, places, true)?;
    state::note_added(places, client.id);
    Ok(())
}

/// Points an installed entry at this executable, keeping whatever else the
/// person set on it, including an explicit off.
pub(crate) fn update(places: &Places, id: &str) -> Result<(), String> {
    let client = CLIENTS.iter().find(|client| client.id == id).ok_or("Unknown MCP client.")?;
    if entry::read(client, places).entry.is_none() {
        return Err(format!("Agent HUD's tools are not configured for {}.", client.name));
    }
    entry::write(client, places, false)?;
    write_skill(client, places, true)?;
    state::note_added(places, client.id);
    Ok(())
}

/// At every app start: entries already listed are pointed at this executable
/// and their skill brought up to date. A server the person turned off stays
/// off, a settings file Agent HUD cannot read stays alone, and nothing is
/// added that is not there.
pub(crate) fn repair(places: &Places) {
    for client in CLIENTS {
        let reading = entry::read(client, places);
        if reading.unreadable.is_some() || reading.entry.is_none() || reading.off { continue; }
        let _ = entry::write(client, places, false);
        let _ = write_skill(client, places, true);
        state::note_added(places, client.id);
    }
}

fn args(client: &Client) -> Vec<String> {
    vec!["--mcp".into(), "--client".into(), client.id.into()]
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

The server is named `agent-hud`. Your client may prefix tool names (for example `mcp__agent-hud__send_message` or `mcp__agent_hud__send_message`).

## Workflow
1. Call `list_sessions` first to inspect live target sessions (`id`, `client`, `cwd`, `status`, `reachable`, `steerable`, `reason`, `me`) and `startFolders` (where `start_session` can launch new sessions).
2. Call `send_message` (`to`, `text`, optional `require_reply`, `reply_to`, `delivery`, `request_id`) to queue one complete message — or `start_session` (`client`, `text`, optional `folder`) to open a new native session. Use `delivery: "steer"` only when explicitly asked by the user (or `steerOnOwn` is enabled) and `steerable` is true.
3. If your own client has no inbound push route (half-duplex MCP caller, e.g. `AGENT_HUD_SESSION_ID` configured), wait briefly or do local work, then call `get_replies` (optionally with `since`) to collect replies held in `awaiting_pickup` (retained for 1 hour).
4. After sending, use `list_sent_messages` to verify uncertain deliveries while reusing the same `request_id`. Never resend identical text blindly.

## Rules
- Check `list_models` before passing `model` or `reasoningEffort` to `start_session`/`send_message`; omit them unless requested and permitted by `atStart` / `perMessage`.
- When a received message asks you to reply, call `send_message` with `reply_to` set to its message id when you finish, even if only to say done.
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
