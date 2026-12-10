//! Finds the one textual edit that trusts a project in Claude Code's
//! settings, so every byte Agent HUD does not write stays as it was.
//! Runs only on text serde_json has already accepted.

/// One member of a JSON object as the text lays it out.
struct Member {
    key: String,
    key_start: usize,
    value_start: usize,
    value: Node,
}

enum Node {
    /// The members and the offset of the closing brace.
    Object(Vec<Member>, usize),
    /// Any other value, ending at `usize`.
    Other(usize),
}

/// The single edit Agent HUD applies: text inserted before `at`, or the span
/// from `start` to `end` rewritten.
pub(super) enum Edit {
    Insert { at: usize, text: String },
    Replace { start: usize, end: usize, text: String },
}

/// The edit that adds `key` with the entry text `entry` to the settings, or
/// `None` when the text cannot be followed unambiguously (a duplicate key, a
/// wrong shape).
pub(super) fn plan(text: &str, key: &str, entry: &str) -> Option<Edit> {
    let open = skip_ws(text, 0);
    let root = parse_value(text, open, 64)?;
    let Node::Object(members, _) = &root else { return None; };
    let quoted = serde_json::to_string(key).ok()?;
    let Some(projects) = members.iter().find(|member| member.key == "projects") else {
        return insert_member(text, open, &root, &format!("\"projects\": {{ {quoted}: {entry} }}"));
    };
    let Node::Object(entries, _) = &projects.value else { return None; };
    let Some(project) = entries.iter().find(|member| member.key == key) else {
        return insert_member(text, projects.value_start, &projects.value, &format!("{quoted}: {entry}"));
    };
    let Node::Object(settings, _) = &project.value else { return None; };
    if let Some(flag) = settings.iter().find(|member| member.key == "hasTrustDialogAccepted") {
        return Some(Edit::Replace { start: flag.value_start, end: node_end(&flag.value), text: "true".into() });
    }
    insert_member(text, project.value_start, &project.value, "\"hasTrustDialogAccepted\": true")
}

/// Appends one member to an object, with the leading whitespace the members
/// already there use.
fn insert_member(text: &str, open: usize, container: &Node, member: &str) -> Option<Edit> {
    let Node::Object(members, close) = container else { return None; };
    match members.first() {
        Some(first) => {
            let lead = text.get(open + 1..first.key_start)?;
            Some(Edit::Insert { at: node_end(&members.last()?.value), text: format!(",{lead}{member}") })
        }
        None => Some(Edit::Insert { at: *close, text: member.to_owned() }),
    }
}

/// Applies the one edit, leaving every other byte where it was.
pub(super) fn apply(original: &str, edit: &Edit) -> Vec<u8> {
    let (start, end, added) = match edit {
        Edit::Insert { at, text } => (*at, *at, text.as_str()),
        Edit::Replace { start, end, text } => (*start, *end, text.as_str()),
    };
    let mut out = String::with_capacity(original.len() + added.len());
    out.push_str(&original[..start]);
    out.push_str(added);
    out.push_str(&original[end..]);
    out.into_bytes()
}

fn node_end(node: &Node) -> usize {
    match node { Node::Object(_, close) => close + 1, Node::Other(end) => *end }
}

fn skip_ws(text: &str, mut at: usize) -> usize {
    while text[at..].starts_with([' ', '\t', '\n', '\r']) { at += 1; }
    at
}

/// Locates each value in the text, with the spans its parts occupy.
fn parse_value(text: &str, at: usize, depth: u8) -> Option<Node> {
    let rest = text.get(at..)?;
    match rest.as_bytes().first()? {
        b'{' if depth > 0 => {
            let mut members: Vec<Member> = Vec::new();
            let mut at = skip_ws(text, at + 1);
            if text[at..].starts_with('}') { return Some(Node::Object(members, at)); }
            loop {
                let key_start = skip_ws(text, at);
                let (key, after) = parse_string(text, key_start)?;
                let colon = skip_ws(text, after);
                if !text[colon..].starts_with(':') { return None; }
                let value_start = skip_ws(text, colon + 1);
                let value = parse_value(text, value_start, depth - 1)?;
                if members.iter().any(|member| member.key == key) { return None; }
                members.push(Member { key, key_start, value_start, value });
                at = skip_ws(text, node_end(&members.last()?.value));
                if text[at..].starts_with(',') { at += 1; continue; }
                if text[at..].starts_with('}') { return Some(Node::Object(members, at)); }
                return None;
            }
        }
        b'[' if depth > 0 => {
            let mut at = skip_ws(text, at + 1);
            if text[at..].starts_with(']') { return Some(Node::Other(at + 1)); }
            loop {
                at = skip_ws(text, at);
                let value = parse_value(text, at, depth - 1)?;
                at = skip_ws(text, node_end(&value));
                if text[at..].starts_with(',') { at += 1; continue; }
                if text[at..].starts_with(']') { return Some(Node::Other(at + 1)); }
                return None;
            }
        }
        b'"' => parse_string(text, at).map(|(_, end)| Node::Other(end)),
        b't' if rest.starts_with("true") => Some(Node::Other(at + 4)),
        b'f' if rest.starts_with("false") => Some(Node::Other(at + 5)),
        b'n' if rest.starts_with("null") => Some(Node::Other(at + 4)),
        b'-' | b'0'..=b'9' => {
            let end = rest.bytes().take_while(|byte| byte.is_ascii_digit() || matches!(byte, b'.' | b'e' | b'E' | b'+' | b'-')).count();
            Some(Node::Other(at + end))
        }
        _ => None,
    }
}

