//! YAML MCP settings (`hermes` `mcp_servers`, `goose` `extensions`), edited
//! line by line so unrelated sections, sibling servers, custom fields, and
//! comments stay intact.
use super::super::{args, config_file, write_text, Client, Places, SERVER};
use super::{not_plain, read_text, Reading};
use serde_json::json;

#[derive(Clone, Copy)]
struct YamlSpec {
    section: &'static str,
    cmd_key: &'static str,
    goose: bool,
}

fn spec(client: &Client) -> YamlSpec {
    if client.id == "goose" {
        YamlSpec { section: "extensions", cmd_key: "cmd", goose: true }
    } else {
        YamlSpec { section: "mcp_servers", cmd_key: "command", goose: false }
    }
}

fn indent_of(line: &str) -> usize {
    line.bytes().take_while(|byte| *byte == b' ').count()
}

fn blank_or_comment(line: &str) -> bool {
    let trimmed = line.trim();
    trimmed.is_empty() || trimmed.starts_with('#')
}

fn is_plain_mapping(text: &str) -> bool {
    for line in text.lines() {
        if line.starts_with('\t') { return false; }
        if blank_or_comment(line) { continue; }
        let trimmed = line.trim_start();
        if indent_of(line) == 0 && (trimmed.starts_with("- ") || trimmed == "-" || trimmed == "[") {
            return false;
        }
        break;
    }
    !text.lines().any(|line| line.bytes().take_while(|b| *b == b' ' || *b == b'\t').any(|b| b == b'\t'))
}

fn split_kv(trimmed: &str) -> Option<(&str, &str)> {
    let (raw_key, rest) = trimmed.split_once(':')?;
    if !rest.is_empty() && !rest.starts_with(' ') { return None; }
    let key = raw_key.trim();
    let key = key.strip_prefix('"').and_then(|s| s.strip_suffix('"'))
        .or_else(|| key.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')))
        .unwrap_or(key);
    (!key.is_empty()).then_some((key, strip_comment(rest.trim())))
}

fn strip_comment(raw: &str) -> &str {
    let mut quote: Option<char> = None;
    let mut escaped = false;
    let bytes = raw.as_bytes();
    for (idx, ch) in raw.char_indices() {
        if let Some(open) = quote {
            if open == '"' && escaped { escaped = false; continue; }
            if open == '"' && ch == '\\' { escaped = true; continue; }
            if ch == open { quote = None; }
            continue;
        }
        if matches!(ch, '"' | '\'') && idx == 0 { quote = Some(ch); continue; }
        if ch == '#' && (idx == 0 || bytes[idx - 1] == b' ') {
            return raw[..idx].trim();
        }
    }
    raw.trim()
}

fn unquote(raw: &str) -> String {
    let raw = raw.trim();
    if let Some(inner) = raw.strip_prefix('"').and_then(|s| s.strip_suffix('"')) {
        return inner.replace("\\\\", "\u{0}").replace("\\\"", "\"").replace('\u{0}', "\\");
    }
    if let Some(inner) = raw.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')) {
        return inner.replace("''", "'");
    }
    raw.to_owned()
}

