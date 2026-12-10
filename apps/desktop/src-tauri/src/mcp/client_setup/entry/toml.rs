//! TOML MCP settings (`codex`, `grok-cli`, `step-code`), edited in place line
//! by line: only the entry's `command` and `args` change, so env, timeouts,
//! tool filters and the rest of the file stay as they were.
use super::super::{args, config_file, write_text, Client, Places, SERVER};
use super::{read_text, Reading};
use serde_json::json;

fn toml_table(line: &str) -> Option<Vec<String>> {
    let rest = line.trim().strip_prefix('[')?;
    if rest.starts_with('[') { return None; }
    let mut parts = Vec::new();
    let mut part = String::new();
    let mut plain = true;
    let mut quoted = false;
    let mut escaped = false;
    let mut closed = false;
    for ch in rest.chars() {
        if closed { break; }
        if quoted {
            if escaped { part.push(ch); escaped = false; }
            else if ch == '\\' { escaped = true; }
            else if ch == '"' { quoted = false; }
            else { part.push(ch); }
            continue;
        }
        match ch {
            '"' => { quoted = true; plain = false; }
            '.' => { parts.push(take_part(&mut part, plain)); plain = true; }
            ']' => closed = true,
            _ => part.push(ch),
        }
    }
    if !closed { return None; }
    parts.push(take_part(&mut part, plain));
    Some(parts)
}

fn take_part(part: &mut String, plain: bool) -> String {
    let text = std::mem::take(part);
    if plain { text.trim().to_owned() } else { text }
}

fn main_header(line: &str) -> bool {
    toml_table(line).is_some_and(|table| table.len() == 2 && table[0] == "mcp_servers" && table[1] == SERVER)
}

fn owned_header(line: &str) -> bool {
    toml_table(line).is_some_and(|table| table.len() >= 2 && table[0] == "mcp_servers" && table[1] == SERVER)
}

fn toml_value(item: &str) -> &str {
    let mut quote: Option<char> = None;
    let mut escaped = false;
    for (at, ch) in item.char_indices() {
        if let Some(open) = quote {
            if escaped { escaped = false; }
            else if open == '"' && ch == '\\' { escaped = true; }
            else if ch == open { quote = None; }
            continue;
        }
        match ch {
            '"' | '\'' => quote = Some(ch),
            '#' => return item[..at].trim(),
            _ => {}
        }
    }
    item.trim()
}

pub(super) fn read_toml(client: &Client, places: &Places) -> Reading {
    let path = config_file(client, places);
    let text = match read_text(&path) {
        Ok(None) => return Reading::absent(),
        Ok(Some(text)) => text,
        Err(reason) => return Reading { entry: None, off: false, unreadable: Some(reason) },
    };
    let mut entry = json!({});
    let mut found = false;
    let mut inside = false;
    for line in text.lines() {
        if toml_table(line).is_some() {
            inside = main_header(line);
            found |= inside;
            continue;
        }
        if !inside { continue; }
        let Some((key, item)) = line.split_once('=') else { continue };
        let item = toml_value(item);
        match key.trim() {
            "command" => entry["command"] = json!(unescape(item)),
            "args" => if let Ok(list) = serde_json::from_str::<Vec<String>>(item) { entry["args"] = json!(list) },
            "enabled" => entry["enabled"] = json!(item != "false"),
            _ => {}
        }
    }
    let off = found && entry["enabled"] == json!(false);
    Reading { entry: found.then_some(entry), off, unreadable: None }
}

pub(super) fn write_toml(client: &Client, places: &Places, clear_off: bool) -> Result<bool, String> {
    let path = config_file(client, places);
    let original = read_text(&path)?.unwrap_or_default();
    let listed = original.lines().any(main_header);
    let updated = if listed {
        repoint_toml(&original, client, places, clear_off)
    } else {
        add_toml_section(&original, client, places)
    };
    if updated == original { return Ok(false); }
    write_text(&path, &updated)?;
    Ok(true)
}