/// A JSON string's decoded value and the offset just past its closing quote.
fn parse_string(text: &str, at: usize) -> Option<(String, usize)> {
    let rest = text.get(at..)?;
    let bytes = rest.as_bytes();
    if bytes.first() != Some(&b'"') { return None; }
    let mut decoded = String::new();
    let mut index = 1;
    while index < bytes.len() {
        match bytes[index] {
            b'"' => return Some((decoded, at + index + 1)),
            b'\\' => {
                index += 1;
                match bytes.get(index)? {
                    b'"' => { decoded.push('"'); index += 1; }
                    b'\\' => { decoded.push('\\'); index += 1; }
                    b'/' => { decoded.push('/'); index += 1; }
                    b'b' => { decoded.push('\u{0008}'); index += 1; }
                    b'f' => { decoded.push('\u{000C}'); index += 1; }
                    b'n' => { decoded.push('\n'); index += 1; }
                    b'r' => { decoded.push('\r'); index += 1; }
                    b't' => { decoded.push('\t'); index += 1; }
                    b'u' => {
                        let high = u32::from_str_radix(rest.get(index + 1..index + 5)?, 16).ok()?;
                        index += 5;
                        let code = if (0xD800..0xDC00).contains(&high) {
                            let low = u32::from_str_radix(rest.get(index + 2..index + 6).filter(|text| text.starts_with("\\u"))?, 16).ok()?;
                            if !(0xDC00..0xE000).contains(&low) { return None; }
                            index += 6;
                            0x10000 + ((high - 0xD800) << 10) + (low - 0xDC00)
                        } else { high };
                        decoded.push(char::from_u32(code)?);
                    }
                    _ => return None,
                }
            }
            byte if byte < 0x80 => { decoded.push(byte as char); index += 1; }
            _ => {
                let character = rest[index..].chars().next()?;
                decoded.push(character);
                index += character.len_utf8();
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    const INDENTED: &str = "{\n  \"numStartups\": 28,\n  \"projects\": {\n    \"C:/Users/me\": {\n      \"allowedTools\": []\n    }\n  },\n  \"autoUpdates\": false\n}";

    #[test]
    fn a_new_entry_joins_the_file_with_the_surrounding_layout() {
        let edit = plan(INDENTED, "C:/Users/me", "{\"allowedTools\":[]}").unwrap();
        let patched = String::from_utf8(apply(INDENTED, &edit)).unwrap();
        assert_eq!(patched, INDENTED.replace(
            "\"allowedTools\": []\n    }",
            "\"allowedTools\": [],\n      \"hasTrustDialogAccepted\": true\n    }"));
    }

    #[test]
    fn a_refusing_flag_is_flipped_in_place() {
        let original = "{\n  \"projects\": {\n    \"C:/w\": {\n      \"hasTrustDialogAccepted\": false,\n      \"lastCost\": 1.5\n    }\n  }\n}";
        let edit = plan(original, "C:/w", "{}").unwrap();
        let patched = String::from_utf8(apply(original, &edit)).unwrap();
        assert_eq!(patched, original.replace("\"hasTrustDialogAccepted\": false", "\"hasTrustDialogAccepted\": true"));
    }

    #[test]
    fn an_empty_projects_object_takes_a_compact_member() {
        let edit = plan("{\"projects\": {}}", "C:/w", "{\"allowedTools\":[]}").unwrap();
        assert_eq!(String::from_utf8(apply("{\"projects\": {}}", &edit)).unwrap(),
            "{\"projects\": {\"C:/w\": {\"allowedTools\":[]}}}");
    }

    #[test]
    fn a_missing_projects_object_is_added_to_the_root() {
        let original = "{\n  \"numStartups\": 28\n}";
        let edit = plan(original, "C:/w", "{}").unwrap();
        assert_eq!(String::from_utf8(apply(original, &edit)).unwrap(),
            "{\n  \"numStartups\": 28,\n  \"projects\": { \"C:/w\": {} }\n}");
    }

    #[test]
    fn text_that_cannot_be_followed_is_refused() {
        assert!(plan("{\"projects\": {},\"projects\": {}}", "C:/w", "{}").is_none());
        assert!(plan("[1, 2]", "C:/w", "{}").is_none());
        assert!(plan("{\"projects\": 3}", "C:/w", "{}").is_none());
        assert!(plan("{\"projects\": {\"C:/w\": []}}", "C:/w", "{}").is_none());
    }

    #[test]
    fn escaped_keys_are_found_by_their_decoded_name() {
        let original = r#"{"projects": {"C:/\u4e2d\u6587 dir": {"hasTrustDialogAccepted": false}}}"#;
        let edit = plan(original, "C:/中文 dir", "{}").unwrap();
        assert_eq!(String::from_utf8(apply(original, &edit)).unwrap(), original.replace("false", "true"));
    }
}