fn quote(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

fn parse_inline_list(val: &str) -> Option<Vec<String>> {
    let inner = val.strip_prefix('[')?.strip_suffix(']')?.trim();
    if inner.is_empty() { return Some(Vec::new()); }
    if let Ok(json_list) = serde_json::from_str::<Vec<String>>(val) { return Some(json_list); }
    Some(inner.split(',').map(|item| unquote(item.trim())).collect())
}

fn find_section_bounds(lines: &[&str], section: &str) -> Option<(usize, usize, bool)> {
    for (idx, line) in lines.iter().enumerate() {
        if blank_or_comment(line) || indent_of(line) != 0 { continue; }
        let Some((key, val)) = split_kv(line.trim()) else { continue };
        if key != section { continue; }
        let mut end = idx + 1;
        while end < lines.len() {
            let next = lines[end];
            if !blank_or_comment(next) && indent_of(next) == 0 { break; }
            end += 1;
        }
        return Some((idx, end, val == "{}"));
    }
    None
}

fn find_child_bounds(lines: &[&str], start: usize, end: usize, name: &str) -> Option<(usize, usize, usize)> {
    let mut entry_indent = None;
    for idx in start..end {
        let line = lines[idx];
        if blank_or_comment(line) { continue; }
        let indent = indent_of(line);
        let base = *entry_indent.get_or_insert(indent);
        if indent != base { continue; }
        if split_kv(line.trim()).is_some_and(|(key, _)| key == name) {
            let mut stop = idx + 1;
            while stop < end {
                let next = lines[stop];
                if !blank_or_comment(next) && indent_of(next) <= base { break; }
                stop += 1;
            }
            return Some((idx, stop, base));
        }
    }
    None
}

pub(super) fn read_yaml(client: &Client, places: &Places) -> Reading {
    let path = config_file(client, places);
    let text = match read_text(&path) {
        Ok(None) => return Reading::absent(),
        Ok(Some(text)) => text,
        Err(reason) => return Reading { entry: None, off: false, unreadable: Some(reason) },
    };
    if !is_plain_mapping(&text) {
        return Reading { entry: None, off: false, unreadable: Some(not_plain(client)) };
    }
    let spec = spec(client);
    let lines: Vec<&str> = text.lines().collect();
    let Some((sec_start, sec_end, empty_map)) = find_section_bounds(&lines, spec.section) else {
        return Reading::absent();
    };
    if empty_map { return Reading::absent(); }
    let Some((start, end, base)) = find_child_bounds(&lines, sec_start + 1, sec_end, SERVER) else {
        return Reading::absent();
    };
    let mut entry = json!({});
    let mut idx = start + 1;
    while idx < end {
        let line = lines[idx];
        if blank_or_comment(line) { idx += 1; continue; }
        let indent = indent_of(line);
        let Some((key, val)) = split_kv(line.trim()) else { idx += 1; continue };
        if key == spec.cmd_key {
            entry["command"] = json!(unquote(val));
        } else if key == "enabled" {
            entry["enabled"] = json!(val != "false");
        } else if key == "args" {
            if let Some(list) = parse_inline_list(val) {
                entry["args"] = json!(list);
            } else if val.is_empty() {
                let mut list = Vec::new();
                while idx + 1 < end {
                    let next = lines[idx + 1];
                    if !blank_or_comment(next) && indent_of(next) <= indent { break; }
                    if let Some(item) = next.trim().strip_prefix("- ") {
                        list.push(unquote(strip_comment(item)));
                    }
                    idx += 1;
                }
                if !list.is_empty() { entry["args"] = json!(list); }
            }
        }
        let _ = base;
        idx += 1;
    }
    let off = entry["enabled"] == json!(false);
    Reading { entry: Some(entry), off, unreadable: None }
}

fn entry_lines(client: &Client, places: &Places, child_indent: usize, field_indent: usize) -> Vec<String> {
    let spec = spec(client);
    let pad = " ".repeat(child_indent);
    let fpad = " ".repeat(field_indent);
    let cmd = quote(&places.exe.display().to_string());
    let arg_str = format!("[{}]", args(client).iter().map(|a| quote(a)).collect::<Vec<_>>().join(", "));
    let mut out = vec![format!("{pad}{SERVER}:")];
    if spec.goose {
        out.push(format!("{fpad}enabled: true"));
        out.push(format!("{fpad}type: stdio"));
        out.push(format!("{fpad}name: {SERVER}"));
        out.push(format!("{fpad}{}: {cmd}", spec.cmd_key));
        out.push(format!("{fpad}args: {arg_str}"));
        out.push(format!("{fpad}timeout: 300"));
    } else {
        out.push(format!("{fpad}{}: {cmd}", spec.cmd_key));
        out.push(format!("{fpad}args: {arg_str}"));
    }
    out
}

pub(super) fn write_yaml(client: &Client, places: &Places, clear_off: bool) -> Result<bool, String> {
    let path = config_file(client, places);
    let original = read_text(&path)?.unwrap_or_default();
    if !original.trim().is_empty() && !is_plain_mapping(&original) {
        return Err(not_plain(client));
    }
    let spec = spec(client);
    let lines: Vec<&str> = original.lines().collect();
    let updated = match find_section_bounds(&lines, spec.section) {
        None => {
            let mut out: Vec<String> = lines.iter().map(|l| (*l).to_owned()).collect();
            while out.last().is_some_and(|l| l.is_empty()) { out.pop(); }
            if !out.is_empty() { out.push(String::new()); }
            out.push(format!("{}:", spec.section));
            out.extend(entry_lines(client, places, 2, 4));
            format!("{}\n", out.join("\n"))
        }
        Some((sec_start, sec_end, empty_map)) => match find_child_bounds(&lines, sec_start + 1, sec_end, SERVER) {
            None => {
                let mut out: Vec<String> = Vec::new();
                for (i, line) in lines.iter().enumerate() {
                    if i == sec_start && empty_map {
                        out.push(format!("{}:", spec.section));
                    } else {
                        out.push((*line).to_owned());
                    }
                    if i + 1 == sec_end {
                        let indent = lines[sec_start + 1..sec_end].iter().find(|l| !blank_or_comment(l)).map(|l| indent_of(l)).unwrap_or(2);
                        out.extend(entry_lines(client, places, indent, indent + 2));
                    }
                }
                if sec_end == lines.len() && lines.is_empty() {
                    out.push(format!("{}:", spec.section));
                    out.extend(entry_lines(client, places, 2, 4));
                }
                format!("{}\n", out.join("\n"))
            }
            Some((start, end, base)) => update_existing(&lines, client, places, clear_off, start, end, base),
        },
    };
    if updated == original { return Ok(false); }
    write_text(&path, &updated)?;
    Ok(true)
}

fn update_existing(lines: &[&str], client: &Client, places: &Places, clear_off: bool, start: usize, end: usize, base: usize) -> String {
    let spec = spec(client);
    let f_indent = lines[start + 1..end].iter().find(|l| !blank_or_comment(l)).map(|l| indent_of(l)).unwrap_or(base + 2);
    let fpad = " ".repeat(f_indent);
    let wanted_cmd = places.exe.display().to_string();
    let wanted_args = args(client);
    let arg_str = format!("[{}]", wanted_args.iter().map(|a| quote(a)).collect::<Vec<_>>().join(", "));
    let mut out: Vec<String> = lines[..=start].iter().map(|l| (*l).to_owned()).collect();
    let (mut saw_cmd, mut saw_args, mut saw_enabled, mut saw_type, mut saw_name) = (false, false, false, false, false);
    let mut idx = start + 1;
    while idx < end {
        let line = lines[idx];
        if blank_or_comment(line) { out.push(line.to_owned()); idx += 1; continue; }
        let indent = indent_of(line);
        let Some((key, val)) = split_kv(line.trim()) else { out.push(line.to_owned()); idx += 1; continue };
        if key == spec.cmd_key {
            saw_cmd = true;
            out.push(if unquote(val) == wanted_cmd { line.to_owned() } else { format!("{fpad}{}: {}", spec.cmd_key, quote(&wanted_cmd)) });
        } else if key == "args" {
            saw_args = true;
            let is_same = parse_inline_list(val).is_some_and(|list| list == wanted_args);
            out.push(if is_same { line.to_owned() } else { format!("{fpad}args: {arg_str}") });
            if val.is_empty() {
                while idx + 1 < end && (blank_or_comment(lines[idx + 1]) || indent_of(lines[idx + 1]) > indent) {
                    if !blank_or_comment(lines[idx + 1]) && indent_of(lines[idx + 1]) <= indent { break; }
                    if blank_or_comment(lines[idx + 1]) && !lines[idx + 1].trim().starts_with('#') { break; }
                    idx += 1;
                }
            }
        } else if key == "enabled" && val == "false" && clear_off {
            saw_enabled = true;
            if spec.goose { out.push(format!("{fpad}enabled: true")); }
        } else {
            if key == "enabled" { saw_enabled = true; }
            if key == "type" { saw_type = true; }
            if key == "name" { saw_name = true; }
            out.push(line.to_owned());
        }
        idx += 1;
    }
    if spec.goose && !saw_enabled { out.push(format!("{fpad}enabled: true")); }
    if spec.goose && !saw_type { out.push(format!("{fpad}type: stdio")); }
    if spec.goose && !saw_name { out.push(format!("{fpad}name: {SERVER}")); }
    if !saw_cmd { out.push(format!("{fpad}{}: {}", spec.cmd_key, quote(&wanted_cmd))); }
    if !saw_args { out.push(format!("{fpad}args: {arg_str}")); }
    out.extend(lines[end..].iter().map(|l| (*l).to_owned()));
    format!("{}\n", out.join("\n"))
}

pub(super) fn remove_yaml(client: &Client, places: &Places) -> Result<bool, String> {
    let path = config_file(client, places);
    let Some(original) = read_text(&path)? else { return Ok(false) };
    if !original.trim().is_empty() && !is_plain_mapping(&original) {
        return Err(not_plain(client));
    }
    let spec = spec(client);
    let lines: Vec<&str> = original.lines().collect();
    let Some((sec_start, sec_end, false)) = find_section_bounds(&lines, spec.section) else { return Ok(false) };
    let Some((start, end, _)) = find_child_bounds(&lines, sec_start + 1, sec_end, SERVER) else { return Ok(false) };
    let mut out: Vec<String> = Vec::new();
    for (idx, line) in lines.iter().enumerate() {
        if idx >= start && idx < end { continue; }
        out.push((*line).to_owned());
    }
    let remaining = out[sec_start + 1..sec_end - (end - start)].iter().any(|l| !blank_or_comment(l));
    if !remaining {
        out[sec_start] = format!("{}: {{}}", spec.section);
    }
    let updated = format!("{}\n", out.join("\n"));
    if updated == original { return Ok(false); }
    write_text(&path, &updated)?;
    Ok(true)
}
