//! One client's Agent HUD entry in its settings file: read it, and write,
//! turn on or remove it by touching only the fields Agent HUD owns. Whatever
//! else the person set on the entry (env, timeouts), and every other server
//! in the file, stays as it was. An entry the person turned off in the
//! client (`enabled: false`, `disabled`, Codex's `enabled = false`) stays
//! off until they turn it on. Codex's `config.toml` is edited in place by
//! `codex`; every other client keeps a JSON settings file.
use super::{args, config_file, write_text, Client, Format, Places, SERVER};
use serde_json::{json, Map, Value};
use std::fs;

mod toml;
mod yaml;
use toml::{read_toml, remove_toml, write_toml};
use yaml::{read_yaml, remove_yaml, write_yaml};

/// A settings file is small; anything bigger is not one Agent HUD should edit.
const LIMIT: u64 = 4 * 1024 * 1024;

pub(super) struct Reading {
    /// The entry as found; Codex's as `{"command":..,"args":[..],"enabled":..}`.
    pub entry: Option<Value>,
    /// The person turned the server off in the client's own settings.
    pub off: bool,
    /// The file exists but Agent HUD will not edit it, and why.
    pub unreadable: Option<String>,
}

impl Reading {
    pub(super) fn absent() -> Self {
        Self { entry: None, off: false, unreadable: None }
    }
}

pub(super) fn read(client: &Client, places: &Places) -> Reading {
    match client.format {
        Format::Toml => return read_toml(client, places),
        Format::Yaml => return read_yaml(client, places),
        Format::Json => {}
    }
    let path = config_file(client, places);
    let text = match read_text(&path) {
        Ok(None) => return Reading::absent(),
        Ok(Some(text)) => text,
        Err(reason) => return Reading { entry: None, off: false, unreadable: Some(reason) },
    };
    let Ok(value) = serde_json::from_str::<Value>(&text) else {
        return Reading { entry: None, off: false, unreadable: Some(not_plain(client)) };
    };
    let entry = slot(&value, client).and_then(|slot| slot.get(SERVER)).cloned().filter(Value::is_object);
    let off = entry.as_ref().is_some_and(|entry| entry["disabled"] == true || entry["enabled"] == false);
    Reading { entry, off, unreadable: None }
}

/// Rewrites the entry to start this Agent HUD (`clear_off` also takes the
/// person's explicit off out, which only `turn_on` asks for). Returns
/// whether the file changed; idempotent, so a second run changes nothing.
pub(super) fn write(client: &Client, places: &Places, clear_off: bool) -> Result<bool, String> {
    match client.format {
        Format::Toml => return write_toml(client, places, clear_off),
        Format::Yaml => return write_yaml(client, places, clear_off),
        Format::Json => {}
    }
    let path = config_file(client, places);
    let original = read_text(&path)?.unwrap_or_default();
    let mut value = if original.trim().is_empty() {
        json!({})
    } else {
        serde_json::from_str(&original).map_err(|_| not_plain(client))?
    };
    if client.id == "muse-code" {
        if let Some(root) = value.as_object_mut() {
            root.entry("schema_version".to_string()).or_insert_with(|| json!(1));
        }
    }
    let servers = servers_slot(&mut value, client)?;
    let desired = fresh_entry(client, places);
    match servers.get_mut(SERVER).and_then(Value::as_object_mut) {
        // Keep whatever else the person set on the entry, such as env.
        Some(entry) => {
            let mut updated = entry.clone();
            for (key, item) in desired.as_object().unwrap() {
                updated.insert(key.clone(), item.clone());
            }
            if clear_off { take_off_keys(&mut updated); }
            if updated == *entry { return Ok(false); }
            *entry = updated;
        }
        None => { servers.insert(SERVER.into(), desired); }
    }
    let text = serde_json::to_string_pretty(&value).map_err(|error| error.to_string())?;
    write_text(&path, &text)?;
    Ok(true)
}

/// Turns the server the person turned off on again, as they asked, pointing
/// it at this Agent HUD.
pub(super) fn turn_on(client: &Client, places: &Places) -> Result<bool, String> {
    if read(client, places).entry.is_none() {
        return Err(format!("Agent HUD's tools are not configured for {}, so there is nothing to turn on.", client.name));
    }
    write(client, places, true)
}