pub(super) fn remove_toml(client: &Client, places: &Places) -> Result<bool, String> {
    let path = config_file(client, places);
    let Some(text) = read_text(&path)? else { return Ok(false) };
    let updated = remove_toml_section(&text);
    if updated == text { return Ok(false); }
    write_text(&path, &updated)?;
    Ok(true)
}

fn add_toml_section(text: &str, client: &Client, places: &Places) -> String {
    let section = format!("[mcp_servers.agent-hud]\n{}\n{}\n", toml_command(places), toml_args(client));
    if text.trim().is_empty() { return section; }
    format!("{}\n{section}", text.trim_end())
}

fn toml_command(places: &Places) -> String {
    format!("command = \"{}\"", places.exe.display().to_string().replace('\\', "\\\\").replace('"', "\\\""))
}

fn toml_args(client: &Client) -> String {
    format!("args = [{}]", args(client).iter().map(|arg| format!("\"{arg}\"")).collect::<Vec<_>>().join(", "))
}

fn repoint_toml(text: &str, client: &Client, places: &Places, clear_off: bool) -> String {
    let command = toml_command(places);
    let wanted = places.exe.display().to_string();
    let list = args(client);
    let mut out = String::new();
    let mut inside = false;
    let mut changed = false;
    let mut saw_command = false;
    let mut saw_args = false;
    for line in text.lines() {
        if toml_table(line).is_some() {
            if inside { out.push_str(&missing_toml_keys(&mut saw_command, &mut saw_args, &command, &list, &mut changed)); }
            inside = main_header(line);
            saw_command = false;
            saw_args = false;
            out.push_str(line);
            out.push('\n');
            continue;
        }
        if !inside {
            out.push_str(line);
            out.push('\n');
            continue;
        }
        let Some((key, item)) = line.split_once('=') else { out.push_str(line); out.push('\n'); continue };
        let item = toml_value(item);
        match key.trim() {
            "command" => {
                saw_command = true;
                if unescape(item) == wanted {
                    out.push_str(line);
                    out.push('\n');
                } else {
                    changed = true;
                    out.push_str(&command);
                    out.push('\n');
                }
            }
            "args" => {
                saw_args = true;
                let same = serde_json::from_str::<Vec<String>>(item).is_ok_and(|kept| kept == list);
                if same {
                    out.push_str(line);
                    out.push('\n');
                } else {
                    changed = true;
                    out.push_str(&toml_args(client));
                    out.push('\n');
                }
            }
            "enabled" if clear_off => changed = true,
            _ => { out.push_str(line); out.push('\n'); }
        }
    }
    if inside { out.push_str(&missing_toml_keys(&mut saw_command, &mut saw_args, &command, &list, &mut changed)); }
    if changed { out } else { text.to_owned() }
}

fn missing_toml_keys(saw_command: &mut bool, saw_args: &mut bool, command: &str, list: &[String], changed: &mut bool) -> String {
    let mut added = String::new();
    if !*saw_command { added.push_str(command); added.push('\n'); *changed = true; *saw_command = true; }
    if !*saw_args { added.push_str(&format!("args = [{}]", list.iter().map(|arg| format!("\"{arg}\"")).collect::<Vec<_>>().join(", "))); added.push('\n'); *changed = true; *saw_args = true; }
    added
}

pub(super) fn remove_toml_section(text: &str) -> String {
    if !text.lines().any(owned_header) { return text.to_owned(); }
    let mut out = String::new();
    let mut skipping = false;
    for line in text.lines() {
        if toml_table(line).is_some() {
            skipping = owned_header(line);
            if skipping { continue; }
        } else if skipping {
            continue;
        }
        out.push_str(line);
        out.push('\n');
    }
    out
}

fn unescape(item: &str) -> String {
    let inner = item.strip_prefix('"').and_then(|item| item.strip_suffix('"')).unwrap_or(item);
    inner.replace("\\\\", "\u{0}").replace("\\\"", "\"").replace('\u{0}', "\\")
}