pub(super) fn remove(client: &Client, places: &Places) -> Result<bool, String> {
    match client.format {
        Format::Toml => return remove_toml(client, places),
        Format::Yaml => return remove_yaml(client, places),
        Format::Json => {}
    }
    let path = config_file(client, places);
    let Some(original) = read_text(&path)? else { return Ok(false) };
    let mut value: Value = serde_json::from_str(&original).map_err(|_| not_plain(client))?;
    if slot(&value, client).and_then(|slot| slot.get(SERVER)).is_none() { return Ok(false); }
    let servers = servers_slot(&mut value, client)?;
    if servers.remove(SERVER).is_none() { return Ok(false); }
    let text = serde_json::to_string_pretty(&value).map_err(|error| error.to_string())?;
    write_text(&path, &text)?;
    Ok(true)
}

pub(super) fn not_plain(client: &Client) -> String {
    format!("{} MCP settings are not plain {}, so Agent HUD left them alone.", client.name, match client.format {
        Format::Json => "JSON",
        Format::Toml => "TOML",
        Format::Yaml => "YAML",
    })
}

pub(super) fn read_text(path: &std::path::Path) -> Result<Option<String>, String> {
    match fs::metadata(path) {
        Ok(meta) if meta.len() > LIMIT => {
            return Err(format!("{} is too large for Agent HUD to edit.", path.display()));
        }
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(format!("{} could not be read: {error}", path.display())),
    }
    fs::read_to_string(path).map(Some)
        .map_err(|error| format!("{} could not be read: {error}", path.display()))
}

fn is_opencode_style(id: &str) -> bool {
    matches!(id, "opencode" | "kilo" | "mimo-code" | "teleagent")
}

/// The object holding the client's MCP servers, creating the path to it.
fn servers_slot<'a>(value: &'a mut Value, client: &Client) -> Result<&'a mut Map<String, Value>, String> {
    let path: &[&str] = match client.id {
        id if is_opencode_style(id) => &["mcp"],
        "zcode" | "openclaw" => &["mcp", "servers"],
        "muse-code" => &["mcp_servers"],
        _ => &["mcpServers"],
    };
    let mut slot = value.as_object_mut().ok_or_else(|| not_plain(client))?;
    for key in path {
        let entry = slot.entry(key.to_string()).or_insert_with(|| json!({}));
        slot = entry.as_object_mut().ok_or_else(|| not_plain(client))?;
    }
    Ok(slot)
}

/// Read-only look at the servers object, without creating it.
fn slot<'a>(value: &'a Value, client: &Client) -> Option<&'a Map<String, Value>> {
    match client.id {
        id if is_opencode_style(id) => value["mcp"].as_object(),
        "zcode" | "openclaw" => value["mcp"]["servers"].as_object(),
        "muse-code" => value["mcp_servers"].as_object(),
        _ => value["mcpServers"].as_object(),
    }
}

fn fresh_entry(client: &Client, places: &Places) -> Value {
    if is_opencode_style(client.id) {
        let mut command = vec![json!(places.exe)];
        command.extend(args(client).into_iter().map(|arg| json!(arg)));
        return json!({"type": "local", "command": command});
    }
    if matches!(client.id, "zcode" | "droid" | "codebuddy" | "codebuddy-cn") {
        return json!({"type": "stdio", "command": places.exe, "args": args(client)});
    }
    if client.id == "copilot" {
        return json!({"type": "local", "command": places.exe, "args": args(client)});
    }
    let command = if matches!(client.id, "trae" | "trae-cn") {
        json!(format!("\"{}\"", places.exe.display()))
    } else {
        json!(places.exe)
    };
    json!({"command": command, "args": args(client)})
}

/// Takes the person's explicit off out of the entry, as `turn_on` asks.
fn take_off_keys(entry: &mut Map<String, Value>) {
    if entry.get("enabled") == Some(&Value::Bool(false)) { entry.remove("enabled"); }
    if entry.get("disabled") == Some(&Value::Bool(true)) { entry.remove("disabled"); }
}
